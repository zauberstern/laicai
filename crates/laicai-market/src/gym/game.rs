//! One game: agents trading among the recorded orders of one market.
//!
//! A game opens a book and puts into it whoever was waiting at its start.
//! Then, step by step, the agents say what they want to have waiting, the
//! recorded orders play on, and each agent is told what it can see. After
//! the last step every agent's orders are withdrawn and whatever it holds
//! above or below its goal is traded away at the prices there are, with
//! the fee for it. What it has made is then cash, and is read off its
//! accounts.
//!
//! Money is counted in price units times size units. If prices are in
//! thousandths of a dollar and sizes in hundredths of a share, that is a
//! hundred-thousandth of a dollar.

use core::convert::Infallible;
use core::fmt;
use core::ops::RangeInclusive;
use std::collections::VecDeque;

use laicai_book::{Account, Book, Command, Reply, Transfer, Violation, code as account};
use laicai_core::{AccountId, CellId, Currency, Digest, InstrumentId, TransferId};

use super::day::{Act, BUYERS, Day, Heard, Listing, SELLERS, TAKERS, index, waiting};
use crate::orders::{Kind, Order, Side};
use crate::venue::{Accepted, Broken, Market, Opening, Place, Refusal, Trader, Venue};

/// How many numbers an agent's move is; see [`Move::read`].
pub const ACTION: usize = 5;

/// The first agent's number as a trader. The recorded orders have lower
/// ones.
const FIRST: u64 = 10;
/// What everybody brings: more than a day of any market moves. How far an
/// agent may go is for [`Rules::hold`] to say and not for its purse: one that
/// has lost money would otherwise be refused orders the rules allow it, and
/// one that has made some could go further.
pub(super) const PLENTY: u128 = 1 << 80;
/// The number under which the game itself writes fees. No trader has it.
const CLERK: u128 = (u64::MAX >> 1) as u128;
/// Where fees are owed, by agent, and where they are owed to. The market's
/// own accounts use the kinds 1 to 6.
const OWED: u128 = 7 << 96;
const EARNED: AccountId = AccountId(8 << 96);
/// A transfer: what an agent's trades of one step cost in fees.
const FEE: u16 = 5;
/// Each game is on a day of its own, and the book wants a date.
const DATE: u32 = 20_260_101;
const MARKET: Market = Market {
    cell: CellId(1),
    currency: Currency::USD,
    instrument: InstrumentId(1),
};

/// How long a step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// This many milliseconds of the recorded day.
    Millis(u32),
    /// This many recorded acts.
    Acts(u32),
}

/// What a trade costs, in millionths.
///
/// With `curved`, as prediction markets do it, a rate applies to size
/// times price times what is left of the cap above the price, over the
/// cap. Otherwise it applies to size times price. Rounded up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fee {
    /// For the order that arrived.
    pub taker: u32,
    /// For the order that was waiting.
    pub maker: u32,
    /// Whether the fee falls towards both ends of the price.
    pub curved: bool,
}

impl Fee {
    fn on(&self, rate: u32, price: u64, quantity: u64, cap: u32) -> u128 {
        let paid = u128::from(price) * u128::from(quantity) * u128::from(rate);
        if self.curved {
            let left = u128::from(u64::from(cap).saturating_sub(price));
            (paid * left).div_ceil(1_000_000 * u128::from(cap))
        } else {
            paid.div_ceil(1_000_000)
        }
    }
}

/// What does not change from game to game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// How many agents share one market.
    pub agents: u32,
    /// How long a step is.
    pub pace: Pace,
    /// How many steps a game has.
    pub steps: u32,
    /// How many prices of each side an agent sees.
    pub depth: u32,
    /// How far an agent may be from nothing and from its goal, in size
    /// units.
    pub hold: u32,
    /// What trading costs an agent. The recorded orders pay nothing.
    pub fee: Fee,
}

/// Where a game begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// Which market of the day.
    pub listing: usize,
    /// When, in milliseconds after the market's first act.
    pub at: u32,
    /// Who goes first when several agents move at once.
    pub seed: u64,
    /// How much each agent is to have bought by the end; below zero, sold.
    pub goals: Vec<i64>,
}

/// What an agent wants to have waiting on one side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Quote {
    /// Ticks better than the best price of its own side, anybody's but the
    /// agent's. Below zero, behind it.
    better: i64,
    /// How much. Zero is nothing.
    quantity: i64,
}

/// An agent's move for one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Move {
    bid: Quote,
    ask: Quote,
    /// Whether an order may trade on arriving. If not, a price that would
    /// is moved back to one that waits.
    takes: bool,
}

impl Move {
    /// Reads a move from its five numbers: how many ticks better than the
    /// best bid to bid, how much, how many ticks better than the best offer
    /// to offer, how much, and whether it may trade on arriving (0 or 1).
    #[must_use]
    pub fn read(words: &[i64]) -> Option<Move> {
        let &[bid, bids, ask, asks, takes] = words else {
            return None;
        };
        let good = bids >= 0 && asks >= 0 && (0..=1).contains(&takes);
        good.then_some(Move {
            bid: Quote {
                better: bid,
                quantity: bids,
            },
            ask: Quote {
                better: ask,
                quantity: asks,
            },
            takes: takes == 1,
        })
    }
}

/// Why there is no game, or no more of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameError {
    /// The rules allow for no agents, no steps, steps of no length, or
    /// more of something than there is room for.
    Rules,
    /// The start names a market the day does not have, a time outside it,
    /// or not one goal for each agent.
    Start,
    /// The game has had all its steps.
    Over,
    /// Not one move for each agent, or a move no agent can make.
    Move,
    /// The market refused one of the recorded orders or a withdrawal,
    /// which it has no reason to. This is a defect.
    Market(Refusal),
    /// The book refused a fee or the opening of the game. This is a defect.
    Book,
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GameError::Rules => f.write_str("no game has these rules"),
            GameError::Start => f.write_str("no game can start there"),
            GameError::Over => f.write_str("the game is over; start another"),
            GameError::Move => f.write_str("not one move of five numbers for each agent"),
            GameError::Market(refusal) => {
                write!(f, "the market refused what it should not have: {refusal}")
            }
            GameError::Book => f.write_str("the book refused what it should not have"),
        }
    }
}

/// What is wrong with a game's books.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsound {
    /// The book does not add up.
    Book(Violation),
    /// The market and its book disagree.
    Market(Broken),
    /// The agents owe fees that nobody is owed, or the other way round.
    Fees,
}

/// The largest number of each thing that rules may ask for.
const MOST_AGENTS: u32 = 1_000;
const MOST_DEPTH: u32 = 100;
const MOST_STEPS: u32 = 1_000_000;

impl Rules {
    /// Whether there can be a game with these rules.
    #[must_use]
    pub const fn sound(&self) -> bool {
        let pace = match self.pace {
            Pace::Millis(n) | Pace::Acts(n) => n,
        };
        self.agents > 0
            && self.agents <= MOST_AGENTS
            && pace > 0
            && self.steps > 0
            && self.steps <= MOST_STEPS
            && self.depth > 0
            && self.depth <= MOST_DEPTH
            && self.fee.taker <= 1_000_000
            && self.fee.maker <= 1_000_000
    }

    /// How many numbers one agent sees.
    #[must_use]
    pub fn sees(&self) -> usize {
        fields(self.depth).len()
    }
}

/// The names of what an agent sees, in order. Sizes and prices are in the
/// day's units, and a price of zero is no price.
#[must_use]
pub fn fields(depth: u32) -> Vec<String> {
    let mut names: Vec<String> = [
        // Steps left in the game, zero when it is over.
        "left",
        // Milliseconds until the market closes.
        "closes_in",
        // Twice the middle price; with one side empty, twice the edge of
        // that side is used in place of its best price.
        "middle",
        // Bought less sold, and what that should come to.
        "position",
        "goal",
        // Cash gained since the start, fees taken off; and the fees.
        "cash",
        "fees",
        // Twice what the agent is worth now: cash, what it holds beyond
        // its goal at the middle price, its goal at the first middle price.
        "worth",
        // The agent's orders: price, what is left of them, and how much
        // waits ahead of the first of them at that price.
        "bid_price",
        "bid_left",
        "bid_ahead",
        "ask_price",
        "ask_left",
        "ask_ahead",
        // In the last step: what the agent bought and sold, what everybody
        // who arrived bought and sold, and the last price anybody traded at.
        "bought",
        "sold",
        "all_bought",
        "all_sold",
        "last",
        // How many of the agent's orders the market has refused so far.
        "refused",
    ]
    .map(String::from)
    .into();
    for side in ["bid", "ask"] {
        for level in 0..depth {
            names.push(format!("{side}{level}_price"));
            names.push(format!("{side}{level}_size"));
        }
    }
    // A price from outside the market, if the day has one: the last heard,
    // what it was a second ago, and what it was when the market opened.
    names.extend(["heard", "heard_second", "heard_open"].map(String::from));
    names
}

/// One agent in a game.
#[derive(Clone, Debug)]
struct Agent {
    trader: Trader,
    goal: i64,
    /// The numbers of its waiting orders on each side, oldest first. All
    /// of a side are at one price.
    waits: [Vec<u64>; 2],
    /// Fees of this step, not yet in the book.
    owes: u128,
    bought: u64,
    sold: u64,
    refused: i64,
}

/// A game being played.
#[derive(Clone, Debug)]
pub struct Game {
    rules: Rules,
    start: Start,
    cap: u32,
    tick: u32,
    book: Book,
    venue: Venue,
    /// The number the market gave to each slot's order, or zero.
    slots: Vec<u64>,
    played: usize,
    agents: Vec<Agent>,
    step: u32,
    keys: u64,
    dice: u64,
    /// Twice the middle price at the start.
    first: i64,
    last: u64,
    flow: [u64; 2],
    closed: bool,
    heard: Heard,
    /// When each outside price of the last second was heard, and the one
    /// before those.
    lately: VecDeque<(u32, u32)>,
}

/// How long ago `heard_second` is, in milliseconds.
const SECOND: u32 = 1000;

/// The prices an agent can name: from one tick to the last one below the cap.
fn tick_range(cap: u32, tick: u32) -> RangeInclusive<u64> {
    let (cap, tick) = (u64::from(cap), u64::from(tick));
    tick..=(cap - 1) / tick * tick
}

/// The outside prices among the first `played` acts that a game starting
/// at `start` still needs: those of its last second, and the one before.
fn lately(listing: &Listing, played: usize, start: u32) -> VecDeque<(u32, u32)> {
    let then = start.saturating_sub(SECOND);
    let mut found = VecDeque::new();
    for moved in listing.acts.iter().take(played).rev() {
        if let Act::Heard { price } = moved.act {
            found.push_front((moved.at, price));
            if moved.at <= then {
                break;
            }
        }
    }
    found
}

const fn at(side: Side) -> usize {
    match side {
        Side::Buy => 0,
        Side::Sell => 1,
    }
}

fn whole(n: impl TryInto<i64>) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}

fn sure<T>(answer: Result<T, Infallible>) -> T {
    match answer {
        Ok(answer) => answer,
        Err(never) => match never {},
    }
}

impl Game {
    /// Opens a game: a new book, everybody who was waiting at the start,
    /// and the agents with nothing waiting.
    pub fn new(day: &Day, rules: Rules, start: Start) -> Result<Game, GameError> {
        if !rules.sound() {
            return Err(GameError::Rules);
        }
        let listing = day.listings().get(start.listing).ok_or(GameError::Start)?;
        let far = i64::from(u32::MAX);
        let goals = u32::try_from(start.goals.len()).ok() == Some(rules.agents)
            && start.goals.iter().all(|g| (-far..=far).contains(g));
        if !goals || start.at > listing.closes {
            return Err(GameError::Start);
        }
        let tape = day.tape(start.listing, start.at).ok_or(GameError::Start)?;

        let mut openings: Vec<Opening> = [BUYERS, SELLERS, TAKERS]
            .map(|party| Opening {
                trader: Trader(party),
                cash: PLENTY,
                units: PLENTY,
            })
            .into();
        let mut agents = Vec::with_capacity(start.goals.len());
        for (trader, goal) in (FIRST..).map(Trader).zip(&start.goals) {
            openings.push(Opening {
                trader,
                cash: PLENTY,
                units: PLENTY,
            });
            agents.push(Agent {
                trader,
                goal: *goal,
                waits: [Vec::new(), Vec::new()],
                owes: 0,
                bought: 0,
                sold: 0,
                refused: 0,
            });
        }
        let mut book = Book::new();
        for command in MARKET.open(0, DATE, &openings) {
            if book.execute(&command) != Reply::default() {
                return Err(GameError::Book);
            }
        }
        let owing = |id| Account::new(id, MARKET.cell, MARKET.ledger(Side::Buy), account::EXTERNAL);
        let mut accounts = vec![owing(EARNED)];
        accounts.extend(agents.iter().map(|a| owing(owed(a.trader))));
        let now = book.clock();
        if book.execute(&Command::CreateAccounts { now, accounts }) != Reply::default() {
            return Err(GameError::Book);
        }

        let mut game = Game {
            rules,
            cap: day.cap(),
            tick: day.tick(),
            book,
            venue: Venue::new(MARKET),
            slots: vec![0; tape.slots.len()],
            played: tape.played,
            agents,
            step: 0,
            keys: 0,
            dice: start.seed,
            first: 0,
            last: 0,
            flow: [0; 2],
            closed: false,
            heard: tape.heard,
            lately: if tape.heard.last == 0 {
                VecDeque::new()
            } else {
                lately(listing, tape.played, start.at)
            },
            start,
        };
        // Everybody who was waiting, oldest first, so that each has the
        // place in the queue it had.
        let mut there: Vec<(u64, usize)> = tape.slots.iter().copied().zip(0..).collect();
        there.sort_unstable();
        for (number, slot) in there {
            let Some(order) = tape.orders.get(number) else {
                continue;
            };
            let trader = Trader(order.party);
            let done = game.send(trader, order.side, order.price, order.quantity, Kind::Limit);
            game.slots[slot] = done.map_err(GameError::Market)?.number;
        }
        game.first = game.middle();
        Ok(game)
    }

    /// The rules it is played by.
    #[must_use]
    pub const fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Where it began.
    #[must_use]
    pub const fn start(&self) -> &Start {
        &self.start
    }

    /// Whether it has had its last step.
    #[must_use]
    pub const fn over(&self) -> bool {
        self.closed
    }

    /// The book everything is settled in.
    #[must_use]
    pub const fn book(&self) -> &Book {
        &self.book
    }

    /// The market.
    #[must_use]
    pub const fn venue(&self) -> &Venue {
        &self.venue
    }

    /// A digest of the book: two games that end with the same one had the
    /// same trades, to the last unit.
    #[must_use]
    pub fn digest(&self) -> Digest {
        self.book.digest()
    }

    /// Whether the book adds up, the market agrees with it, and the fees
    /// owed are the fees earned.
    pub fn check(&self) -> Result<(), Unsound> {
        self.book.check().map_err(Unsound::Book)?;
        self.venue.check(&self.book).map_err(Unsound::Market)?;
        let owed: i128 = self.agents.iter().map(|a| self.paid(a)).sum();
        if owed != self.holds(EARNED) {
            return Err(Unsound::Fees);
        }
        Ok(())
    }

    /// Plays one step. `moves` has [`ACTION`] numbers for each agent.
    pub fn step(&mut self, day: &Day, moves: &[i64]) -> Result<(), GameError> {
        if self.closed {
            return Err(GameError::Over);
        }
        let read: Option<Vec<Move>> = moves.chunks(ACTION).map(Move::read).collect();
        let moves = read
            .filter(|m| m.len() == self.agents.len())
            .ok_or(GameError::Move)?;
        let listing = day
            .listings()
            .get(self.start.listing)
            .ok_or(GameError::Start)?;

        self.flow = [0; 2];
        for agent in &mut self.agents {
            (agent.bought, agent.sold) = (0, 0);
        }
        for who in self.sequence() {
            self.settle(who, &moves[who])?;
        }

        self.step += 1;
        let until = match self.rules.pace {
            Pace::Millis(n) => u64::from(self.start.at) + u64::from(n) * u64::from(self.step),
            Pace::Acts(_) => u64::MAX,
        };
        let most = match self.rules.pace {
            Pace::Millis(_) => usize::MAX,
            Pace::Acts(n) => index(n),
        };
        for moved in listing.acts.iter().skip(self.played).take(most) {
            if u64::from(moved.at) >= until {
                break;
            }
            if let Act::Heard { price } = moved.act {
                self.heard.hear(moved.at, listing.opens, price);
                self.lately.push_back((moved.at, price));
                let then = moved.at.saturating_sub(SECOND);
                while self.lately.get(1).is_some_and(|(at, _)| *at <= then) {
                    self.lately.pop_front();
                }
            }
            self.act(&moved.act)?;
            self.played += 1;
        }

        if self.step == self.rules.steps {
            for who in 0..self.agents.len() {
                self.withdraw(who, Side::Buy, 0)?;
                self.withdraw(who, Side::Sell, 0)?;
            }
            for who in self.sequence() {
                self.close(who);
            }
            self.closed = true;
        }
        self.charge()
    }

    /// Writes what each agent sees, one after another, in the sequence of
    /// [`fields`].
    pub fn see(&self, day: &Day, out: &mut Vec<i64>) {
        let depth = index(self.rules.depth);
        let mut levels: [Vec<(u64, u64)>; 2] = [Vec::new(), Vec::new()];
        for side in [Side::Buy, Side::Sell] {
            let seen = &mut levels[at(side)];
            for order in self.venue.orders().waiting(side) {
                let full = seen.len() == depth;
                match seen.last_mut() {
                    Some((price, size)) if *price == order.price => *size += order.quantity,
                    _ if full => break,
                    _ => seen.push((order.price, order.quantity)),
                }
            }
        }
        let listing = day.listings().get(self.start.listing);
        let now = match self.rules.pace {
            Pace::Millis(n) => u64::from(self.start.at) + u64::from(n) * u64::from(self.step),
            Pace::Acts(_) => listing
                .and_then(|l| l.acts.get(self.played.checked_sub(1)?))
                .map_or(self.start.at, |m| m.at.max(self.start.at))
                .into(),
        };
        let closes = listing.map_or(0, |l| u64::from(l.closes));
        let middle = self.middle();
        let then = now.saturating_sub(u64::from(SECOND));
        let before = self
            .lately
            .iter()
            .rev()
            .find(|(at, _)| u64::from(*at) <= then);
        let heard = [
            self.heard.last,
            before.map_or(0, |(_, price)| *price),
            self.heard.open,
        ];
        for agent in &self.agents {
            let (bid, ask) = (self.waits(agent, Side::Buy), self.waits(agent, Side::Sell));
            let position = self.position(agent);
            let cash = self.cash(agent);
            out.extend([
                i64::from(if self.closed {
                    0
                } else {
                    self.rules.steps - self.step
                }),
                whole(closes) - whole(now),
                middle,
                position,
                agent.goal,
                whole(cash),
                whole(self.paid(agent)),
                whole(self.worth(agent, middle)),
            ]);
            out.extend(bid.into_iter().chain(ask));
            out.extend(
                [
                    agent.bought,
                    agent.sold,
                    self.flow[at(Side::Buy)],
                    self.flow[at(Side::Sell)],
                    self.last,
                ]
                .map(whole),
            );
            out.push(agent.refused);
            for seen in &levels {
                for level in 0..depth {
                    let (price, size) = seen.get(level).copied().unwrap_or_default();
                    out.extend([whole(price), whole(size)]);
                }
            }
            out.extend(heard.map(i64::from));
        }
    }

    /// Twice what each agent has made: when the game is over, in cash.
    #[must_use]
    pub fn scores(&self) -> Vec<i64> {
        let middle = self.middle();
        let score = |a| whole(self.worth(a, middle));
        self.agents.iter().map(score).collect()
    }

    /// The agents in the sequence they move this time.
    fn sequence(&mut self) -> Vec<usize> {
        let mut who: Vec<usize> = (0..self.agents.len()).collect();
        for i in (1..who.len()).rev() {
            let below = u64::try_from(i).unwrap_or(0) + 1;
            let j = usize::try_from(self.roll() % below).unwrap_or(0);
            who.swap(i, j);
        }
        who
    }

    /// The next number of the game's own dice (splitmix64).
    fn roll(&mut self) -> u64 {
        self.dice = self.dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.dice;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Sends one order to the market and notes who traded.
    fn send(
        &mut self,
        trader: Trader,
        side: Side,
        price: u64,
        quantity: u64,
        kind: Kind,
    ) -> Result<Accepted, Refusal> {
        self.keys += 1;
        let place = Place {
            trader,
            key: self.keys,
            side,
            price,
            quantity,
            kind,
        };
        let done = sure(self.venue.place(&mut self.book, 0, DATE, &place))?;
        for trade in &done.trades {
            self.last = trade.price;
            self.flow[at(side)] += trade.quantity;
            for (party, bought) in [(trade.buyer, true), (trade.seller, false)] {
                let Some(agent) = agent(&mut self.agents, party) else {
                    continue;
                };
                let rate = if party == trader {
                    self.rules.fee.taker
                } else {
                    self.rules.fee.maker
                };
                let fee = &self.rules.fee;
                agent.owes += fee.on(rate, trade.price, trade.quantity, self.cap);
                if bought {
                    agent.bought += trade.quantity;
                } else {
                    agent.sold += trade.quantity;
                }
            }
        }
        Ok(done)
    }

    /// Plays one recorded act.
    fn act(&mut self, act: &Act) -> Result<(), GameError> {
        let wrong = GameError::Market;
        match *act {
            Act::Rest {
                slot,
                side,
                price,
                quantity,
            } => {
                let (price, mut left) = (u64::from(price), u64::from(quantity));
                let trader = Trader(waiting(side));
                self.slots[index(slot)] = 0;
                // One order meets only so many others. If agents have put
                // more in its way, the rest of it comes in behind.
                while left > 0 {
                    let done = self.send(trader, side, price, left, Kind::Limit);
                    let done = done.map_err(wrong)?;
                    if done.resting > 0 {
                        self.slots[index(slot)] = done.number;
                    }
                    left = done.stop.map_or(0, |_| done.dropped);
                }
            }
            Act::Take {
                side,
                price,
                quantity,
            } => {
                let (price, mut left) = (u64::from(price), u64::from(quantity));
                let kind = Kind::ImmediateOrCancel;
                // One order meets only so many others. The recorded one may
                // have met more.
                while left > 0 {
                    let done = self.send(Trader(TAKERS), side, price, left, kind);
                    let done = done.map_err(wrong)?;
                    left = done.stop.map_or(0, |_| done.dropped);
                }
            }
            Act::Gone { slot } => {
                let number = std::mem::take(&mut self.slots[index(slot)]);
                if let Some(order) = self.venue.orders().get(number) {
                    let trader = Trader(order.party);
                    self.cancel(trader, number)?;
                }
            }
            Act::Heard { .. } => {}
        }
        Ok(())
    }

    fn cancel(&mut self, trader: Trader, number: u64) -> Result<Order, GameError> {
        sure(self.venue.cancel(&mut self.book, 0, DATE, trader, number)).map_err(GameError::Market)
    }

    /// Makes an agent's waiting orders what its move asks for. An order
    /// that is where it should be already keeps its place in the queue.
    fn settle(&mut self, who: usize, wants: &Move) -> Result<(), GameError> {
        // Both sides give way before either comes in, so that an agent
        // which moves up does not meet the order it is moving.
        let mut comes = [None; 2];
        let mut quotes = [(Side::Buy, wants.bid), (Side::Sell, wants.ask)].map(|(side, quote)| {
            let quantity = quote.quantity.min(self.room(who, side)).max(0);
            let quantity = u64::try_from(quantity).ok().filter(|q| *q > 0);
            let price = self.price(who, side, quote.better, wants.takes);
            (side, price.zip(quantity))
        });
        // An agent whose own two orders would meet has asked for more of a
        // narrow spread than there is: both give way alike until they fit.
        if let ([(_, Some((bid, _))), (_, Some((ask, _)))], false) = (&mut quotes, wants.takes) {
            let tick = u64::from(self.tick);
            let back = (*bid + tick).saturating_sub(*ask).div_ceil(2 * tick) * tick;
            (*bid, *ask) = (bid.saturating_sub(back), *ask + back);
        }
        for (side, quote) in quotes {
            // Given way to a price there is none of: nothing is quoted.
            let on = tick_range(self.cap, self.tick);
            let Some((price, quantity)) = quote.filter(|(p, _)| on.contains(p)) else {
                self.withdraw(who, side, 0)?;
                continue;
            };
            let [there, _, _] = self.waits(&self.agents[who], side);
            let stays = u64::try_from(there).ok() == Some(price);
            // Too much, or at another price: the newest go, down to what
            // is wanted, and what then is missing comes in at the back.
            let left = self.withdraw(who, side, if stays { quantity } else { 0 })?;
            if quantity > left {
                comes[at(side)] = Some((price, quantity - left));
            }
        }
        for side in [Side::Buy, Side::Sell] {
            let Some((price, quantity)) = comes[at(side)] else {
                continue;
            };
            let trader = self.agents[who].trader;
            match self.send(trader, side, price, quantity, Kind::Limit) {
                Ok(done) if done.resting > 0 => {
                    self.agents[who].waits[at(side)].push(done.number);
                }
                Ok(_) => {}
                Err(_) => self.agents[who].refused += 1,
            }
        }
        Ok(())
    }

    /// Cancels an agent's newest orders on `side` until no more than
    /// `most` waits, and says how much still does.
    fn withdraw(&mut self, who: usize, side: Side, most: u64) -> Result<u64, GameError> {
        let mut waits = std::mem::take(&mut self.agents[who].waits[at(side)]);
        let left = |game: &Game, number: &u64| {
            let order = game.venue.orders().get(*number);
            order.map_or(0, |o| o.quantity)
        };
        waits.retain(|n| left(self, n) > 0);
        let mut total: u64 = waits.iter().map(|n| left(self, n)).sum();
        while total > most {
            let Some(number) = waits.pop() else { break };
            total -= self.cancel(self.agents[who].trader, number)?.quantity;
        }
        self.agents[who].waits[at(side)] = waits;
        Ok(total)
    }

    /// The price an agent's quote names, if there is anything to name it
    /// by: the best price of its side, or if nobody else is there, one
    /// tick from the best of the other.
    fn price(&self, who: usize, side: Side, better: i64, takes: bool) -> Option<u64> {
        let own = self.agents[who].trader.0;
        let best = |s: Side| {
            let mut others = self.venue.orders().waiting(s).filter(|o| o.party != own);
            others.next().map(|o| whole(o.price))
        };
        let (cap, tick) = (i64::from(self.cap), i64::from(self.tick));
        // Towards the other side.
        let on = match side {
            Side::Buy => tick,
            Side::Sell => -tick,
        };
        let across = best(side.opposite());
        // Prices of the recorded orders need not be on the agents' ticks;
        // an agent's own are, rounded away from the other side.
        let base = best(side).or(across.map(|a| a - on))?;
        let base = match side {
            Side::Buy => base.div_euclid(tick) * tick,
            Side::Sell => -(-base).div_euclid(tick) * tick,
        };
        let top = (cap - 1).div_euclid(tick) * tick;
        let mut price = base
            .saturating_add(better.saturating_mul(on))
            .clamp(tick, top);
        if let (false, Some(across)) = (takes, across) {
            price = match side {
                Side::Buy => price.min((across - 1).div_euclid(tick) * tick),
                Side::Sell => price.max((across.div_euclid(tick) + 1) * tick),
            };
        }
        // Held back to a price there is none of: nothing is quoted.
        let price = u64::try_from(price).ok()?;
        tick_range(self.cap, self.tick)
            .contains(&price)
            .then_some(price)
    }

    /// How much more an agent may buy, or sell, before it is as far from
    /// nothing and from its goal as the rules let it be.
    fn room(&self, who: usize, side: Side) -> i64 {
        let agent = &self.agents[who];
        let (hold, position) = (i64::from(self.rules.hold), self.position(agent));
        match side {
            Side::Buy => agent.goal.max(0) + hold - position,
            Side::Sell => position + hold - agent.goal.min(0),
        }
    }

    /// Trades an agent from where it is to its goal, at whatever prices
    /// there are. If the other side runs out, it stays where it is.
    fn close(&mut self, who: usize) {
        let agent = &self.agents[who];
        let (trader, off) = (agent.trader, agent.goal - self.position(agent));
        let side = if off > 0 { Side::Buy } else { Side::Sell };
        let price = match side {
            Side::Buy => u64::from(self.cap) - 1,
            Side::Sell => 1,
        };
        let mut left = off.unsigned_abs();
        while left > 0 {
            match self.send(trader, side, price, left, Kind::ImmediateOrCancel) {
                Ok(done) if !done.trades.is_empty() => left = done.dropped,
                Ok(_) => break,
                Err(_) => {
                    self.agents[who].refused += 1;
                    break;
                }
            }
        }
    }

    /// Writes the step's fees into the book.
    fn charge(&mut self) -> Result<(), GameError> {
        let mut transfers = Vec::new();
        for agent in &mut self.agents {
            let owes = std::mem::take(&mut agent.owes);
            if owes > 0 {
                self.keys += 1;
                let id = TransferId(CLERK << 64 | u128::from(self.keys));
                let ledger = MARKET.ledger(Side::Buy);
                let t = Transfer::new(id, owed(agent.trader), EARNED, owes, ledger, DATE);
                transfers.push(t.with_code(FEE));
            }
        }
        if transfers.is_empty() {
            return Ok(());
        }
        let now = self.book.clock();
        let done = self
            .book
            .execute(&Command::CreateTransfers { now, transfers });
        if done == Reply::default() {
            Ok(())
        } else {
            Err(GameError::Book)
        }
    }

    /// Twice the middle price.
    fn middle(&self) -> i64 {
        let best = |side| self.venue.orders().best(side).map(|o| whole(o.price));
        best(Side::Buy).unwrap_or(0) + best(Side::Sell).unwrap_or(i64::from(self.cap))
    }

    /// What is in an account, less what has gone out of it.
    fn holds(&self, id: AccountId) -> i128 {
        let side = |n: u128| i128::try_from(n).unwrap_or(i128::MAX);
        self.book
            .account(id)
            .map_or(0, |a| side(a.credits_posted) - side(a.debits_posted))
    }

    /// What an agent has more of than at the start, in the account it buys
    /// from (cash) or sells from (units).
    fn gained(&self, side: Side, agent: &Agent) -> i128 {
        let had = i128::try_from(PLENTY).unwrap_or(i128::MAX);
        self.holds(MARKET.account(side, agent.trader)) - had
    }

    /// The fees an agent has paid.
    fn paid(&self, agent: &Agent) -> i128 {
        -self.holds(owed(agent.trader))
    }

    /// The cash an agent has gained, its fees taken off.
    fn cash(&self, agent: &Agent) -> i128 {
        self.gained(Side::Buy, agent) - self.paid(agent)
    }

    /// What an agent has bought, less what it has sold.
    fn position(&self, agent: &Agent) -> i64 {
        whole(self.gained(Side::Sell, agent))
    }

    /// Twice what an agent is worth. While the game runs, what it holds
    /// beyond its goal is worth the middle price. Afterwards anything it
    /// still has too much is worth nothing and anything it still lacks
    /// costs the most there is, with the fee on it, because nobody was left
    /// to trade with.
    fn worth(&self, agent: &Agent, middle: i64) -> i128 {
        let off = i128::from(self.position(agent) - agent.goal);
        let each = match (self.closed, off < 0) {
            (false, _) => middle,
            (true, true) => 2 * i64::from(self.cap),
            (true, false) => 0,
        };
        let lacks = if self.closed { off.min(0) } else { 0 };
        let lacks = u64::try_from(-lacks).unwrap_or(u64::MAX);
        let fee = &self.rules.fee;
        let fee = fee.on(fee.taker, self.cap.into(), lacks, self.cap);
        2 * (self.cash(agent) - i128::try_from(fee).unwrap_or(i128::MAX))
            + off * i128::from(each)
            + i128::from(agent.goal) * i128::from(self.first)
    }

    /// An agent's orders on one side: their price, what is left of them,
    /// and how much waits ahead of the first at that price.
    fn waits(&self, agent: &Agent, side: Side) -> [i64; 3] {
        let orders = self.venue.orders();
        let mine = |n: &u64| orders.get(*n);
        let mut own = agent.waits[at(side)].iter().filter_map(mine).peekable();
        let Some(first) = own.peek().copied() else {
            return [0; 3];
        };
        let left: u64 = own.map(|o| o.quantity).sum();
        let ahead: u64 = orders
            .waiting(side)
            .skip_while(|o| o.price != first.price)
            .take_while(|o| o.number != first.number)
            .map(|o| o.quantity)
            .sum();
        [first.price, left, ahead].map(whole)
    }
}

/// The account in which an agent owes its fees. It may go below nothing,
/// so a fee is never what stops a trade.
const fn owed(trader: Trader) -> AccountId {
    AccountId(OWED | trader.0 as u128)
}

fn agent(agents: &mut [Agent], trader: Trader) -> Option<&mut Agent> {
    let at = trader.0.checked_sub(FIRST)?;
    agents.get_mut(usize::try_from(at).ok()?)
}
