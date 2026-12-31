//! How well [`rebuild`](super::rebuild) guesses who waits where.
//!
//! Some venues publish every order and not only how much waits at a price.
//! There the true queue is known. This plays such orders to the rebuild as
//! the sizes they add up to, lets an agent come in behind every so many of
//! them, and compares when it would have traded in the true queue with when
//! it would have in the guessed one.

use std::collections::{BTreeMap, VecDeque};

use super::rebuild::{Fitted, Guess, Rebuilt, Row, RowsError, Says};
use crate::orders::Side;

const MAGIC: &[u8; 16] = b"laicai gym order";

/// What happened to one order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    /// It came to wait on this side, behind who was there. If it waited
    /// already, it left that place.
    Came(Side),
    /// It went without trading.
    Went,
    /// This much of it traded.
    Traded,
    /// It was cut to this much and kept its place.
    Cut,
}

/// One row of a venue that publishes every order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// When, in milliseconds.
    pub at: u64,
    /// Which order.
    pub order: u32,
    /// At what price it came. Otherwise not looked at.
    pub price: u32,
    /// How much.
    pub quantity: u32,
    /// What happened.
    pub did: Did,
}

/// Reads a file of orders, little-endian: sixteen bytes of name, and rows of
/// twenty-four bytes: when, which order, price, quantity, and what happened
/// (0 it came to buy, 1 it came to sell, 2 it went, 3 it traded, 4 it was
/// cut).
pub fn read(bytes: &[u8]) -> Result<Vec<Event>, RowsError> {
    let rows = bytes.strip_prefix(MAGIC).ok_or(RowsError::NotRows)?;
    let (rows, rest) = rows.as_chunks::<24>();
    if !rest.is_empty() {
        return Err(RowsError::NotRows);
    }
    let mut last = 0;
    let read = |(n, row): (usize, &[u8; 24])| {
        let (at, rest) = row.split_first_chunk().ok_or(RowsError::NotRows)?;
        let at = u64::from_le_bytes(*at);
        let [order, price, quantity, did] = *rest.as_chunks().0 else {
            return Err(RowsError::NotRows);
        };
        let [order, price, quantity, did] = [order, price, quantity, did].map(u32::from_le_bytes);
        let did = match did {
            0 => Did::Came(Side::Buy),
            1 => Did::Came(Side::Sell),
            2 => Did::Went,
            3 => Did::Traded,
            4 => Did::Cut,
            _ => return Err(RowsError::Row(n)),
        };
        // Nothing may be left out where it is needed, and time does not run
        // back.
        let none = match did {
            Did::Came(_) => price == 0 || quantity == 0,
            Did::Traded => quantity == 0,
            Did::Went | Did::Cut => false,
        };
        if at < last || none {
            return Err(RowsError::Row(n));
        }
        last = at;
        Ok(Event {
            at,
            order,
            price,
            quantity,
            did,
        })
    };
    rows.iter().enumerate().map(read).collect()
}

/// What came out for one guess.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Judged {
    /// Agents that traded in time in the guessed queue.
    pub traded: u64,
    /// Those of them that had not in the true one.
    pub wrongly: u64,
    /// Agents that traded in time in the true queue, and not in this one.
    pub missed: u64,
    /// How much waited before the agents at the end of their time, added up.
    pub before: u64,
    /// By how much that was off, too much and too little added up.
    pub off: u64,
    /// Agents that had less before them than in truth.
    pub sooner: u64,
}

/// What came out of a file of orders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    /// Rows read.
    pub rows: u64,
    /// Rows about an order that was not there.
    pub unknown: u64,
    /// Agents that came in.
    pub agents: u64,
    /// Those of them that traded in time in the true queue.
    pub traded: u64,
    /// Agents that still waited at the end of their time, others being
    /// there. These alone are asked how much waits before them.
    pub waited: u64,
    /// How much waited before those when they came, added up.
    pub behind: u64,
    /// How much truly did at the end of their time.
    pub before: u64,
    /// The same for each guess, in the sequence they were given.
    pub guesses: Vec<Judged>,
}

type Place = (Side, u32);

/// An order in the true queue.
struct Truly {
    order: u32,
    quantity: u32,
    /// Which row brought it here.
    came: usize,
}

/// An agent that has come in.
struct Agent {
    /// Until when it is looked at.
    until: u64,
    /// Its row in truth, and for each guess how many acts there were. What
    /// came later is behind it.
    came: usize,
    acts: Vec<usize>,
    /// How much waited before it when it came.
    behind: u64,
    /// Whether it has traded, in truth and for each guess.
    traded: bool,
    guessed: Vec<bool>,
}

struct Play {
    /// Who truly waits at each price, oldest first, and where to find each.
    truth: BTreeMap<Place, Vec<Truly>>,
    places: BTreeMap<u32, Place>,
    guesses: Vec<Rebuilt>,
    /// The agents at each price, oldest first, and when each is over.
    agents: BTreeMap<Place, Vec<Agent>>,
    over: VecDeque<(u64, Place)>,
    found: Measured,
}

/// Plays `events` to a rebuild for each of `guesses`. An agent comes in
/// behind every `every`th order that comes to wait, and is looked at for
/// `within` milliseconds, or until nobody is left at its price.
#[must_use]
pub fn measure(events: &[Event], every: u32, within: u32, guesses: &[Guess]) -> Measured {
    let mut play = Play {
        truth: BTreeMap::new(),
        places: BTreeMap::new(),
        guesses: guesses.iter().map(|g| Rebuilt::new(*g)).collect(),
        agents: BTreeMap::new(),
        over: VecDeque::new(),
        found: Measured {
            guesses: vec![Judged::default(); guesses.len()],
            ..Measured::default()
        },
    };
    let first = events.first().map_or(0, |e| e.at);
    let mut came = 0;
    for (row, event) in events.iter().enumerate() {
        play.found.rows += 1;
        play.until(event.at);
        for market in &mut play.guesses {
            market.at = u32::try_from(event.at - first).unwrap_or(u32::MAX);
        }
        let from = play.leaves(event);
        if let Did::Came(side) = event.did {
            let to = (side, event.price);
            if let Some(from) = from.filter(|from| *from != to) {
                play.tell(from);
            }
            play.places.insert(event.order, to);
            play.truth.entry(to).or_default().push(Truly {
                order: event.order,
                quantity: event.quantity,
                came: row,
            });
            play.tell(to);
            came += 1;
            if came == every {
                came = 0;
                play.enters(to, row, event.at.saturating_add(within.into()));
            }
        } else if let Some(from) = from {
            play.tell(from);
        } else {
            play.found.unknown += 1;
        }
    }
    play.until(u64::MAX);
    play.found
}

impl Play {
    /// Takes an order, or what an event leaves of it, out of its place, and
    /// says where that was.
    fn leaves(&mut self, event: &Event) -> Option<Place> {
        let place = *self.places.get(&event.order)?;
        let queue = self.truth.get(&place)?;
        let at = queue.iter().position(|o| o.order == event.order)?;
        let Truly { quantity, came, .. } = queue[at];
        let left = match event.did {
            Did::Came(_) | Did::Went => 0,
            Did::Traded => quantity.saturating_sub(event.quantity),
            Did::Cut => quantity.min(event.quantity),
        };
        if event.did == Did::Traded {
            self.trades(place, came, quantity - left);
        }
        let queue = self.truth.get_mut(&place)?;
        queue[at].quantity = left;
        if left == 0 {
            queue.remove(at);
            self.places.remove(&event.order);
        }
        Some(place)
    }

    /// An order that `came` with that row trades `quantity`. An agent before
    /// it would have traded first, and so would one that a guess has less
    /// than that before.
    fn trades(&mut self, place: Place, came: usize, quantity: u32) {
        let (side, price) = place;
        // Of each guess, how many acts there were when the order came that
        // trades the last of it. Who came by then has less before it.
        let last = |guess: &Rebuilt| {
            let mut left = quantity;
            let mut queue = guess.side(side).get(&price).into_iter().flatten();
            let last = queue.find(|o| {
                let over = o.quantity >= left;
                left = left.saturating_sub(o.quantity);
                over
            });
            last.map_or(usize::MAX, |o| o.came)
        };
        let last: Vec<usize> = self.guesses.iter().map(last).collect();
        for agent in self.agents.get_mut(&place).into_iter().flatten() {
            agent.traded |= came > agent.came;
            let guessed = agent.guessed.iter_mut().zip(&agent.acts);
            for ((traded, acts), last) in guessed.zip(&last) {
                *traded |= acts <= last;
            }
        }
        self.says(Says::Traded(side.opposite()), price, quantity);
    }

    /// Tells the guesses how much waits at a price now. Where nobody does,
    /// the agents there are over.
    fn tell(&mut self, place: Place) {
        let queue = self.truth.get(&place).map_or(&[][..], Vec::as_slice);
        let waits = queue
            .iter()
            .map(|o| o.quantity)
            .fold(0, u32::saturating_add);
        self.says(Says::Waits(Some(place.0)), place.1, waits);
        if waits == 0 {
            self.truth.remove(&place);
            for agent in self.agents.remove(&place).unwrap_or_default() {
                self.found.judge(&agent, None);
            }
        }
    }

    fn says(&mut self, says: Says, price: u32, quantity: u32) {
        let row = Row {
            at: 0,
            says,
            price,
            quantity,
        };
        for market in &mut self.guesses {
            market.row(&row, u32::MAX, &mut Fitted::default());
        }
    }

    /// An agent comes in behind everybody at `place`.
    fn enters(&mut self, place: Place, row: usize, until: u64) {
        self.found.agents += 1;
        self.over.push_back((until, place));
        let agent = Agent {
            until,
            came: row,
            acts: self.guesses.iter().map(|g| g.acts.len()).collect(),
            behind: self.truly(place, row),
            traded: false,
            guessed: vec![false; self.guesses.len()],
        };
        self.agents.entry(place).or_default().push(agent);
    }

    /// Ends the agents whose time is over by `now`.
    fn until(&mut self, now: u64) {
        while let Some((until, place)) = self.over.front().copied().filter(|(u, _)| *u <= now) {
            self.over.pop_front();
            let Some(here) = self.agents.get_mut(&place) else {
                continue;
            };
            // It may have been over before, and this be a later one.
            if here.first().is_none_or(|a| a.until != until) {
                continue;
            }
            let agent = here.remove(0);
            let guesses = self.guesses.iter().zip(&agent.acts);
            let before = guesses.map(|(g, acts)| guessed(g, place, *acts)).collect();
            let truly = self.truly(place, agent.came);
            self.found.judge(&agent, Some((truly, before)));
        }
    }

    fn truly(&self, place: Place, came: usize) -> u64 {
        let queue = self.truth.get(&place).into_iter().flatten();
        let before = queue.filter(|o| o.came <= came);
        before.map(|o| u64::from(o.quantity)).sum()
    }
}

/// How much a guess has waiting at a price from before it had made so many
/// acts.
fn guessed(guess: &Rebuilt, (side, price): Place, acts: usize) -> u64 {
    let queue = guess.side(side).get(&price).into_iter().flatten();
    let before = queue.filter(|o| o.came < acts);
    before.map(|o| u64::from(o.quantity)).sum()
}

impl Measured {
    /// Counts an agent that is over, and if it still waited, how much was
    /// before it, truly and for each guess.
    fn judge(&mut self, agent: &Agent, before: Option<(u64, Vec<u64>)>) {
        self.traded += u64::from(agent.traded);
        for (judged, traded) in self.guesses.iter_mut().zip(&agent.guessed) {
            judged.traded += u64::from(*traded);
            judged.wrongly += u64::from(*traded && !agent.traded);
            judged.missed += u64::from(agent.traded && !*traded);
        }
        let Some((truly, before)) = before else {
            return;
        };
        self.waited += 1;
        self.behind += agent.behind;
        self.before += truly;
        for (judged, before) in self.guesses.iter_mut().zip(before) {
            judged.before += before;
            judged.off += before.abs_diff(truly);
            judged.sooner += u64::from(before < truly);
        }
    }
}
