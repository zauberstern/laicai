//! One proof for many entries: everything ever said about one key.
//!
//! A receipt says that an answer is in the log and is the latest. It says
//! nothing about the ones before it, and a file of receipts does not show
//! that one was left out. This proves many entries against one signed head,
//! sharing the hashes that their paths have in common, and that the last of
//! them is the latest for its key. That none in between is missing is for
//! whoever reads the entries, if each names the one before.
//!
//! What is proved, and that one proof covers a span of history, follows
//! Smaran (SOSP 2026). It commits to histories with a pairing-based scheme;
//! these are the hashes the log has already.

use ed25519_dalek::VerifyingKey;
use laicai_core::Digest;

use crate::archive::{self, AuditError};
use crate::fresh::FreshProof;
use crate::head::SignedHead;
use crate::log::ReceiptError;
use crate::tree;

/// The proof that some entries are in the log as it stood at a signed head,
/// and that the last of them is the latest for its key there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Together {
    /// The signed head the proofs are against.
    pub head: SignedHead,
    /// See [`crate::Tree::inclusions`].
    pub inclusions: Vec<Digest>,
    /// Proof that the last entry is the latest for its key.
    pub fresh: FreshProof,
}

/// Audits an archive and proves the entries at `places`, which go up and end
/// with the latest for `key`, against its last head. `None` if they do not.
///
/// # Errors
///
/// Whatever the audit found.
pub fn prove(
    bytes: &[u8],
    notary: &VerifyingKey,
    key: &Digest,
    places: &[u64],
) -> Result<Option<Together>, AuditError> {
    let rebuilt = archive::rebuild(bytes, notary)?;
    let latest = rebuilt.fresh.latest(key);
    Ok((|| {
        let head = rebuilt.audit.last?;
        (latest == places.last().copied()).then_some(())?;
        Some(Together {
            head,
            inclusions: rebuilt.tree.inclusions(places, head.head.size).ok()?,
            fresh: rebuilt.fresh.prove(key)?,
        })
    })())
}

impl Together {
    /// Checks that the notary signed a log with each of `leaves` at its place
    /// (see [`crate::log::leaf`]), and that it had nothing for `key` after
    /// the last of them.
    ///
    /// # Errors
    ///
    /// If any part of that does not hold.
    pub fn verify(
        &self,
        key: &Digest,
        leaves: &[(u64, Digest)],
        notary: &VerifyingKey,
    ) -> Result<(), ReceiptError> {
        if !self.head.verify(notary) {
            return Err(ReceiptError::BadSignature);
        }
        let head = &self.head.head;
        tree::verify_inclusions(leaves, head.size, &self.inclusions, &head.root)
            .map_err(ReceiptError::Inclusion)?;
        let (latest, _) = leaves.last().ok_or(ReceiptError::NoSuchEntry)?;
        self.fresh
            .verify(key, *latest, &head.fresh)
            .map_err(ReceiptError::Freshness)
    }
}
