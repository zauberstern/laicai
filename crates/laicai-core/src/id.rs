//! Identifiers.
//!
//! Each identifier is a newtype so that the compiler, not a code reviewer,
//! catches a cell id passed where an account id belongs. Widths follow the
//! data they name: accounts and transfers use 128 bits like TigerBeetle, so
//! ids can be minted client-side without coordination; cells, instruments and
//! issuers are small dense indexes that double as array offsets.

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
    /// The bucket for exposure that could not be traced to any issuer.
    ///
    /// Look-through never drops weight it cannot place; it parks it here so
    /// that totals still add up and the gap stays visible.
    pub const UNMAPPED: IssuerId = IssuerId(u32::MAX);
}
