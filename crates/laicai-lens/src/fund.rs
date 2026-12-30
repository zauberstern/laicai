//! Which account pays which bill.
//!
//! A family with nine accounts at four banks has the money for the calls of
//! the month, and still misses one: it is at the wrong bank on the day, or
//! the account that has it may not be used for this. [`plan`] is given what
//! is in every pot and what comes in when, the bills with the day each is
//! due, which pot may pay which bill at what cost, and how money can be
//! moved between pots and how long that takes. It pays every bill for the
//! least cost there is, or shows why nobody could.
//!
//! The why is a theorem of Gale (1957, the *supply and demand theorem* in
//! Jungnickel, section 7.7): if the bills cannot all be paid, there is a
//! set of them that together need more than everything that can reach them
//! in time. [`Short`] names that set, what it needs and what it can have.
//! No cleverer plan helps, and only money for those bills does.
//!
//! Money is laid out over the days: a pot is a place on each day, what is
//! not used waits for the next, and a bill is paid out of the day it is
//! due. [`crate::flow`] finds the plan and proves it. Costs are in
//! proportion to what is moved. A fee that is the same for any amount is
//! not, and makes this a different and much harder question; it is not
//! answered here.

use crate::flow::{self, Arc, ENDLESS, Fault};

/// The most days a plan looks ahead.
pub const DAYS: u32 = 730;

/// Money in a pot, from a day on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comes {
    /// Which pot.
    pub pot: u32,
    /// The day, today being nought.
    pub day: u32,
    /// How much.
    pub amount: u64,
}

/// Something to pay, whole and on its day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bill {
    /// How much.
    pub amount: u64,
    /// The day it is due.
    pub due: u32,
}

/// A pot that may pay a bill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    /// The pot.
    pub pot: u32,
    /// The bill, by its place.
    pub bill: u32,
    /// What it costs, in millionths of the amount.
    pub cost: u64,
}

/// A way to move money from one pot to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    /// Out of this pot.
    pub from: u32,
    /// Into this one.
    pub to: u32,
    /// How many days it is on its way.
    pub days: u32,
    /// What it costs, in millionths of the amount.
    pub cost: u64,
}

/// All that has to be known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    /// How many pots there are.
    pub pots: u32,
    /// What is in them and what comes.
    pub comes: Vec<Comes>,
    /// What is to be paid.
    pub bills: Vec<Bill>,
    /// Which pot may pay what.
    pub ways: Vec<Way>,
    /// How money gets from pot to pot.
    pub moves: Vec<Move>,
}

/// How every bill is paid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The way by its place, and how much goes there. The day is the bill's.
    pub pays: Vec<(usize, u64)>,
    /// The move by its place, the day it is sent, and how much.
    pub moved: Vec<(usize, u32, u64)>,
    /// What it all costs, in millionths of the smallest unit. No plan costs
    /// less.
    pub cost: u128,
}

/// Bills that need more than can reach them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Short {
    /// The bills, by their places.
    pub bills: Vec<usize>,
    /// What they come to.
    pub need: u64,
    /// The most that can be there for them in time.
    pub have: u64,
}

/// Why there is no plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    /// This of [`Question::comes`] is for a pot there is not or a day
    /// beyond [`DAYS`].
    Comes(usize),
    /// This bill is of nothing or due beyond [`DAYS`].
    Bill(usize),
    /// This way names a pot or a bill there is not, or costs too much.
    Way(usize),
    /// This move names a pot there is not, goes nowhere, takes too long or
    /// costs too much.
    Move(usize),
    /// It is more than can be counted.
    TooMuch,
    /// The money is not there.
    Short(Short),
    /// An answer did not pass its own proof: a mistake in this code.
    Unproven(Fault),
}

/// Finds the cheapest way to pay every bill on its day.
///
/// # Errors
///
/// See [`No`]. Of [`No::Short`] nobody can do better.
pub fn plan(question: &Question) -> Result<Plan, No> {
    fit(question)?;
    let last = question.bills.iter().map(|b| b.due).max().unwrap_or(0);
    let days = last + 1;
    let pots = question.pots.checked_mul(days).ok_or(No::TooMuch)?;
    let bills = u32::try_from(question.bills.len()).map_err(|_| No::TooMuch)?;
    let places = pots.checked_add(bills).and_then(|n| n.checked_add(2));
    let places = places.filter(|n| *n < u32::MAX / 16).ok_or(No::TooMuch)?;
    let (source, target) = (places - 2, places - 1);
    let place = |pot: u32, day: u32| pot * days + day;
    let arc = |from, to, room, cost| Arc {
        from,
        to,
        room,
        cost,
    };

    let mut arcs: Vec<Arc> = Vec::new();
    for way in &question.ways {
        let bill = question.bills[way.bill as usize];
        let from = place(way.pot, bill.due);
        arcs.push(arc(from, pots + way.bill, bill.amount, way.cost));
    }
    let mut sendings = Vec::new();
    for (at, m) in question.moves.iter().enumerate() {
        for day in 0..days.saturating_sub(m.days) {
            sendings.push((at, day));
            let to = place(m.to, day + m.days);
            arcs.push(arc(place(m.from, day), to, ENDLESS, m.cost));
        }
    }
    let first_bill = arcs.len();
    for (at, bill) in (pots..).zip(&question.bills) {
        arcs.push(arc(at, target, bill.amount, 0));
    }
    for comes in question.comes.iter().filter(|c| c.day < days) {
        arcs.push(arc(source, place(comes.pot, comes.day), comes.amount, 0));
    }
    for pot in 0..question.pots {
        arcs.extend((1..days).map(|day| arc(place(pot, day - 1), place(pot, day), ENDLESS, 0)));
    }

    let mut sent = flow::send(places, &arcs, source, target).map_err(No::Unproven)?;
    let need: u64 = question.bills.iter().map(|b| b.amount).sum();
    if sent.amount < need {
        // Of all the cuts, the one nearest the bills blames the fewest.
        sent.reached = flow::beyond_help(places, &arcs, target, &sent);
        flow::verify(places, &arcs, source, target, &sent).map_err(No::Unproven)?;
        let bills = (0..question.bills.len()).filter(|b| !sent.reached[pots as usize + b]);
        let bills: Vec<usize> = bills.collect();
        let of_them: u64 = bills.iter().map(|b| question.bills[*b].amount).sum();
        return Err(No::Short(Short {
            bills,
            need: of_them,
            have: of_them - (need - sent.amount),
        }));
    }
    flow::verify(places, &arcs, source, target, &sent).map_err(No::Unproven)?;
    let ways = question.ways.len();
    let used = |(at, through): (usize, &u64)| (*through > 0).then_some((at, *through));
    let pays = sent.through[..ways].iter().enumerate().filter_map(used);
    let moved = sent.through[ways..first_bill].iter().zip(&sendings);
    let moved = moved.filter(|(through, _)| **through > 0);
    let moved = moved.map(|(through, (at, day))| (*at, *day, *through));
    let cost = arcs.iter().zip(&sent.through);
    Ok(Plan {
        pays: pays.collect(),
        moved: moved.collect(),
        cost: cost.map(|(a, t)| u128::from(a.cost) * u128::from(*t)).sum(),
    })
}

fn fit(question: &Question) -> Result<(), No> {
    let pots = question.pots;
    let first = |found: Option<usize>, no: fn(usize) -> No| found.map_or(Ok(()), |at| Err(no(at)));
    let bad = |c: &Comes| c.pot >= pots || c.day > DAYS;
    first(question.comes.iter().position(bad), No::Comes)?;
    let bad = |b: &Bill| b.amount == 0 || b.due > DAYS;
    first(question.bills.iter().position(bad), No::Bill)?;
    let bad = |w: &Way| {
        w.pot >= pots || w.bill as usize >= question.bills.len() || w.cost > flow::DEAREST
    };
    first(question.ways.iter().position(bad), No::Way)?;
    let bad = |m: &Move| {
        m.from >= pots || m.to >= pots || m.from == m.to || m.days > DAYS || m.cost > flow::DEAREST
    };
    first(question.moves.iter().position(bad), No::Move)?;
    let all = question.comes.iter().map(|c| c.amount);
    let all = all.chain(question.bills.iter().map(|b| b.amount));
    if all.map(u128::from).sum::<u128>() >= u128::from(ENDLESS / 4) {
        return Err(No::TooMuch);
    }
    Ok(())
}
