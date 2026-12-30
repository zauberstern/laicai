//! Of all the clearings that cancel the most, the one that cancels the
//! oldest debts.
//!
//! The most that can be cancelled is one number, and there are usually many
//! ways to come to it. Which debts are gone is not all the same to those
//! who owe them: the one that has waited for a year is the one that is in
//! dispute, or bears interest, or is about to lapse. [`oldest_first`] takes
//! a greatest clearing and trades what it cancels until what is cancelled,
//! each unit times the days it has been owed, comes to the most. It cancels
//! no less in all, and [`verify_oldest`] proves both.
//!
//! Which trades there are, the first proof says. In any other greatest
//! clearing a debt that climbs more than one level is cancelled whole and
//! one that climbs less is not touched ([`super::certificate`]). What is
//! left to decide is about the debts that climb exactly one, and among
//! those every fair change is as good for the sum. So the same question is
//! asked again of them alone: which flow of debts that stay open has the
//! least age. Its levels are the second half of the proof, and read like
//! the first: a debt that is partly open climbs at least its age in them,
//! one that is partly cancelled at most.

use super::certificate::{Clearing, Fault, Total, verify};
use super::flow::{Arc, Flow};
use super::{Debt, Unfit};

/// The most days a debt counts as old. One that has waited for longer has
/// waited for this long.
pub const OLDEST: u32 = 3_650;

/// Turns `clearing`, which is one of the most for `debts` and brings no
/// cash, into the one of them that cancels the oldest. `days` says how much
/// older each debt is than the newest. Returns the levels that prove it,
/// by party.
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
/// that cancels the oldest; see [`verify`] for the first two. Like it, this
/// believes nobody.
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
