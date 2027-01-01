//! Where a little cash from outside does the most.
//!
//! A cent that Anna pays Ben, who pays Clara with it, who pays Dan, is one cent
//! and cancels three. [`reach`] says for every party how many debts the first
//! unit of cash it brings goes through, once all there is on loops is
//! cancelled. A clearing's levels make that one walk over the debts, from
//! whoever could keep the cash back to everybody it could have come from.
//!
//! [`lend`] is for more than one unit: whom to give how much of a sum so that
//! no other way to give it out cancels more. It is a clearing itself, with the
//! lender as one more party, who owes everybody and has the sum in hand.

use std::collections::BinaryHeap;

use super::certificate::{Clearing, Fault, verify};
use super::{Debt, Purse, Unfit, clear};

/// By party: how much more is cancelled if it brings one unit of cash, on top
/// of `clearing`, which needs none. More than one unit may not go as far.
///
/// # Errors
///
/// `clearing` is not the most that can be cancelled without cash.
pub fn reach(parties: u32, debts: &[Debt], clearing: &Clearing) -> Result<Vec<u32>, Fault> {
    verify(parties, debts, &[], clearing)?;
    let levels = &clearing.certificate.levels;
    let level = |party: u32| levels[party as usize];
    // Where cash can have come from to be paid to a party, and how many
    // levels that is short of one for each debt. The levels are such that it
    // is never less than none.
    let mut comes: Vec<Vec<(u32, i64)>> = vec![Vec::new(); parties as usize];
    for (debt, cleared) in debts.iter().zip(&clearing.cleared) {
        let climb = level(debt.to) - level(debt.from);
        if *cleared < debt.amount {
            comes[debt.to as usize].push((debt.from, climb - 1));
        }
        // What was cancelled can be owed again, if that lets the cash go on.
        if *cleared > 0 {
            comes[debt.from as usize].push((debt.to, 1 - climb));
        }
    }
    // How high each party's cash gets, the highest first.
    let mut high = levels.clone();
    let mut open: BinaryHeap<(i64, u32)> = high.iter().copied().zip(0..parties).collect();
    while let Some((at, here)) = open.pop() {
        if at < high[here as usize] {
            continue;
        }
        for (from, short) in &comes[here as usize] {
            let known = &mut high[*from as usize];
            if at - short > *known {
                *known = at - short;
                open.push((*known, *from));
            }
        }
    }
    // A level for each debt it went through.
    let went = high.iter().zip(levels).map(|(high, level)| high - level);
    Ok(went.map(|n| u32::try_from(n).unwrap_or(u32::MAX)).collect())
}

/// By party: how much of `cash` to hand to whom, so that the most is
/// cancelled. Some may be left over, when more of it would cancel nothing.
///
/// # Errors
///
/// As for [`clear`], to which a sum of nought is no purse.
pub fn lend(parties: u32, debts: &[Debt], cash: u64) -> Result<Vec<u64>, Unfit> {
    if cash == 0 {
        return Err(Unfit::Purse(0));
    }
    let mut owing = vec![0_u64; parties as usize];
    let mut all = Vec::with_capacity(debts.len() + owing.len());
    for (at, debt) in debts.iter().enumerate() {
        let sum = owing.get_mut(debt.from as usize).ok_or(Unfit::Debt(at))?;
        *sum = sum.checked_add(debt.amount).ok_or(Unfit::TooMuch)?;
        all.push(*debt);
    }
    // Nobody has a use for more than they owe, nor all of them together.
    let owed = owing
        .iter()
        .fold(0_u64, |all, owed| all.saturating_add(*owed));
    let cash = cash.min(owed.max(1));
    let lender = parties;
    all.extend(
        (0..)
            .zip(&owing)
            .filter(|(_, owed)| **owed > 0)
            .map(|(to, owed)| Debt {
                from: lender,
                to,
                amount: cash.min(*owed),
            }),
    );
    let purse = [Purse {
        party: lender,
        cash,
    }];
    let some = parties.checked_add(1).ok_or(Unfit::TooMuch)?;
    let clearing = clear(some, &all, &purse)?;
    let mut hands = vec![0; parties as usize];
    for (debt, lent) in all.iter().zip(&clearing.cleared).skip(debts.len()) {
        hands[debt.to as usize] = *lent;
    }
    // The lender's own debts counted above. Asked again without them, whoever
    // would only keep a loan, or pass it on to no effect, is not given it.
    let given = (0..).zip(&hands).filter(|(_, hand)| **hand > 0);
    let purses: Vec<Purse> = given
        .map(|(party, cash)| Purse { party, cash: *cash })
        .collect();
    let clearing = clear(parties, debts, &purses)?;
    for (purse, paid) in purses.iter().zip(&clearing.paid) {
        hands[purse.party as usize] = *paid;
    }
    Ok(hands)
}
