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
//! does. What is paid out that way beyond what there was is
//! [`Failed::rounded`], less than a unit for every debt of whoever fails.
//! The losses are too small by that, and if it is money that somebody needs
//! to the last cent, somebody more may fail.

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
    /// How much more is counted as paid than whoever fails has, by rounding
    /// each payment up.
    pub rounded: u64,
    /// Whether it came to rest. If not, more may fail than are named.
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
    // What a debtor who pays so much in all pays on one debt.
    let part = |debt: &Debt, pays: &[u64]| {
        let (all, pays) = (owes[debt.from as usize], pays[debt.from as usize]);
        if pays == all {
            return debt.amount;
        }
        let part = u128::from(debt.amount) * u128::from(pays);
        u64::try_from(part.div_ceil(u128::from(all))).unwrap_or(debt.amount)
    };
    // Somebody may be unable to pay whoever fails, so everybody is asked.
    let mut open: VecDeque<u32> = (0..parties).collect();
    let mut waits = vec![true; n];
    let mut left = ROUNDS.saturating_mul(n.max(1));
    let mut whole = true;
    while let Some(party) = open.pop_front() {
        let here = party as usize;
        waits[here] = false;
        if asked[here] {
            continue;
        }
        if left == 0 {
            whole = false;
            break;
        }
        left -= 1;
        let gets = claims_of[here].iter().map(|at| part(&debts[*at], &pays));
        let has = gets.sum::<u64>().saturating_add(own[here]);
        if has >= pays[here] {
            continue;
        }
        pays[here] = has;
        for at in &debts_of[here] {
            let to = debts[*at].to;
            if !std::mem::replace(&mut waits[to as usize], true) {
                open.push_back(to);
            }
        }
    }
    let mut failed = Failed {
        whole,
        ..Failed::default()
    };
    for party in 0..parties {
        let here = party as usize;
        if pays[here] < owes[here] && !asked[here] {
            failed.cannot_pay.insert(party, pays[here]);
        }
    }
    for party in 0..n {
        let paid = debts_of[party].iter();
        let paid = paid.map(|at| part(&debts[*at], &pays)).sum::<u64>();
        failed.rounded += paid.saturating_sub(pays[party]);
    }
    for debt in debts {
        let missing = debt.amount - part(debt, &pays);
        if missing > 0 {
            *failed.lost.entry(debt.to).or_default() += missing;
        }
    }
    Ok(failed)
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
