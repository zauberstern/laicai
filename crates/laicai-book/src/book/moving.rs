//! What a transfer does to two accounts. Proved in `proofs.rs`.

use crate::model::{Account, TransferError};

/// A total over many accounts. One account's total fits in a `u128`; a
/// ledger's need not, and the audit must not trip over its own addition.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Sum {
    pub(super) low: u128,
    pub(super) carries: u64,
}

impl Sum {
    pub(super) fn add(&mut self, amount: u128) {
        let (low, carried) = self.low.overflowing_add(amount);
        self.low = low;
        self.carries += u64::from(carried);
    }
}

/// `total + by`, refused once it would pass `i128::MAX`. Running totals
/// are unsigned, balances are signed differences of them; keeping every
/// total within the signed range is what lets a balance always be exact.
fn grow(total: u128, by: u128) -> Result<u128, TransferError> {
    total
        .checked_add(by)
        .filter(|sum| *sum <= i128::MAX.unsigned_abs())
        .ok_or(TransferError::Overflow)
}

/// Debits `dr` and credits `cr` by `amount`, as a reservation or for good.
/// On an error the two are not to be used: the caller works on copies.
pub(super) fn move_value(
    dr: &mut Account,
    cr: &mut Account,
    amount: u128,
    pending: bool,
) -> Result<(), TransferError> {
    if pending {
        dr.debits_pending = grow(dr.debits_pending, amount)?;
        cr.credits_pending = grow(cr.credits_pending, amount)?;
    } else {
        dr.debits_posted = grow(dr.debits_posted, amount)?;
        cr.credits_posted = grow(cr.credits_posted, amount)?;
    }
    check_constraints(dr)?;
    check_constraints(cr)
}

/// Frees a reservation of `held` between `dr` and `cr`.
pub(super) fn release(dr: &mut Account, cr: &mut Account, held: u128) {
    dr.debits_pending -= held;
    cr.credits_pending -= held;
}

/// Ends a reservation of `held` between `dr` and `cr`, moving `settled`
/// of it for good and freeing the rest. Works on copies, like
/// [`move_value`].
pub(super) fn settle(
    dr: &mut Account,
    cr: &mut Account,
    held: u128,
    settled: u128,
) -> Result<(), TransferError> {
    release(dr, cr, held);
    dr.debits_posted = grow(dr.debits_posted, settled)?;
    cr.credits_posted = grow(cr.credits_posted, settled)?;
    check_constraints(dr)?;
    check_constraints(cr)
}

pub(super) fn check_constraints(a: &Account) -> Result<(), TransferError> {
    if a.flags.debits_must_not_exceed_credits
        && a.debits_pending.saturating_add(a.debits_posted) > a.credits_posted
    {
        return Err(TransferError::ExceedsCredits);
    }
    if a.flags.credits_must_not_exceed_debits
        && a.credits_pending.saturating_add(a.credits_posted) > a.debits_posted
    {
        return Err(TransferError::ExceedsDebits);
    }
    Ok(())
}
