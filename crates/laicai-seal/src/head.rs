//! Signed tree heads: a notary's promise about the log at one moment.
//!
//! A head commits to three things at once: how long the log is, the Merkle
//! root of its entries, and the root of the freshness map (which entry is the
//! latest for each key). An auditor who keeps the heads it has seen can later
//! demand a consistency proof between any two of them; a log that rewrote
//! history cannot produce one. That is the whole trick of Certificate
//! Transparency, and it travels well: <https://certificate.transparency.dev/howctworks/>.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use laicai_core::{Digest, Domain, hex};

/// What a notary signs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeHead {
    /// Number of entries in the log.
    pub size: u64,
    /// Merkle root over the entries.
    pub root: Digest,
    /// Merkle root over the freshness map.
    pub fresh: Digest,
    /// When the notary signed, in the caller's clock (milliseconds is usual).
    pub issued_at: u64,
}

/// A tree head together with the notary's ed25519 signature over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedHead {
    /// The head itself.
    pub head: TreeHead,
    /// Ed25519 signature over [`TreeHead::message`].
    pub signature: [u8; 64],
}

impl TreeHead {
    /// The 32 bytes that get signed: a domain-separated digest of every field,
    /// so a signature over a head can never double as a signature over
    /// anything else the same key might sign.
    pub fn message(&self) -> Digest {
        Domain::TreeHead.hash_parts(&[
            &self.size.to_le_bytes(),
            &self.root.0,
            &self.fresh.0,
            &self.issued_at.to_le_bytes(),
        ])
    }
}

/// Holds the signing key. One notary per deployment; its public half is what
/// auditors pin.
pub struct Notary {
    key: SigningKey,
}

impl core::fmt::Debug for Notary {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Notary")
            .field("public", &self.public().to_bytes())
            .finish_non_exhaustive()
    }
}

impl Notary {
    /// A notary from 32 bytes of secret seed. Where the seed comes from (an
    /// HSM, a sealed file, a KMS) is the operator's business, not this crate's.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(seed),
        }
    }

    /// The key auditors verify against.
    pub fn public(&self) -> VerifyingKey {
        self.key.verifying_key()
    }

    /// Signs a head.
    pub fn sign(&self, head: TreeHead) -> SignedHead {
        let signature = self.key.sign(&head.message().0).to_bytes();
        SignedHead { head, signature }
    }

    /// Signs a digest made in a domain of its own, so that it can never pass
    /// for anything else this key signs.
    pub(crate) fn sign_digest(&self, message: &Digest) -> [u8; 64] {
        self.key.sign(&message.0).to_bytes()
    }
}

/// The first word of a head written as text.
const LINE: &str = "laicai-head-v1";

impl SignedHead {
    /// The head as one line of text: something to keep in a file, paste
    /// into a ticket, or anchor in any system that keeps what it is given
    /// (a public repository, a timestamping service, a newspaper).
    #[must_use]
    pub fn to_line(&self) -> String {
        let h = &self.head;
        format!(
            "{LINE} {} {} {} {} {}",
            h.size,
            h.root,
            h.fresh,
            h.issued_at,
            hex::encode(&self.signature)
        )
    }

    /// Reads a line written by [`SignedHead::to_line`]. The signature is
    /// not checked here; [`SignedHead::verify`] does that.
    #[must_use]
    pub fn from_line(line: &str) -> Option<SignedHead> {
        let mut words = line.split_whitespace();
        if words.next()? != LINE {
            return None;
        }
        let head = TreeHead {
            size: words.next()?.parse().ok()?,
            root: Digest::from_hex(words.next()?)?,
            fresh: Digest::from_hex(words.next()?)?,
            issued_at: words.next()?.parse().ok()?,
        };
        let signature = hex::decode(words.next()?)?.try_into().ok()?;
        words
            .next()
            .is_none()
            .then_some(SignedHead { head, signature })
    }

    /// Checks the signature with the strict verifier, which rejects the
    /// malleable and small-order edge cases plain Ed25519 lets through.
    pub fn verify(&self, key: &VerifyingKey) -> bool {
        key.verify_strict(
            &self.head.message().0,
            &Signature::from_bytes(&self.signature),
        )
        .is_ok()
    }
}
