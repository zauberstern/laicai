//! Witnesses: someone other than the notary who remembers.
//!
//! A signed head proves the notary said something. It does not prove the
//! notary said the same thing to everyone. A notary that is compromised, or
//! leaned on, can keep two histories and show each auditor the one that
//! suits: the *split view*. No amount of checking one history finds it.
//!
//! The defence is old and simple. A witness keeps the last head it saw and
//! countersigns a new one only after checking that the new log extends the
//! old one, entry for entry. A client that asks for a head carrying a
//! witness's cosignature knows the notary could not have shown the witness
//! one history and the client another. If the notary tries, the witness is
//! left holding two signed heads that contradict each other, and that pair
//! is [`Evidence`] anyone can check with nothing but the notary's public
//! key. This is the gossip-and-witness design of Certificate Transparency
//! (<https://www.rfc-editor.org/rfc/rfc9162#section-8.1.3>) and of the
//! transparency-log witness network (<https://github.com/C2SP/C2SP/blob/main/tlog-witness.md>).
//!
//! What a cosignature covers: that the entries only ever grew. The
//! freshness root rides along in the head; it is a function of the entries,
//! so an auditor who replays the archive checks it there.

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
    /// signature, and no honest log could have produced both. `proof` is the
    /// consistency proof the notary offered between them, if any; evidence
    /// stands when that proof fails, or when none can exist at all.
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

    /// Checks that `head` extends the remembered one, using the notary's
    /// consistency `proof`, and countersigns it. The remembered head moves
    /// forward only on success.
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
