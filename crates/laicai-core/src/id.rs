//! Identifiers, each a type of its own, so that the compiler catches a cell
//! where an account belongs.
//!
//! Accounts and transfers have 128 bits, so that ids can be made without
//! asking anybody; the others are small and dense and serve as array offsets.

use core::fmt;

macro_rules! ident {
    ($(#[$doc:meta])* $name:ident($inner:ty), $prefix:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        pub struct $name(pub $inner);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(self, f)
            }
        }
    };
}

ident!(
    /// One family, foundation or mandate: the unit of isolation. Nothing in
    /// laicai ever reads across two cells in a single operation.
    CellId(u32),
    "cell:"
);
ident!(
    /// A ledger account. Unique across the whole book, not just within a cell.
    AccountId(u128),
    "acct:"
);
ident!(
    /// A transfer between two accounts. Idempotency key as well as identity:
    /// submitting the same id twice is answered, never applied twice.
    TransferId(u128),
    "xfer:"
);
ident!(
    /// A security, fund or other holdable thing, as a dense index.
    InstrumentId(u32),
    "inst:"
);
ident!(
    /// The legal entity that ultimately stands behind an instrument.
    IssuerId(u32),
    "issuer:"
);
ident!(
    /// A bank or other keeper that holds assets for clients. A holding is
    /// kept somewhere; the same share at two banks is two positions that
    /// add up to one exposure.
    CustodianId(u16),
    "bank:"
);

impl CustodianId {
    /// Holdings nobody has said the keeper of: the books of an office with
    /// one custodian, or one that does not record which.
    pub const HOUSE: CustodianId = CustodianId(0);
}

impl IssuerId {
    /// The bucket for exposure traced to no issuer. Look-through never drops
    /// weight it cannot place, so totals still add up and the gap shows.
    pub const UNMAPPED: IssuerId = IssuerId(u32::MAX);
}
