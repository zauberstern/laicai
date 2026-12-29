//! Domain-separated BLAKE3 digests.
//!
//! A digest in laicai always answers two questions: *what bytes* and *for what
//! purpose*. The purpose is a [`Domain`], fed to BLAKE3's key-derivation mode
//! as its context string. Two digests over identical bytes in different
//! domains are unrelated, which closes a whole family of substitution attacks
//! (a receipt hash presented as a log leaf, a schema hash presented as a
//! receipt, and so on). See David Wong, *Real-World Cryptography*, ch. 2, or
//! the BLAKE3 specification §5.3 for the construction.

use core::fmt;
use std::sync::OnceLock;

/// A 32-byte BLAKE3 output.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Digest(pub [u8; 32]);

/// Every purpose a digest can serve. Adding a variant is cheap; reusing one
/// for a new purpose is a security bug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Leaves of the audit log.
    SealLeaf,
    /// Interior nodes of the audit log.
    SealNode,
    /// Entries of the freshness map committed by each tree head.
    SealFresh,
    /// The bytes a notary signs when it vouches for a tree head.
    TreeHead,
    /// Provenance receipts attached to tool results.
    Receipt,
    /// Pinned MCP tool schemas.
    ToolSchema,
    /// Frames of the book's journal.
    Journal,
    /// The look-through graph as a whole.
    Graph,
    /// A rule set, kernel version and schema: the "definition" of a view.
    Definition,
    /// Per-cell pseudonymisation keys.
    Pseudonym,
    /// The bytes an issuer signs when it grants an agent a capability.
    Capability,
    /// The bytes a witness signs when it vouches for a head it has checked.
    Cosignature,
    /// Everything a book holds, for comparing two copies of it.
    Book,
    /// The running digest over every command in a journal, in order.
    JournalChain,
    /// Pages of settled history on the disk.
    Page,
    /// The checkpoint that names them.
    Checkpoint,
    /// Forks of the freshness map.
    SealFreshNode,
    /// The legs a proposal reserved, as the log remembers them.
    ReservedLegs,
    /// A stretch of an archive, as its notary wrote or last audited it.
    Archive,
    /// A recorded day of a market, for agents to train on.
    GymDay,
    /// The record of what agents did there.
    GymRecord,
    /// A proposal to cancel debts around loops.
    Netting,
    /// What one party has, under a total of what all have.
    TotalLeaf,
    /// Two parts of such a total, added up.
    TotalNode,
    /// The bytes a notary signs when it vouches for such a total.
    Total,
    /// What keeps a party's leaf from being guessed.
    TotalSalt,
    /// An order given to a payment house, with all the orders before it.
    Orders,
    /// The bytes a party signs when it gives a payment house an order.
    SignedOrder,
}

impl Domain {
    const fn context(self) -> &'static str {
        match self {
            Domain::SealLeaf => "laicai 2026 seal leaf v1",
            Domain::SealNode => "laicai 2026 seal node v1",
            Domain::SealFresh => "laicai 2026 seal freshness v1",
            Domain::TreeHead => "laicai 2026 seal tree head v1",
            Domain::Receipt => "laicai 2026 receipt v1",
            Domain::ToolSchema => "laicai 2026 tool schema v1",
            Domain::Journal => "laicai 2026 journal frame v1",
            Domain::Graph => "laicai 2026 lookthrough graph v1",
            Domain::Definition => "laicai 2026 view definition v1",
            Domain::Pseudonym => "laicai 2026 pseudonym key v1",
            Domain::Capability => "laicai 2026 capability v1",
            Domain::Cosignature => "laicai 2026 witness cosignature v1",
            Domain::Book => "laicai 2026 book state v2",
            Domain::JournalChain => "laicai 2026 journal chain v1",
            Domain::Page => "laicai 2026 history page v1",
            Domain::Checkpoint => "laicai 2026 checkpoint v1",
            Domain::SealFreshNode => "laicai 2026 seal freshness node v2",
            Domain::ReservedLegs => "laicai 2026 reserved legs v1",
            Domain::Archive => "laicai 2026 archive v1",
            Domain::GymDay => "laicai 2026 gym day v1",
            Domain::GymRecord => "laicai 2026 gym record v1",
            Domain::Netting => "laicai 2026 netting v1",
            Domain::TotalLeaf => "laicai 2026 total leaf v1",
            Domain::TotalNode => "laicai 2026 total node v1",
            Domain::Total => "laicai 2026 total v1",
            Domain::TotalSalt => "laicai 2026 total salt v1",
            Domain::Orders => "laicai 2026 orders v1",
            Domain::SignedOrder => "laicai 2026 signed order v1",
        }
    }

    const ALL: [Domain; 28] = [
        Domain::SealLeaf,
        Domain::SealNode,
        Domain::SealFresh,
        Domain::TreeHead,
        Domain::Receipt,
        Domain::ToolSchema,
        Domain::Journal,
        Domain::Graph,
        Domain::Definition,
        Domain::Pseudonym,
        Domain::Capability,
        Domain::Cosignature,
        Domain::Book,
        Domain::JournalChain,
        Domain::Page,
        Domain::Checkpoint,
        Domain::SealFreshNode,
        Domain::ReservedLegs,
        Domain::Archive,
        Domain::GymDay,
        Domain::GymRecord,
        Domain::Netting,
        Domain::TotalLeaf,
        Domain::TotalNode,
        Domain::Total,
        Domain::TotalSalt,
        Domain::Orders,
        Domain::SignedOrder,
    ];

    /// Starts an incremental hash in this domain.
    ///
    /// Deriving a domain's key hashes its context string, which costs more
    /// than hashing a tree node does. The derived hashers are made once and
    /// copied from then on.
    pub fn hasher(self) -> blake3::Hasher {
        static READY: OnceLock<[blake3::Hasher; 28]> = OnceLock::new();
        READY.get_or_init(|| Domain::ALL.map(|d| blake3::Hasher::new_derive_key(d.context())))
            [self as usize]
            .clone()
    }

    /// Hashes one contiguous byte string in this domain.
    pub fn hash(self, bytes: &[u8]) -> Digest {
        Digest(*self.hasher().update(bytes).finalize().as_bytes())
    }

    /// Hashes several byte strings, each length-prefixed so that
    /// `["ab", "c"]` and `["a", "bc"]` can never collide.
    pub fn hash_parts(self, parts: &[&[u8]]) -> Digest {
        let mut h = self.hasher();
        for part in parts {
            h.update(&(part.len() as u64).to_le_bytes());
            h.update(part);
        }
        Digest(*h.finalize().as_bytes())
    }

    /// Derives a 32-byte key for this domain from secret key material.
    pub fn derive_key(self, material: &[u8]) -> [u8; 32] {
        blake3::derive_key(self.context(), material)
    }
}

impl Digest {
    /// The all-zero digest, used only as "nothing yet" in fresh structures.
    pub const ZERO: Digest = Digest([0; 32]);

    /// Lowercase hex, the form digests take on the wire and in logs.
    pub fn to_hex(&self) -> String {
        crate::hex::encode(&self.0)
    }

    /// Parses 64 hex characters, either case.
    pub fn from_hex(s: &str) -> Option<Digest> {
        crate::hex::decode(s)?.try_into().ok().map(Digest)
    }

    /// The first eight hex characters, for humans skimming a log.
    pub fn short(&self) -> String {
        self.to_hex()[..8].to_owned()
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.short())
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_made_hashers_are_the_derived_ones() {
        for (i, domain) in Domain::ALL.into_iter().enumerate() {
            assert_eq!(domain as usize, i, "ALL must list the variants in order");
            let fresh = blake3::Hasher::new_derive_key(domain.context())
                .update(b"x")
                .finalize();
            assert_eq!(domain.hash(b"x").0, *fresh.as_bytes());
        }
    }

    #[test]
    fn domains_separate_identical_bytes() {
        assert_ne!(Domain::Receipt.hash(b"x"), Domain::SealLeaf.hash(b"x"));
    }

    #[test]
    fn parts_are_unambiguous() {
        assert_ne!(
            Domain::Receipt.hash_parts(&[b"ab", b"c"]),
            Domain::Receipt.hash_parts(&[b"a", b"bc"])
        );
    }

    #[test]
    fn hex_round_trips() {
        let d = Domain::Graph.hash(b"lookthrough");
        assert_eq!(Digest::from_hex(&d.to_hex()), Some(d));
        assert_eq!(Digest::from_hex(&d.to_hex().to_uppercase()), Some(d));
        assert_eq!(Digest::from_hex("zz"), None);
    }

    #[test]
    fn keys_are_derived_per_domain_and_digests_print_as_hex() {
        let key = Domain::Capability.derive_key(b"seed");
        assert_ne!(key, Domain::Cosignature.derive_key(b"seed"));
        assert_ne!(key, Domain::Capability.derive_key(b"another seed"));

        let digest = Domain::Capability.hash(b"x");
        assert_eq!(digest.to_string(), digest.to_hex());
        assert_eq!(digest.short(), digest.to_hex()[..8]);
        assert_eq!(Digest::from_hex(&digest.to_hex()), Some(digest));
    }
}
