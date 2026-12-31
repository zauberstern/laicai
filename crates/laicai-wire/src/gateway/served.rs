//! The figures a session was served, and which day each was served for.
//!
//! The value of a portfolio at the end of June is a true figure and a wrong
//! one for the end of May. A draft that quotes a figure in the same sentence as
//! a date is held to what the figure was served for ([`Served::fits`]). Many
//! figures belong to no day, such as a limit or a count, and nothing is said
//! of those.

use std::collections::{BTreeMap, BTreeSet};

use laicai_seal::claims::{Days, Fact};

use super::say::date;

/// What time a figure was served for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum When {
    /// The moment it was asked for.
    Now,
    /// The close of a day.
    Day(u32),
    /// Some time on a day, when money or units moved.
    Moved(u32),
    /// A period between two days.
    Between(u32, u32),
}

impl std::fmt::Display for When {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            When::Now => f.write_str("now"),
            When::Day(day) | When::Moved(day) => f.write_str(&date(*day)),
            When::Between(from, to) => write!(f, "{} to {}", date(*from), date(*to)),
        }
    }
}

/// Every figure served in a session. One that was ever served for no day in
/// particular has no days here, and fits any.
#[derive(Debug, Default)]
pub(super) struct Served {
    facts: BTreeMap<Fact, BTreeSet<When>>,
    /// The days the whole was valued for on request.
    valued: BTreeSet<u32>,
}

impl Served {
    /// A figure that belongs to no day.
    pub(super) fn insert(&mut self, fact: Fact) {
        self.facts.insert(fact, BTreeSet::new());
    }

    /// Figures that belong to no day.
    pub(super) fn extend(&mut self, facts: impl IntoIterator<Item = Fact>) {
        for fact in facts {
            self.insert(fact);
        }
    }

    /// Figures and what time they are for.
    pub(super) fn dated(&mut self, when: When, facts: impl IntoIterator<Item = Fact>) {
        for fact in facts {
            self.facts
                .entry(fact)
                .and_modify(|whens| {
                    if !whens.is_empty() {
                        whens.insert(when);
                    }
                })
                .or_insert_with(|| BTreeSet::from([when]));
        }
    }

    /// A figure for a period as it was measured and as it was asked for,
    /// which may have been from nought or to the end of time.
    pub(super) fn over(&mut self, [measured, asked]: [(u32, u32); 2], fact: Fact) {
        let from = if asked.0 == 0 { measured.0 } else { asked.0 };
        let to = if asked.1 == u32::MAX {
            measured.1
        } else {
            asked.1
        };
        for start in [measured.0, from] {
            for end in [measured.1, to] {
                self.dated(When::Between(start, end), [fact]);
            }
        }
    }

    /// A figure worked out from others: for the time they all are for, for
    /// the period between if they are two of a day each, or else for none.
    pub(super) fn derived(&mut self, fact: Fact, from: &[Fact]) {
        let whens: Vec<BTreeSet<When>> = from.iter().map(|f| self.whens(*f).collect()).collect();
        let shared = whens.iter().cloned().reduce(|a, b| &a & &b);
        let shared = shared.unwrap_or_default();
        let days: Vec<Option<When>> = whens.iter().map(|w| w.first().copied()).collect();
        let alone = whens.iter().all(|w| w.len() == 1);
        match days.as_slice() {
            _ if !shared.is_empty() => {
                for when in shared {
                    self.dated(when, [fact]);
                }
            }
            [
                Some(When::Day(a) | When::Moved(a)),
                Some(When::Day(b) | When::Moved(b)),
            ] if alone => {
                self.dated(When::Between(*a.min(b), *a.max(b)), [fact]);
            }
            _ => self.insert(fact),
        }
    }

    /// Says that the whole was valued for this day, so that whoever writes
    /// of the day has its figures.
    pub(super) fn valued(&mut self, day: u32) {
        self.valued.insert(day);
    }

    pub(super) fn all(&self) -> Vec<Fact> {
        self.facts.keys().copied().collect()
    }

    /// What times `fact` was served for, if it was only ever served for some.
    pub(super) fn whens(&self, fact: Fact) -> impl Iterator<Item = When> + '_ {
        self.facts.get(&fact).into_iter().flatten().copied()
    }

    /// Whether `fact` may stand in a sentence that says this of time.
    pub(super) fn fits(&self, fact: Fact, said: &Days) -> bool {
        let has = |day: &u32| said.days.contains(day);
        let ends = |day: &u32| {
            said.periods
                .iter()
                .any(|(from, to)| day == from || day == to)
        };
        let mut periods = said.periods.iter();
        let mut whens = self.whens(fact).peekable();
        whens.peek().is_none()
            || whens.any(|when| match when {
                // Whoever never asked for the day may mean today by it.
                When::Now => said.now || !said.days.iter().any(|day| self.valued.contains(day)),
                When::Day(day) => has(&day),
                // A payment may be named with the period it fell in.
                When::Moved(day) => {
                    has(&day) || periods.any(|(from, to)| (from..=to).contains(&&day))
                }
                // `By the twentieth it had returned 4 %` leaves out the start.
                // With other dates about, no start is left to be the end.
                When::Between(from, to) => {
                    has(&from) && has(&to) || has(&to) && !ends(&to) || said.days == [from]
                }
            })
    }
}
