//! Netting debts around loops.
//!
//! Anna owes Ben, Ben owes Clara and Clara owes Anna. If each owes ten,
//! nobody needs ten to be rid of all three debts. In a larger circle nobody
//! can see the loops, but there is a most that can be cancelled this way,
//! and [`clear`] finds it. [`verify`] checks an answer without trusting
//! whoever found it. [`split`] makes several small clearings of a large
//! one. [`oldest_first`] chooses among clearings that cancel as much,
//! [`settle`] pays what is left with the fewest payments, and [`fails`]
//! says who can no longer pay when somebody does not. [`circle`]
//! keeps the debts in a book and books a clearing there once a person has
//! approved it.

mod certificate;
pub mod circle;
mod fails;
mod flow;
mod loops;
mod oldest;
mod parts;
mod settle;

pub use certificate::{Certificate, Clearing, Fault, Total, verify};
pub use fails::{Failed, fails, just_enough};
pub use loops::clear;
pub use oldest::{OLDEST, oldest_first, verify_oldest};
pub use parts::{Part, Unsplit, split};
pub use settle::{EXACT, Payment, Settled, settle};

/// What one party owes another. Parties are numbered from nought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Debt {
    /// Who owes.
    pub from: u32,
    /// Who is owed.
    pub to: u32,
    /// How much, in minor units.
    pub amount: u64,
}

/// Cash a party is ready to bring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Purse {
    /// Who brings it.
    pub party: u32,
    /// The most it will bring, in minor units.
    pub cash: u64,
}

/// Why a set of debts cannot be cleared at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// The debt at this place names a party there is not, is owed to the
    /// one who owes it, or is of nothing.
    Debt(usize),
    /// The purse at this place names a party there is not or one that has
    /// another purse, or is empty.
    Purse(usize),
    /// Everything together is as much as a signed 64-bit number counts, or
    /// there are more debts or parties than a 32-bit one has room for.
    TooMuch,
}

fn fit(parties: u32, debts: &[Debt], purses: &[Purse]) -> Result<(), Unfit> {
    let bad = |d: &Debt| d.from >= parties || d.to >= parties || d.from == d.to || d.amount == 0;
    if let Some(at) = debts.iter().position(bad) {
        return Err(Unfit::Debt(at));
    }
    let mut seen = std::collections::BTreeSet::new();
    let bad = |p: &Purse| p.party >= parties || p.cash == 0 || !seen.insert(p.party);
    if let Some(at) = purses.iter().position(bad) {
        return Err(Unfit::Purse(at));
    }
    // Every debt has two ends, and so has every way for cash.
    let ends = 2 * (debts.len() as u128 + purses.len() as u128 + u128::from(parties));
    let sum: u128 = debts.iter().map(|d| u128::from(d.amount)).sum::<u128>()
        + purses.iter().map(|p| u128::from(p.cash)).sum::<u128>();
    let most = u128::from(i64::MAX.unsigned_abs());
    if sum >= most || parties >= flow::PARTIES || ends >= u128::from(u32::MAX) {
        return Err(Unfit::TooMuch);
    }
    Ok(())
}
