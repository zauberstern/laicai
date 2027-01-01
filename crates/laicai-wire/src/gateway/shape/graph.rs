//! The payments of one part laid out as a graph, and what one more would complete.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::Ledger;
use laicai_core::{Currency, CustodianId, Money};
use laicai_lens::shapes::{Payment, Rules, Shape, Shapes};
use serde_json::{Value, json};

use super::who::End;

/// Payments on one day follow each other in the order they were booked. A
/// day has room for this many.
pub(super) const A_DAY: u64 = 1 << 20;

/// The most accounts a notice names that are looked at, of those the client
/// has had to do with.
const PAYEES: usize = 16;

/// What the window lets through is all in reach, so the search has no
/// window of its own.
pub(super) const RULES: Rules = Rules {
    within: u64::MAX,
    spread_within: u64::MAX,
    longest_loop: 6,
    steps: 20_000,
};

/// Transfers from here on were proposed and approved; those below are the
/// office file's.
pub(super) const PROPOSED: u128 = 1 << 80;

/// How many graphs are kept for the next proposal to ask of.
pub(super) const GRAPHS: usize = 16;

/// Which of the payments a graph has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Part {
    /// Those made on this day or later,
    pub(super) begin: u64,
    /// among the first so many that were booked, with so many lines known,
    pub(super) first: (usize, usize),
    /// and of those only the ones in this currency of so much or more,
    pub(super) least: Option<(Currency, i128)>,
    /// with the client one party whatever the bank, and what went between two
    /// of their banks left out. For a spread the banks are what it goes
    /// through.
    pub(super) as_one: bool,
}

/// A graph to ask of, and which payment each of its numbers is.
#[derive(Debug)]
pub(super) struct Graph {
    pub(super) shapes: Shapes,
    /// By number, with the time it is taken to have been made at.
    pub(super) payments: Vec<(u64, usize)>,
    pub(super) ends: BTreeMap<End, u32>,
    /// By number: the call that waits, if an end is only there because that
    /// call would pay it.
    pub(super) only: Vec<Option<u64>>,
    /// The time after the last of them.
    pub(super) now: u64,
    pub(super) whole: bool,
}

/// What the reviewers are shown beside a brief.
#[derive(Clone, Debug, Default)]
pub(in crate::gateway) struct Found {
    /// The shapes, what is booked already, and whether everything was read.
    /// Nothing if there is nothing to look at.
    pub(in crate::gateway) completes: Option<Value>,
    /// Why a loop or a spread could not be looked for.
    pub(in crate::gateway) unknown_payee: Option<&'static str>,
    /// How many payments of the window name nobody, and are in no shape.
    pub(in crate::gateway) unnamed: usize,
}

impl Found {
    /// Adds what was found to what a reviewer is shown, or to the record of
    /// what they were.
    pub(in crate::gateway) fn add_to(&self, shown: &mut Value) {
        if let Some(completes) = &self.completes {
            shown["completes"] = completes.clone();
        }
        if let Some(why) = self.unknown_payee {
            shown["loops_not_looked_for"] = json!(why);
        }
        if self.unnamed > 0 {
            shown["payments_that_name_nobody"] = json!(self.unnamed);
        }
    }
}

/// A round amount no more than a tenth of `money` and more than a
/// twenty-sixth, in its smallest unit: 1, 2 or 5 with noughts. Proposals of
/// about one size share it, and the graph it takes.
pub(super) fn size(money: Money) -> i128 {
    let tenth = money.minor() / 10;
    let mut round = 1;
    while round <= tenth / 10 {
        round *= 10;
    }
    let of = [5, 2, 1].map(|n| n * round);
    of.into_iter().find(|size| *size <= tenth).unwrap_or(1)
}

/// `end`, or the client where all of their banks are one party.
pub(super) fn party(end: &End, as_one: bool) -> End {
    match end {
        End::Client(_) if as_one => End::Client(CustodianId(0)),
        end => end.clone(),
    }
}

pub(super) fn payment(time: u64, from: u32, to: u32, money: Money) -> Payment {
    Payment {
        time,
        from,
        to,
        currency: Ledger::currency(money.currency()).0,
        amount: money.minor().unsigned_abs(),
    }
}

impl Graph {
    /// The number of `end`, met in a payment of the call `waits` or in one
    /// that is booked.
    pub(super) fn number(&mut self, end: &End, waits: Option<u64>) -> u32 {
        if let Some(number) = self.ends.get(end) {
            let only = &mut self.only[*number as usize];
            *only = only.filter(|call| Some(*call) == waits);
            return *number;
        }
        let new = self.unknown();
        self.ends.insert(end.clone(), new);
        self.only.push(waits);
        new
    }

    /// The number of an end there is no payment of.
    pub(super) fn unknown(&self) -> u32 {
        u32::try_from(self.ends.len()).unwrap_or(u32::MAX)
    }

    pub(super) fn ask<'a>(
        &mut self,
        id: u64,
        from: &End,
        payees: &'a BTreeSet<End>,
        money: Money,
    ) -> (Vec<(&'a End, Shape, u64)>, bool) {
        let from = self.number(from, None);
        // Of those the client never had to do with one stands for all: no
        // loop and no spread goes through them, and what is gathered is the
        // same.
        let (mut old, new): (Vec<&End>, Vec<&End>) = payees.iter().partition(|end| {
            let number = self.ends.get(end).map(|n| self.only[*n as usize]);
            number.is_some_and(|only| only != Some(id))
        });
        let mut whole = self.whole && old.len() <= PAYEES;
        old.truncate(PAYEES);
        old.extend(new.first());
        let mut found = Vec::new();
        for payee in old {
            let to = self.ends.get(payee).copied().unwrap_or(self.unknown());
            let Ok(seen) = self.shapes.look(payment(self.now, from, to, money)) else {
                return (found, false);
            };
            whole &= seen.loops_to == RULES.longest_loop && seen.spreads_whole;
            for shape in seen.shapes {
                let like_it = match &shape {
                    Shape::Loop(_) => seen.loops.iter().sum::<u64>(),
                    Shape::Spread { .. } => seen.spreads.len() as u64,
                    // [`Past::gathering`] looks for these.
                    Shape::Gathering(_) => continue,
                };
                found.push((payee, self.renumbered(shape), like_it.saturating_sub(1)));
            }
        }
        (found, whole)
    }

    /// `shape` with the payments numbered as they are in [`Past`].
    pub(super) fn renumbered(&self, shape: Shape) -> Shape {
        let of = |n: u64| {
            let at = usize::try_from(n).ok().and_then(|n| self.payments.get(n));
            at.map_or(u64::MAX, |(_, at)| *at as u64)
        };
        match shape {
            Shape::Loop(numbers) => Shape::Loop(numbers.into_iter().map(of).collect()),
            Shape::Gathering(numbers) => Shape::Gathering(numbers.into_iter().map(of).collect()),
            Shape::Spread { source, legs } => Shape::Spread {
                source,
                legs: legs.into_iter().map(|(a, b)| (of(a), b.map(of))).collect(),
            },
        }
    }
}

/// Days since the first of March of the year 0, for a day as `yyyymmdd`.
pub(super) fn days(yyyymmdd: u32) -> u64 {
    let (year, month, day) = (
        u64::from(yyyymmdd / 10_000),
        u64::from(yyyymmdd / 100 % 100),
        u64::from(yyyymmdd % 100),
    );
    // Years begin in March, so that a leap day is a year's last.
    let year = if month > 2 {
        year
    } else {
        year.saturating_sub(1)
    };
    let month = if month > 2 { month - 3 } else { month + 9 };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day.max(1) - 1
}
