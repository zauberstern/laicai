//! # laicai-seal
//!
//! Everything laicai tells an agent, it also writes down where it cannot be
//! quietly changed. This crate is that place.
//!
//! - [`tree`] is the Merkle tree of RFC 9162, with inclusion and consistency
//!   proofs, hashed with domain-separated BLAKE3.
//! - [`head`] signs the tree's state with ed25519.
//! - [`fresh`] commits, with every head, to which entry is the latest for each
//!   key, so a receipt also proves its payload was not stale.
//! - [`log`] ties those together and issues [`Receipt`]s that anyone holding
//!   the notary's public key can check offline.
//! - [`archive`] is the on-disk form an auditor replays.
//! - [`witness`] lets a second party countersign heads, so the notary cannot
//!   show different histories to different people.
//! - [`claims`] checks the numbers in an agent's prose against facts that
//!   came with receipts.
//!
//! The log does not decide what is true. It makes lying expensive to hide.

pub mod archive;
pub mod claims;
pub mod fresh;
pub mod head;
pub mod log;
pub mod tree;
pub mod witness;

pub use head::{Notary, SignedHead, TreeHead};
pub use log::{Log, Receipt, ReceiptError};
pub use tree::{ProofError, Tree};
pub use witness::{Cosignature, Evidence, Witness};
