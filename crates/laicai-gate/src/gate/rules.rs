//! The arithmetic of the gate's rules: what each event moves, once the book
//! and the reference data have been asked. Proved in `proofs.rs`.
//!
//! All amounts are in minor units, and all of them signed: an agent can write
//! a minus sign.

use laicai_book::Account;
use laicai_core::money::div_round;
use laicai_core::{Rounding, Units};

/// Why an amount cannot be booked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Not {
    /// Nothing, or less.
    Positive,
    /// More than there is.
    Covered,
}

/// What of an account's credit balance open reservations leave free.
pub(super) fn free(account: &Account) -> i128 {
    let credits = i128::try_from(account.credits_posted).unwrap_or(i128::MAX);
    let spent = account.debits_posted.saturating_add(account.debits_pending);
    credits - i128::try_from(spent).unwrap_or(i128::MAX)
}

/// An amount taken from `there`, all of it at most: a call from a promise, a
/// return of capital from a cost, units from a holding.
pub(super) fn taken(amount: i128, there: i128) -> Result<i128, Not> {
    if amount <= 0 {
        Err(Not::Positive)
    } else if amount > there {
        Err(Not::Covered)
    } else {
        Ok(amount)
    }
}

/// A dividend's two legs: what reaches the client, and the tax.
pub(super) fn dividend(gross: i128, withheld: i128) -> Result<(i128, i128), Not> {
    if gross <= 0 || withheld < 0 {
        Err(Not::Positive)
    } else if withheld > gross {
        Err(Not::Covered)
    } else {
        Ok((gross - withheld, withheld))
    }
}

/// What a sale moves. Each is nothing or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sale {
    /// From the cost of the holding to cash.
    pub(super) cost_back: i128,
    /// From gains to cash.
    pub(super) gain: i128,
    /// From the cost of the holding to gains.
    pub(super) loss: i128,
}

/// A sale that fetched `net` for units that had cost `released`. A gain comes
/// in beside the cost; a loss is cost that came back as nothing.
pub(super) fn sale(released: i128, net: i128) -> Sale {
    Sale {
        cost_back: released.min(net),
        gain: (net - released).max(0),
        loss: (released - net).max(0),
    }
}

/// The part of `cost` that leaves with `sold` units of the `held` ones: its
/// share, rounded half-even. The last unit takes the last cent. `None` if the
/// numbers are too large to work out.
pub(super) fn released(cost: i128, sold: i128, held: i128) -> Option<i128> {
    if sold >= held {
        return Some(cost);
    }
    Some(div_round(cost.checked_mul(sold)?, held, Rounding::HalfEven))
}

/// Splits micro-units into whole units and the fraction left over.
pub(super) fn whole(units: i128) -> (i128, i128) {
    let fraction = units % Units::ONE.0;
    (units - fraction, fraction)
}

#[cfg(kani)]
#[path = "proofs.rs"]
mod proofs;
