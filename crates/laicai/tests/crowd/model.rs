//! What one client's agents and reviewers may be told, by a book that does
//! one thing after another, and a search for an order in which it could have.
//!
//! This knows nothing of how laicai does it. A history of who asked what and
//! was told what is linearizable if every call can be given one moment
//! between its question and its answer such that [`Books::after`] would have
//! answered the same (Herlihy and Wing, 1990). The search keeps every state
//! the book could be in and lets go of those an answer rules out, as Lowe's
//! just-in-time linearization does.

use std::collections::{BTreeMap, BTreeSet};

/// What a unit costs, in cents. It never changes.
pub(crate) const PRICE: u64 = 1_000;

/// How many securities there are. Of each, one trade waits at a time.
pub(crate) const SECURITIES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Trade {
    pub(crate) buys: bool,
    pub(crate) security: usize,
    pub(crate) units: u64,
}

/// What a client has: cents, and units of each security.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Worth {
    pub(crate) cash: u64,
    pub(crate) units: [u64; SECURITIES],
}

/// A client's books, in as few words as will do.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Books {
    worth: Worth,
    waiting: BTreeMap<u64, Trade>,
    /// Numbers of proposals that were decided. None is taken twice.
    decided: BTreeSet<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// What the client has.
    Worth,
    /// What the client would have after this.
    Try(Trade),
    Propose(u64, Trade),
    /// Approve the proposal with this number, or decline it.
    Decide(u64, bool),
    /// What waits for a person.
    Queue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Told {
    Has(Worth),
    /// What the client would have in cents, and in units of what is traded.
    Tried {
        cash: u64,
        units: u64,
    },
    Queue(BTreeSet<u64>),
    Done,
    Refused,
}

impl Books {
    pub(crate) fn new(worth: Worth) -> Books {
        Books {
            worth,
            waiting: BTreeMap::new(),
            decided: BTreeSet::new(),
        }
    }

    /// What is left once `trade` is done and `held` cents are not to be had.
    fn traded(&self, trade: Trade, held: u64) -> Option<Worth> {
        let Worth { cash, mut units } = self.worth;
        let (value, has) = (trade.units * PRICE, &mut units[trade.security]);
        let cash = if trade.buys {
            *has += trade.units;
            cash.checked_sub(held)?.checked_sub(value)? + held
        } else {
            *has = has.checked_sub(trade.units)?;
            cash + value
        };
        Some(Worth { cash, units })
    }

    /// Whether a new proposal with this number is taken.
    fn takes(&self, id: u64, trade: Trade) -> bool {
        let known = self.waiting.contains_key(&id) || self.decided.contains(&id);
        let mut others = self.waiting.values();
        let bought = others.clone().filter(|other| other.buys);
        let held = bought.map(|other| other.units * PRICE).sum();
        !known
            && others.all(|other| other.security != trade.security)
            && self.traded(trade, held).is_some()
    }

    /// What is answered, and what the books are then.
    fn after(&self, ask: Ask) -> (Books, Told) {
        let mut then = self.clone();
        let told = match ask {
            Ask::Worth => Told::Has(self.worth),
            Ask::Try(trade) => match self.traded(trade, 0) {
                None => Told::Refused,
                Some(Worth { cash, units }) => Told::Tried {
                    cash,
                    units: units[trade.security],
                },
            },
            Ask::Queue => Told::Queue(self.waiting.keys().copied().collect()),
            Ask::Propose(id, trade) if self.takes(id, trade) => {
                then.waiting.insert(id, trade);
                Told::Done
            }
            Ask::Propose(..) => Told::Refused,
            Ask::Decide(id, post) => match then.waiting.remove(&id) {
                None => Told::Refused,
                Some(trade) => {
                    then.decided.insert(id);
                    if post {
                        then.worth = self.traded(trade, 0).expect("it was set aside");
                    }
                    Told::Done
                }
            },
        };
        (then, told)
    }
}

/// One call, with the moments it began and ended. Moments are numbers that
/// rise. Only the calls that one death ended share theirs.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub(crate) ask: Ask,
    pub(crate) from: u64,
    /// When the answer was there, or when the server that was asked had died.
    pub(crate) to: u64,
    /// `None` if the server died first. It may have been done or not.
    pub(crate) told: Option<Told>,
}

/// The books, and which of the calls under way have been done in them.
type State = (Books, BTreeSet<usize>);

/// Finds an order in which one book could have answered all of `calls`, and
/// returns the states it could be in at the end.
pub(crate) fn linearize(start: &Books, calls: &[Call]) -> Result<Vec<Books>, String> {
    let mut moments = BTreeSet::new();
    for (n, call) in calls.iter().enumerate() {
        assert!(call.from < call.to, "{call:?} ends before it begins");
        moments.extend([(call.from, false, n), (call.to, true, n)]);
    }
    let mut states: BTreeSet<State> = BTreeSet::from([(start.clone(), BTreeSet::new())]);
    let mut under_way: BTreeSet<usize> = BTreeSet::new();
    for (_, ends, n) in moments {
        if !ends {
            under_way.insert(n);
            continue;
        }
        let mut then = with(n, &states, &under_way, calls);
        if calls[n].told.is_none() {
            // Never done is as good.
            then.extend(
                states
                    .iter()
                    .filter(|(_, done)| !done.contains(&n))
                    .cloned(),
            );
        }
        if then.is_empty() {
            let (books, _) = states.first().expect("there was one before");
            return Err(format!(
                "no order of the calls explains {:?}, with {} other(s) under way.\nBefore it the books could be, in {} way(s), {books:?}",
                calls[n],
                under_way.len() - 1,
                states.len()
            ));
        }
        under_way.remove(&n);
        states = then;
    }
    let mut books: Vec<_> = states.into_iter().map(|(books, _)| books).collect();
    books.dedup();
    Ok(books)
}

/// Every state in which call `n` has been done, by doing any of those under
/// way in any order. What is under way stays in the second half, `n` does not.
fn with(
    n: usize,
    states: &BTreeSet<State>,
    under_way: &BTreeSet<usize>,
    calls: &[Call],
) -> BTreeSet<State> {
    let mut found = BTreeSet::new();
    let mut seen = states.clone();
    let mut next: Vec<State> = states.iter().cloned().collect();
    while let Some((books, mut done)) = next.pop() {
        if done.remove(&n) {
            found.insert((books, done));
            continue;
        }
        for &other in under_way.difference(&done) {
            let (then, told) = books.after(calls[other].ask);
            if calls[other].told.as_ref().is_some_and(|said| *said != told) {
                continue;
            }
            let mut done = done.clone();
            done.insert(other);
            let state = (then, done);
            if seen.insert(state.clone()) {
                next.push(state);
            }
        }
    }
    found
}
