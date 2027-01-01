//! Of all the clearings that cancel the most, the one that cancels the oldest
//! debts, each unit times the days it has been owed.
//!
//! The first proof ([`super::certificate`]) says what can be traded: in any
//! greatest clearing a debt that climbs more than one level is cancelled
//! whole and one that climbs less is untouched. Among debts that climb
//! exactly one the same question is asked again, with ages for lengths, and
//! its levels are the second half of the proof.

use super::certificate::{Clearing, Fault, Total, verify};
use super::flow::{Arc, Flow};
use super::{Debt, Unfit};

/// The most days a debt counts as old. One that has waited for longer has
/// waited for this long.
pub const OLDEST: u32 = 3_650;

/// Turns `clearing`, one of the most for `debts` and without cash, into the
/// one that cancels the oldest. `days` says how much older each debt is than
/// the newest. Returns the levels that prove it.
///
/// # Errors
///
/// The debts are none that can be cleared.
pub fn oldest_first(
    parties: u32,
    debts: &[Debt],
    days: &[u32],
    clearing: &mut Clearing,
) -> Result<Vec<i64>, Unfit> {
    super::fit(parties, debts, &[])?;
    let signed = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    let levels = &clearing.certificate.levels;
    let level = |party: u32| levels.get(party as usize).copied().unwrap_or(0);
    let mut over = vec![0i64; parties as usize];
    let (mut arcs, mut places) = (Vec::new(), Vec::new());
    let known = debts.iter().zip(days).zip(&clearing.cleared);
    for (at, ((debt, days), cleared)) in known.enumerate() {
        if level(debt.to) - level(debt.from) != 1 {
            continue;
        }
        let open = signed(debt.amount) - signed(*cleared);
        over[debt.from as usize] += open;
        over[debt.to as usize] -= open;
        places.push(at);
        arcs.push(Arc {
            from: debt.from,
            to: debt.to,
            length: i32::try_from((*days).min(OLDEST)).unwrap_or(0),
            amount: signed(debt.amount),
        });
    }
    // There is a way for everything: the one the clearing takes.
    let mut flow = Flow::new(&arcs, over);
    flow.settle();
    for (arc, at) in places.into_iter().enumerate() {
        let open = u64::try_from(flow.sent(arc)).unwrap_or(0);
        clearing.cleared[at] = debts[at].amount - open;
    }
    Ok((0..parties).map(|party| flow.level(party)).collect())
}

/// Whether `clearing` is fair, the most there is, and of all such the one
/// that cancels the oldest. Like [`verify`], this believes nobody.
///
/// # Errors
///
/// What is wrong with it.
pub fn verify_oldest(
    parties: u32,
    debts: &[Debt],
    days: &[u32],
    clearing: &Clearing,
    seconds: &[i64],
) -> Result<Total, Fault> {
    let total = verify(parties, debts, &[], clearing)?;
    if days.len() != debts.len() || seconds.len() != parties as usize {
        return Err(Fault::Shape);
    }
    let climb = |of: &[i64], debt: &Debt| {
        i128::from(of[debt.to as usize]) - i128::from(of[debt.from as usize])
    };
    let known = debts.iter().zip(days).zip(&clearing.cleared);
    for (at, ((debt, days), cleared)) in known.enumerate() {
        // The first proof has settled what becomes of the others.
        if climb(&clearing.certificate.levels, debt) != 1 {
            continue;
        }
        let days = i128::from((*days).min(OLDEST));
        let climb = climb(seconds, debt);
        let no_more = *cleared == debt.amount || climb >= days;
        let no_less = *cleared == 0 || climb <= days;
        if !(no_more && no_less) {
            return Err(Fault::DebtUnproven(at));
        }
    }
    Ok(total)
}
