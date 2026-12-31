//! Who gives up how much of a position when another account cannot pay.
//!
//! A venue that has to close the position of an account with nothing left, and
//! finds nobody to take it, takes it out of the positions on the other side.
//! [`Rule::Leverage`] cuts the accounts that hold the most for what they are
//! worth down to one common leverage and touches nobody below it (the rule of
//! arXiv 2603.15963). Whatever the price does next, no other choice leaves
//! less that somebody cannot pay. [`Rule::Even`] is for one price: of all the
//! choices that leave the least unpaid there, it takes the one that cuts
//! everybody by the most equal share (after arXiv 2612.40535).
//!
//! Both are one question. Units are given out one at a time, each to whoever
//! would then have the least for their weight, between the fewest and the most
//! they may keep. [`cut`] answers it and [`check`] holds an answer against it
//! without looking at how it was found. Of two accounts that are as good, the
//! one named first keeps the unit, so there is one answer, and to cut twice is
//! to cut once by the sum.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

/// A position on the side that is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// How much is held, in the smallest part there is.
    pub units: u64,
    /// What the account is worth, in minor units of money.
    pub worth: u64,
}

/// How far the price goes against everybody: `parts` units held lose `lost`
/// minor units of money.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    /// The money.
    pub lost: u64,
    /// The units.
    pub parts: u64,
}

/// By what the cuts are shared out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The most leveraged first, down to one leverage.
    Leverage,
    /// By equal shares, as far as nobody more than need be is left unable to
    /// pay if the price goes this far.
    Even(Move),
}

/// Why nothing can be cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// The account at this place holds nothing or is worth nothing. One that
    /// is worth nothing is to be closed, not cut.
    Account(usize),
    /// More is to be cut than all of them hold.
    TooMuch,
    /// What they hold or are worth adds up to more than a signed 64-bit
    /// number counts.
    TooLarge,
    /// The price does not move, or by more than can be counted.
    Move,
}

/// What is wrong with an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The question has no answer.
    Unfit(Unfit),
    /// It speaks of more or fewer accounts.
    Shape,
    /// The account at this place keeps more than it had, or, by
    /// [`Rule::Even`], so much or so little that more than need be could stay
    /// unpaid.
    Bounds(usize),
    /// What is kept is not what was to be left.
    Sum,
    /// The first account keeps a unit that by the rule the second one keeps.
    Order(usize, usize),
}

/// How much an account may keep, and by what it is weighed.
#[derive(Clone, Copy)]
struct Room {
    weight: u64,
    least: u64,
    most: u64,
    /// The highest level at which the units still have to be worked out.
    full: u128,
}

/// Levels are units for each unit of weight, in parts of two to this.
const PARTS: u32 = 63;

impl Room {
    fn new(weight: u64, least: u64, most: u64) -> Room {
        Room {
            weight,
            least,
            most,
            full: ((u128::from(most) + 1) << PARTS) / u128::from(weight),
        }
    }

    fn at(&self, level: u128) -> u64 {
        if level > self.full {
            return self.most;
        }
        let units = (u128::from(self.weight) * level) >> PARTS;
        u64::try_from(units).map_or(self.most, |u| u.clamp(self.least, self.most))
    }
}

/// So many units in the hands of the account at a place. What is less for
/// its weight comes first.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Turn {
    units: u64,
    weight: u64,
    at: usize,
}

impl Ord for Turn {
    fn cmp(&self, other: &Turn) -> Ordering {
        let ours = u128::from(self.units) * u128::from(other.weight);
        let theirs = u128::from(other.units) * u128::from(self.weight);
        ours.cmp(&theirs).then(self.at.cmp(&other.at))
    }
}

impl PartialOrd for Turn {
    fn partial_cmp(&self, other: &Turn) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// What each account keeps when `cut` units are taken from all of them
/// together.
///
/// # Errors
///
/// The question is none.
pub fn cut(held: &[Held], cut: u64, rule: Rule) -> Result<Vec<u64>, Unfit> {
    let (rooms, left) = rooms(held, cut, rule)?;
    let share = |level: u128| -> Vec<u64> { rooms.iter().map(|r| r.at(level)).collect() };
    // The highest level that does not give out too much, by halving.
    let (mut low, mut high) = (0, 1_u128 << (2 * PARTS));
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if share(middle).iter().sum::<u64>() <= left {
            low = middle;
        } else {
            high = middle;
        }
    }
    // What is over is no more than one unit for each account.
    let mut kept = share(low);
    let mut over = left - kept.iter().sum::<u64>();
    let next = |at: usize, kept: u64| {
        let Room { weight, most, .. } = rooms[at];
        let units = kept + 1;
        (kept < most).then_some(Reverse(Turn { units, weight, at }))
    };
    let turns = kept.iter().enumerate();
    let mut turns: BinaryHeap<_> = turns.filter_map(|(at, kept)| next(at, *kept)).collect();
    while over > 0
        && let Some(Reverse(turn)) = turns.pop()
    {
        kept[turn.at] = turn.units;
        over -= 1;
        turns.extend(next(turn.at, turn.units));
    }
    Ok(kept)
}

/// Whether `kept` is the answer, in one pass over the accounts.
///
/// # Errors
///
/// It is not, and why.
pub fn check(held: &[Held], cut: u64, rule: Rule, kept: &[u64]) -> Result<(), Fault> {
    let (rooms, left) = rooms(held, cut, rule).map_err(Fault::Unfit)?;
    if kept.len() != held.len() {
        return Err(Fault::Shape);
    }
    // The last unit that was given out, and the first that was not.
    let (mut last, mut first): (Option<Turn>, Option<Turn>) = (None, None);
    let mut sum = 0_u128;
    for (at, (room, kept)) in rooms.iter().zip(kept).enumerate() {
        if !(room.least..=room.most).contains(kept) {
            return Err(Fault::Bounds(at));
        }
        sum += u128::from(*kept);
        let weight = room.weight;
        if *kept > room.least {
            let units = *kept;
            last = last.max(Some(Turn { units, weight, at }));
        }
        if *kept < room.most {
            let units = kept + 1;
            let turn = Turn { units, weight, at };
            first = Some(first.map_or(turn, |f| f.min(turn)));
        }
    }
    if sum != u128::from(left) {
        return Err(Fault::Sum);
    }
    match (last, first) {
        (Some(last), Some(first)) if last > first => Err(Fault::Order(last.at, first.at)),
        _ => Ok(()),
    }
}

/// What the accounts together could not pay if they kept `kept` and the
/// price went so far, in as many parts of a minor unit as the move has.
///
/// # Errors
///
/// [`Unfit::Move`] and [`Unfit::TooLarge`]: it cannot be counted.
pub fn unpaid(held: &[Held], kept: &[u64], go: Move) -> Result<u128, Unfit> {
    fit(held, 0)?;
    go.fit()?;
    let mut sum = 0_u128;
    for (held, kept) in held.iter().zip(kept) {
        let lost = u128::from(*kept) * u128::from(go.lost);
        let short = lost.saturating_sub(u128::from(held.worth) * u128::from(go.parts));
        sum = sum.checked_add(short).ok_or(Unfit::TooLarge)?;
    }
    Ok(sum)
}

/// The least that can stay unpaid after a cut of so much, whoever is cut, if
/// units could be divided: what is lost less what there is to pay it with.
///
/// # Errors
///
/// The question is none.
pub fn least_unpaid(held: &[Held], cut: u64, go: Move) -> Result<u128, Unfit> {
    let left = fit(held, cut)?;
    go.fit()?;
    let can = held.iter().map(|h| {
        let lost = u128::from(h.units) * u128::from(go.lost);
        lost.min(u128::from(h.worth) * u128::from(go.parts))
    });
    Ok((u128::from(left) * u128::from(go.lost)).saturating_sub(can.sum()))
}

impl Move {
    fn fit(self) -> Result<(), Unfit> {
        // So that no sum of losses, and none of worths, leaves 128 bits.
        let fine = 1..=u64::MAX / 2;
        let fits = fine.contains(&self.lost) && fine.contains(&self.parts);
        fits.then_some(()).ok_or(Unfit::Move)
    }
}

/// Whether the accounts can be counted, and how much is left after the cut.
fn fit(held: &[Held], cut: u64) -> Result<u64, Unfit> {
    if let Some(at) = held.iter().position(|h| h.units == 0 || h.worth == 0) {
        return Err(Unfit::Account(at));
    }
    let sum = |of: fn(&Held) -> u64| {
        let sum = held.iter().map(|h| u128::from(of(h))).sum::<u128>();
        i64::try_from(sum).map_err(|_| Unfit::TooLarge)
    };
    let units = sum(|h| h.units)?.unsigned_abs();
    sum(|h| h.worth)?;
    units.checked_sub(cut).ok_or(Unfit::TooMuch)
}

fn rooms(held: &[Held], cut: u64, rule: Rule) -> Result<(Vec<Room>, u64), Unfit> {
    let left = fit(held, cut)?;
    let Rule::Even(go) = rule else {
        let rooms = held.iter().map(|h| Room::new(h.worth, 0, h.units));
        return Ok((rooms.collect(), left));
    };
    go.fit()?;
    // As much as each can hold and still pay.
    let can = |h: &Held| {
        let can = u128::from(h.worth) * u128::from(go.parts) / u128::from(go.lost);
        u64::try_from(can).map_or(h.units, |can| can.min(h.units))
    };
    // If that is room for all that is left, nobody holds more. If not,
    // nobody holds less.
    let enough = held.iter().map(can).sum::<u64>() >= left;
    let room = |h: &Held| {
        let (least, most) = if enough {
            (0, can(h))
        } else {
            (can(h), h.units)
        };
        Room::new(h.units, least, most)
    };
    Ok((held.iter().map(room).collect(), left))
}
