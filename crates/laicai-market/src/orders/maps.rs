//! The maps the order book is made with. A solver cannot follow the insides
//! of the standard library's, so the proofs put a small list in their place.

#[cfg(kani)]
pub(super) use super::proofs::Few as BTreeMap;
#[cfg(not(kani))]
pub(super) use std::collections::BTreeMap;

/// Where each waiting order is, by its number.
#[cfg(kani)]
pub(super) type Places = BTreeMap<u64, super::At>;
#[cfg(not(kani))]
pub(super) type Places = super::Numbered<super::At>;
