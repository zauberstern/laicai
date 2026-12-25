//! Checks a clearing without trusting whoever worked it out.
//!
//! Two questions are asked of it. Is it *fair*: does everybody's net
//! position stay where it was, with no debt cancelled beyond its amount and
//! no cash asked for beyond what was offered? And is it *the most*: could
//! anybody have cancelled more? The first is a sum per party. The second
//! would mean searching again, but for the [`Certificate`].
//!
//! The certificate puts every party on a level such that
//!
//! * a debt with something still open climbs at least one level, from the
//!   one who owes to the one who is owed, and
//! * a debt with something cancelled climbs at most one.
//!
//! Now take any other fair clearing. What it cancels beyond this one, less
//! what this one cancels beyond it, runs in loops. Going once round a loop
//! climbs as far as it falls. Every debt it cancels more of climbs one or
//! more, and every debt it cancels less of, walked backwards, falls one or
//! less. So a loop can cancel no more units of debt than it gives back, and
//! no clearing cancels more than this one. This is the duality of linear
//! programming, with the levels as prices.
//!
//! Cash is one more party, the world outside, reached without climbing.
//! Between clearings that cancel the same, `raised` proves in the same way
//! that none needs less cash.

use super::{Debt, Purse, Unfit};

/// What a clearing does, and why it cannot be bettered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clearing {
    /// How much of each debt is cancelled, in the order they were given.
    pub cleared: Vec<u64>,
    /// How much of each purse is paid in.
    pub paid: Vec<u64>,
    /// How much cash each party is paid out; empty if nobody brings any.
    pub received: Vec<u64>,
    /// The proof that this is the most.
    pub certificate: Certificate,
}

/// A level for every party, which is a proof that no more can be cancelled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Certificate {
    /// By party.
    pub levels: Vec<i64>,
    /// By party: whether one more unit of cash asked of it would have to
    /// be brought from outside. It decides between equal levels.
    pub raised: Vec<bool>,
    /// The level of the world outside. Read only if somebody brings cash.
    pub outside: i64,
}

/// What a clearing comes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// Debt cancelled.
    pub cleared: u64,
    /// Cash paid in, all of which is paid out again.
    pub cash: u64,
}

/// What is wrong with a clearing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The question itself was not one that can be cleared.
    Unfit(Unfit),
    /// It does not speak of the same debts, purses or parties.
    Shape,
    /// More is cancelled of the debt at this place than is owed.
    MoreThanOwed(usize),
    /// More is asked of the purse at this place than is in it.
    MoreThanOffered(usize),
    /// This party's net position would move.
    Moved(u32),
    /// More of the debt at this place could be cancelled, or less of it to
    /// better effect, as far as the certificate shows.
    DebtUnproven(usize),
    /// The same for the cash of this party.
    CashUnproven(u32),
}

/// Whether `clearing` is fair and the most there is, in one pass over the
/// debts. Whatever this lets through is so, wherever it came from.
pub fn verify(
    parties: u32,
    debts: &[Debt],
    purses: &[Purse],
    clearing: &Clearing,
) -> Result<Total, Fault> {
    super::fit(parties, debts, purses).map_err(Fault::Unfit)?;
    let Clearing {
        cleared,
        paid,
        received,
        certificate,
    } = clearing;
    let n = parties as usize;
    let cash = !purses.is_empty();
    if cleared.len() != debts.len()
        || paid.len() != purses.len()
        || received.len() != if cash { n } else { 0 }
        || certificate.levels.len() != n
        || certificate.raised.len() != n
    {
        return Err(Fault::Shape);
    }
    let level = |party: u32| i128::from(certificate.levels[party as usize]);
    let raised = |party: u32| certificate.raised[party as usize];

    // What each party is let off, less what it lets others off and pays.
    let mut moved = vec![0i128; n];
    let mut total = 0u128;
    for (at, (debt, cleared)) in debts.iter().zip(cleared).enumerate() {
        if *cleared > debt.amount {
            return Err(Fault::MoreThanOwed(at));
        }
        moved[debt.from as usize] += i128::from(*cleared);
        moved[debt.to as usize] -= i128::from(*cleared);
        total += u128::from(*cleared);
        // Loops go through debts this far, and the cash decides between
        // the ones that climb exactly one.
        let climb = level(debt.to) - level(debt.from);
        let (from, to) = (raised(debt.from), raised(debt.to));
        let no_more = *cleared == debt.amount || climb > 1 || climb == 1 && from >= to;
        let no_less = *cleared == 0 || climb < 1 || climb == 1 && from <= to;
        if !(no_more && no_less) {
            return Err(Fault::DebtUnproven(at));
        }
    }

    let outside = i128::from(certificate.outside);
    let mut brought = 0u128;
    for (at, (purse, paid)) in purses.iter().zip(paid).enumerate() {
        if *paid > purse.cash {
            return Err(Fault::MoreThanOffered(at));
        }
        moved[purse.party as usize] -= i128::from(*paid);
        brought += u128::from(*paid);
        let climb = level(purse.party) - outside;
        let no_more = *paid == purse.cash || climb >= 0;
        let no_less = *paid == 0 || climb < 0 || climb == 0 && raised(purse.party);
        if !(no_more && no_less) {
            return Err(Fault::CashUnproven(purse.party));
        }
    }
    for (party, received) in (0u32..).zip(received) {
        moved[party as usize] += i128::from(*received);
        let climb = outside - level(party);
        let no_less = *received == 0 || climb < 0 || climb == 0 && !raised(party);
        if climb < 0 || !no_less {
            return Err(Fault::CashUnproven(party));
        }
    }
    if let Some(party) = (0u32..).zip(&moved).find(|(_, m)| **m != 0) {
        return Err(Fault::Moved(party.0));
    }
    // Both fit: neither is more than the debts and the purses add up to.
    let small = |sum| u64::try_from(sum).unwrap_or(u64::MAX);
    Ok(Total {
        cleared: small(total),
        cash: small(brought),
    })
}
