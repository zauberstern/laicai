//! The vocabulary of laicai.
//!
//! Every other crate in the workspace speaks in the types defined here, so the
//! rules they encode hold everywhere at once:
//!
//! * money is an integer count of minor units tagged with its currency, and two
//!   currencies never meet without an explicit, rounded conversion;
//! * every identifier is a distinct type, so a cell id can never be passed where
//!   an account id is expected;
//! * every hash is domain-separated, so a digest computed for one purpose can
//!   never be replayed as proof of another;
//! * JSON that gets hashed is canonicalised first (RFC 8785), so two equal
//!   documents always produce one digest.
//!
//! There is no floating point anywhere in this crate. The workspace lints deny
//! float arithmetic outright; this crate is the reason that rule is livable.

pub mod canon;
mod date;
pub mod digest;
pub mod hex;
pub mod id;
pub mod money;

pub use date::day_number;
pub use digest::{Digest, Domain};
pub use id::{AccountId, CellId, CustodianId, InstrumentId, IssuerId, TransferId};
pub use money::{Currency, Money, MoneyError, Ppb, Rate, Rounding, Units};
