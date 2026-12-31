//! The vocabulary of laicai: exact money, identifiers that cannot be mixed
//! up, digests bound to a purpose, and JSON with one spelling.
//!
//! Nothing here uses floating point, and the workspace's lints forbid it
//! everywhere else.

pub mod canon;
mod date;
pub mod digest;
pub mod hex;
pub mod id;
pub mod money;
pub mod share;

pub use date::day_number;
pub use digest::{Digest, Domain};
pub use id::{AccountId, CellId, CustodianId, InstrumentId, IssuerId, TransferId};
pub use money::{Currency, Money, MoneyError, Ppb, Rate, Rounding, Units};
