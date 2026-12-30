//! Who can no longer pay when somebody does not.
//!
//! A party that is not paid may not be able to pay either, and what it does
//! not pay is missing somewhere else. Eisenberg and Noe (2001) showed that
//! this comes to rest at one greatest set of payments: everybody pays in
//! full or pays all they have, their creditors in proportion. [`fails`]
//! finds it from above. It lets everybody pay in full, sees who cannot,
//! lowers what those pay, and looks again.
//!
//! What a creditor gets is rounded up to a whole unit, as if whoever fails
//! rounded in their favour. That keeps everything in whole numbers, so the
//! end is reached exactly, and it errs on one side: whoever is said to fail
//! does. The cents that nobody had can keep a whole loop of debtors going,
//! though, each paying the next with what was rounded. So from there on it
//! is done again rounding down, which errs on the other side. What is really
//! lost lies between the two, and if they do not both come to rest it is
//! said that more may fail.

use std::collections::{BTreeMap, VecDeque};

use super::{Debt, Unfit};

/// The most times somebody's payments are worked out again, for each party
/// there is.
const ROUNDS: usize = 1_000;

/// What comes of a failure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    /// Whoever cannot pay all they owe, and what they can pay. Those that
    /// were asked about pay nothing and are not among them.
    pub cannot_pay: BTreeMap<u32, u64>,
    /// What every creditor does not get of what it is owed.
    pub lost: BTreeMap<u32, u64>,
    /// What all creditors together lose, no less than the sum of `lost` and
    /// no more than this. The two differ by what rounding does.
    pub at_most: u128,
    /// Whether it came to rest. If not, more may fail than are named, and
    /// more may be lost than [`Failed::at_most`].
    pub whole: bool,
}

/// What happens if `first` pay nothing. `own` is the money each party has
/// besides what it is owed.
///
/// # Errors
///
/// The debts are none that can be counted, or `own` has not one amount for
/// each party.
pub fn fails(parties: u32, debts: &[Debt], own: &[u64], first: &[u32]) -> Result<Failed, Unfit> {
    super::fit(parties, debts, &[])?;
    let n = parties as usize;
    if own.len() != n {
        return Err(Unfit::TooMuch);
    }
    let mut owes = vec![0u64; n];
    let (mut debts_of, mut claims_of) = (vec![Vec::new(); n], vec![Vec::new(); n]);
    for (at, debt) in debts.iter().enumerate() {
        owes[debt.from as usize] += debt.amount;
        debts_of[debt.from as usize].push(at);
        claims_of[debt.to as usize].push(at);
    }
    let mut pays = owes.clone();
    let mut asked = vec![false; n];
    for party in first.iter().filter(|p| **p < parties) {
        asked[*party as usize] = true;
        pays[*party as usize] = 0;
    }
    let books = Books {
        debts,
        owes: &owes,
        debts_of: &debts_of,
        claims_of: &claims_of,
        own,
        asked: &asked,
    };
    let mut whole = books.come_to_rest(&mut pays, true);
    let mut failed = Failed::default();
    for party in 0..parties {
        let here = party as usize;
        if pays[here] < owes[here] && !asked[here] {
            failed.cannot_pay.insert(party, pays[here]);
        }
    }
    for debt in debts {
        let missing = debt.amount - books.part(debt, &pays, true);
        if missing > 0 {
            *failed.lost.entry(debt.to).or_default() += missing;
        }
    }
    whole &= books.come_to_rest(&mut pays, false);
    let missing = debts
        .iter()
        .map(|debt| debt.amount - books.part(debt, &pays, false));
    failed.at_most = missing.map(u128::from).sum();
    failed.whole = whole;
    Ok(failed)
}

/// Who owes whom, and what everybody has.
struct Books<'a> {
    debts: &'a [Debt],
    /// By party: all it owes, its debts and its claims.
    owes: &'a [u64],
    debts_of: &'a [Vec<usize>],
    claims_of: &'a [Vec<usize>],
    own: &'a [u64],
    /// Those that pay nothing whatever they have.
    asked: &'a [bool],
}

impl Books<'_> {
    /// What a debtor who pays so much in all pays on one debt.
    fn part(&self, debt: &Debt, pays: &[u64], up: bool) -> u64 {
        let from = debt.from as usize;
        let (all, pays) = (self.owes[from], pays[from]);
        if pays == all {
            return debt.amount;
        }
        let part = u128::from(debt.amount) * u128::from(pays);
        let all = u128::from(all);
        let part = if up { part.div_ceil(all) } else { part / all };
        u64::try_from(part).unwrap_or(debt.amount)
    }

    /// Lowers what everybody pays to what they have, until all can, and
    /// says whether that was reached.
    fn come_to_rest(&self, pays: &mut [u64], up: bool) -> bool {
        // Somebody may be unable to pay whoever fails, so everybody is asked.
        let mut open: VecDeque<usize> = (0..pays.len()).collect();
        let mut waits = vec![true; pays.len()];
        let mut left = ROUNDS.saturating_mul(pays.len().max(1));
        while let Some(here) = open.pop_front() {
            waits[here] = false;
            if self.asked[here] {
                continue;
            }
            if left == 0 {
                return false;
            }
            left -= 1;
            let gets = self.claims_of[here].iter();
            let gets = gets.map(|at| self.part(&self.debts[*at], pays, up));
            let has = gets.sum::<u64>().saturating_add(self.own[here]);
            if has >= pays[here] {
                continue;
            }
            pays[here] = has;
            for at in &self.debts_of[here] {
                let to = self.debts[*at].to as usize;
                if !std::mem::replace(&mut waits[to], true) {
                    open.push_back(to);
                }
            }
        }
        true
    }
}

/// The least money of its own each party has to have if everybody can pay
/// as long as everybody does.
#[must_use]
pub fn just_enough(parties: u32, debts: &[Debt]) -> Vec<u64> {
    let mut net = vec![0i128; parties as usize];
    for debt in debts {
        net[debt.from as usize] += i128::from(debt.amount);
        net[debt.to as usize] -= i128::from(debt.amount);
    }
    let own = net.into_iter().map(|n| u64::try_from(n).unwrap_or(0));
    own.collect()
}
