//! The log itself, and the receipts it hands out.

use ed25519_dalek::VerifyingKey;
use laicai_core::{Digest, Domain};

use crate::archive::{self, AuditError, Stretch, Written};
use crate::fresh::{FreshProof, Freshness};
use crate::head::{Notary, SignedHead, TreeHead};
use crate::tree::{self, ProofError, Tree};

/// An append-only, notarised log of `(key, payload)` entries: what an entry
/// is about, and the canonical bytes of what was said. It keeps hashes; the
/// archive keeps the bytes.
#[derive(Debug)]
pub struct Log {
    tree: Tree,
    keys: tree::Row,
    fresh: Freshness,
    notary: Notary,
    head: Option<SignedHead>,
}

/// Everything an outsider needs to believe one payload, given only the
/// notary's public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// What the entry is about.
    pub key: Digest,
    /// Position in the log.
    pub index: u64,
    /// The signed head the proofs are against.
    pub head: SignedHead,
    /// Audit path from the leaf to `head.head.root`.
    pub inclusion: Vec<Digest>,
    /// Proof that this entry is the latest for `key` as of `head`.
    pub fresh: FreshProof,
}

/// Why a receipt was refused, either at issue or at verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptError {
    /// No entry at that index, or one from before the log was told to forget.
    NoSuchEntry,
    /// A newer entry exists for the same key; quoting this one would mislead.
    Superseded {
        /// The entry that replaced it.
        latest: u64,
    },
    /// No head has been signed yet that covers the entry.
    NotYetSigned,
    /// The notary's signature does not verify.
    BadSignature,
    /// The payload does not hash to the logged leaf.
    Inclusion(ProofError),
    /// The freshness proof does not lead to the signed freshness root.
    Freshness(ProofError),
}

impl Log {
    /// An empty log with the given notary.
    pub fn new(notary: Notary) -> Self {
        Self {
            tree: Tree::new(),
            keys: tree::Row::default(),
            fresh: Freshness::default(),
            notary,
            head: None,
        }
    }

    /// Continues from an archive of the same notary: audits it in full and
    /// takes up its entries and last head, so a witness sees one log across
    /// restarts.
    ///
    /// # Errors
    ///
    /// Whatever the audit found; the log is left as it was.
    ///
    /// # Panics
    ///
    /// If the log already has entries.
    pub fn resume(&mut self, bytes: &[u8]) -> Result<u64, AuditError> {
        assert!(self.is_empty(), "only an empty log can resume an archive");
        let rebuilt = archive::rebuild(bytes, &self.public())?;
        Ok(self.take_up(rebuilt))
    }

    /// [`Log::resume`], without checking again the heads up to an
    /// [`archive::Stretch`] the notary has logged, if the bytes are the same.
    /// `vouched` reads that off an entry, and has to be sure from the key
    /// that only the notary could have put it there. Returns also the
    /// archive's digest, to go on with.
    ///
    /// # Errors
    ///
    /// Whatever the audit found; the log is left as it was.
    ///
    /// # Panics
    ///
    /// If the log already has entries.
    pub fn resume_vouched(
        &mut self,
        bytes: &[u8],
        vouched: impl FnMut(&Digest, &[u8]) -> Option<Stretch>,
    ) -> Result<(u64, Written), AuditError> {
        assert!(self.is_empty(), "only an empty log can resume an archive");
        let (rebuilt, written) = archive::rebuild_vouched(bytes, &self.public(), vouched)?;
        Ok((self.take_up(rebuilt), written))
    }

    fn take_up(&mut self, rebuilt: archive::Rebuilt) -> u64 {
        self.tree = rebuilt.tree;
        self.fresh = rebuilt.fresh;
        self.keys = rebuilt.keys.into();
        self.head = rebuilt.audit.last;
        self.len()
    }

    /// Appends an entry and returns its index. The entry is not provable until
    /// the next [`Log::sign`].
    pub fn append(&mut self, key: Digest, payload: &[u8]) -> u64 {
        let index = self.tree.push(leaf(&key, payload));
        self.keys.push(key);
        self.fresh.bump(key, index);
        index
    }

    /// Forgets what only receipts for entries up to here would need. Call it
    /// when they all have theirs: none can be issued for them afterwards.
    /// What the log is and what it says next stay the same.
    pub fn forget(&mut self) {
        self.tree.forget(self.tree.len());
        self.keys.forget(self.keys.len());
    }

    /// The latest entry for `key`, signed for or not.
    pub fn latest(&self, key: &Digest) -> Option<u64> {
        self.fresh.latest(key)
    }

    /// Number of entries.
    pub fn len(&self) -> u64 {
        self.tree.len()
    }

    /// Whether nothing has been logged.
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }

    /// Signs the current state and makes it the head receipts are issued
    /// against.
    pub fn sign(&mut self, issued_at: u64) -> SignedHead {
        let head = TreeHead {
            size: self.tree.len(),
            root: self.tree.root(),
            fresh: self.fresh.root(),
            issued_at,
        };
        let signed = self.notary.sign(head);
        self.head = Some(signed);
        signed
    }

    /// The latest signed head.
    pub fn head(&self) -> Option<SignedHead> {
        self.head
    }

    /// The notary's public key.
    pub fn public(&self) -> VerifyingKey {
        self.notary.public()
    }

    /// The tree, for consistency proofs and audits.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Issues a receipt for the entry at `index` against the latest head.
    pub fn receipt(&self, index: u64) -> Result<Receipt, ReceiptError> {
        let key = *self
            .keys
            .get(usize::try_from(index).map_err(|_| ReceiptError::NoSuchEntry)?)
            .ok_or(ReceiptError::NoSuchEntry)?;
        let head = self
            .head
            .filter(|h| h.head.size > index)
            .ok_or(ReceiptError::NotYetSigned)?;
        if head.head.size != self.tree.len() {
            // Freshness is only provable against the map as it stands now.
            return Err(ReceiptError::NotYetSigned);
        }
        let latest = self.fresh.latest(&key).ok_or(ReceiptError::NoSuchEntry)?;
        if latest != index {
            return Err(ReceiptError::Superseded { latest });
        }
        let inclusion = self
            .tree
            .inclusion(index, head.head.size)
            .map_err(ReceiptError::Inclusion)?;
        let fresh = self.fresh.prove(&key).ok_or(ReceiptError::NoSuchEntry)?;
        Ok(Receipt {
            key,
            index,
            head,
            inclusion,
            fresh,
        })
    }
}

impl Receipt {
    /// Checks the receipt against a payload and the notary's key. Success
    /// means: the notary signed a log that contains exactly this payload
    /// under this key, and nothing newer for the key at that point.
    pub fn verify(&self, payload: &[u8], notary: &VerifyingKey) -> Result<(), ReceiptError> {
        if !self.head.verify(notary) {
            return Err(ReceiptError::BadSignature);
        }
        let h = &self.head.head;
        tree::verify_inclusion(
            &leaf(&self.key, payload),
            self.index,
            h.size,
            &self.inclusion,
            &h.root,
        )
        .map_err(ReceiptError::Inclusion)?;
        self.fresh
            .verify(&self.key, self.index, &h.fresh)
            .map_err(ReceiptError::Freshness)
    }
}

/// The leaf hash of one entry.
pub fn leaf(key: &Digest, payload: &[u8]) -> Digest {
    Domain::SealLeaf.hash_parts(&[&key.0, payload])
}
