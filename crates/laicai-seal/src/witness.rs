//! Witnesses: someone other than the notary who remembers.
//!
//! A notary could keep two histories and show each auditor the one that
//! suits. A witness countersigns a head only if the new log extends the one
//! it saw last. A notary that tries leaves it with two signed heads that
//! contradict each other, and that is [`Evidence`] for anyone with the public
//! key. After Certificate Transparency's witnesses:
//! <https://github.com/C2SP/C2SP/blob/main/tlog-witness.md>.
//!
//! A cosignature says that the entries only grew. The freshness root follows
//! from the entries, and an auditor checks it.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use laicai_core::{Digest, Domain};

use crate::head::{SignedHead, TreeHead};
use crate::tree::verify_consistency;

/// Two heads signed by the same notary that cannot both be true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The head the witness had already accepted.
    pub earlier: SignedHead,
    /// The head that contradicts it.
    pub later: SignedHead,
}

impl Evidence {
    /// Checks the evidence from scratch: both heads carry the notary's
    /// signature, and the consistency `proof` offered between them fails, or
    /// none can exist.
    #[must_use]
    pub fn holds(&self, notary: &VerifyingKey, proof: &[Digest]) -> bool {
        let (a, b) = (&self.earlier.head, &self.later.head);
        self.earlier.verify(notary) && self.later.verify(notary) && contradicts(a, b, proof)
    }
}

/// Whether `later` fails to extend `earlier`.
fn contradicts(earlier: &TreeHead, later: &TreeHead, proof: &[Digest]) -> bool {
    if later.size < earlier.size {
        return true;
    }
    if later.size == earlier.size {
        // The freshness root is a function of the entries, so one tree
        // has one. Two for the same tree is a lie about which answers
        // are current.
        return (later.root, later.fresh) != (earlier.root, earlier.fresh);
    }
    verify_consistency(earlier.size, &earlier.root, later.size, &later.root, proof).is_err()
}

/// Why a witness would not countersign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The head does not carry the notary's signature. Not evidence of
    /// anything: anyone can make one of these.
    NotFromTheNotary,
    /// The notary signed a head that does not extend the one this witness
    /// holds. Keep the evidence; it convicts the notary.
    Contradiction(Box<Evidence>),
}

/// A witness's signature over a head it checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cosignature {
    /// The witness's public key.
    pub witness: [u8; 32],
    /// Ed25519 signature over the head, in the cosignature domain.
    pub signature: [u8; 64],
}

impl Cosignature {
    /// Checks this cosignature over `head`.
    #[must_use]
    pub fn verify(&self, head: &TreeHead) -> bool {
        VerifyingKey::from_bytes(&self.witness).is_ok_and(|key| {
            key.verify_strict(&message(head).0, &Signature::from_bytes(&self.signature))
                .is_ok()
        })
    }
}

/// What a witness signs. A different domain from the notary's own
/// signature, so one can never be passed off as the other.
fn message(head: &TreeHead) -> Digest {
    Domain::Cosignature.hash(&head.message().0)
}

/// How many of `trusted` witnesses have validly cosigned `head`. Each
/// witness counts once however many cosignatures it contributes.
#[must_use]
pub fn quorum(head: &TreeHead, cosignatures: &[Cosignature], trusted: &[[u8; 32]]) -> usize {
    trusted
        .iter()
        .filter(|key| {
            cosignatures
                .iter()
                .any(|c| c.witness == **key && c.verify(head))
        })
        .count()
}

/// A witness: a key and a memory of the last head it accepted.
pub struct Witness {
    key: SigningKey,
    notary: VerifyingKey,
    seen: Option<SignedHead>,
}

impl core::fmt::Debug for Witness {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Witness")
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl Witness {
    /// A witness for one notary's log. `seen` is the head remembered from
    /// last time, or `None` for a witness meeting the log for the first
    /// time, which trusts the first head it is shown.
    #[must_use]
    pub fn new(secret: &[u8; 32], notary: VerifyingKey, seen: Option<SignedHead>) -> Witness {
        Witness {
            key: SigningKey::from_bytes(secret),
            notary,
            seen,
        }
    }

    /// The witness's public key, which clients pin.
    #[must_use]
    pub fn public(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// The head to remember across restarts.
    #[must_use]
    pub fn seen(&self) -> Option<SignedHead> {
        self.seen
    }

    /// Countersigns `head` if `proof` shows that it extends the remembered
    /// one, which it then replaces.
    ///
    /// # Errors
    ///
    /// [`Refused`], with evidence when the notary contradicted itself.
    pub fn observe(&mut self, head: SignedHead, proof: &[Digest]) -> Result<Cosignature, Refused> {
        if !head.verify(&self.notary) {
            return Err(Refused::NotFromTheNotary);
        }
        if let Some(earlier) = self.seen
            && contradicts(&earlier.head, &head.head, proof)
        {
            return Err(Refused::Contradiction(Box::new(Evidence {
                earlier,
                later: head,
            })));
        }
        self.seen = Some(head);
        Ok(Cosignature {
            witness: self.public(),
            signature: self.key.sign(&message(&head.head).0).to_bytes(),
        })
    }
}
