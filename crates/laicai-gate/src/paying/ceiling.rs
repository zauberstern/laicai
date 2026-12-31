//! How much of a day could have settled by each hour. A house settles
//! payments whole and in their sequence, and nobody who waits for it to do
//! better can know whether anybody could. If payments could be split, went
//! in any sequence and had no limits, the most that can settle is a question
//! with an answer: payments are debts, balances are purses, and the most that
//! can be cancelled is what [`clear`] finds and [`verify`] proves. No house
//! can settle more.
//!
//! The question is that of Duffie, Singh and Wang, *An Efficient Liquidity
//! Savings Mechanism* (2026).

use std::collections::{BTreeMap, BTreeSet};

use crate::netting::{Debt, Purse, clear, verify};

/// What was given and brought in one asset, by the hour.
#[derive(Default)]
pub(super) struct Ceiling {
    /// By hour and by who pays whom.
    given: BTreeMap<u32, BTreeMap<(u32, u32), u128>>,
    /// What each had when the day began.
    had: BTreeMap<u32, i128>,
    /// What each has brought since, less what they took.
    since: BTreeMap<u32, i128>,
    /// By hour and by whose it is: the most that ever was. What was taken
    /// out later could have paid something before.
    most: BTreeMap<u32, BTreeMap<u32, i128>>,
}

impl Ceiling {
    pub(super) fn give(&mut self, hour: u32, from: u32, to: u32, amount: u128) {
        let these = self.given.entry(hour).or_default();
        *these.entry((from, to)).or_default() += amount;
    }

    /// Whether anything was to be paid.
    pub(super) fn asks(&self) -> bool {
        !self.given.is_empty()
    }

    /// Money that came, or went if it is less than none, in this hour or
    /// before the day.
    pub(super) fn bring(&mut self, hour: Option<u32>, party: u32, amount: i128) {
        let Some(hour) = hour else {
            *self.had.entry(party).or_default() += amount;
            return;
        };
        let since = self.since.entry(party).or_default();
        *since += amount;
        let most = self.most.entry(hour).or_default().entry(party).or_default();
        *most = (*most).max(*since);
    }

    /// The most that can have settled by the end of each hour in which
    /// something was given or brought. Empty where the sums are more than a
    /// clearing can count.
    pub(super) fn by_hour(&self) -> Vec<(u32, u128)> {
        let hours: BTreeSet<u32> = self.given.keys().chain(self.most.keys()).copied().collect();
        let mut debts: BTreeMap<(u32, u32), u128> = BTreeMap::new();
        let mut brought: BTreeMap<u32, i128> = BTreeMap::new();
        let mut most = Vec::new();
        for hour in hours {
            for (pair, amount) in self.given.get(&hour).into_iter().flatten() {
                *debts.entry(*pair).or_default() += amount;
            }
            for (party, amount) in self.most.get(&hour).into_iter().flatten() {
                let most = brought.entry(*party).or_default();
                *most = (*most).max(*amount);
            }
            let mut purses = self.had.clone();
            for (party, amount) in &brought {
                *purses.entry(*party).or_default() += amount;
            }
            let Some(sum) = at_most(&debts, &purses) else {
                return Vec::new();
            };
            most.push((hour, sum));
        }
        most
    }
}

/// The most of `debts` that `purses` can pay, proved. Who has taken out more
/// than was brought had it from others, and counts as having nothing.
fn at_most(debts: &BTreeMap<(u32, u32), u128>, purses: &BTreeMap<u32, i128>) -> Option<u128> {
    let ends = debts.keys().flat_map(|(from, to)| [*from, *to]);
    let parties: BTreeSet<u32> = ends.collect();
    let numbers: BTreeMap<u32, u32> = parties.into_iter().zip(0..).collect();
    let debts: Option<Vec<Debt>> = debts
        .iter()
        .map(|((from, to), amount)| {
            Some(Debt {
                from: *numbers.get(from)?,
                to: *numbers.get(to)?,
                amount: u64::try_from(*amount).ok()?,
            })
        })
        .collect();
    let debts = debts?;
    // Nobody can use more than all payments together, whatever was brought.
    let all = debts
        .iter()
        .try_fold(0_u64, |sum, d| sum.checked_add(d.amount))?;
    let purses = purses.iter().filter(|(_, cash)| **cash > 0);
    let purses: Vec<Purse> = purses
        .filter_map(|(party, cash)| {
            Some(Purse {
                party: *numbers.get(party)?,
                cash: u64::try_from(*cash).unwrap_or(u64::MAX).min(all),
            })
        })
        .filter(|purse| purse.cash > 0)
        .collect();
    let parties = u32::try_from(numbers.len()).ok()?;
    let clearing = clear(parties, &debts, &purses).ok()?;
    let total = verify(parties, &debts, &purses, &clearing).ok()?;
    Some(total.cleared.into())
}
