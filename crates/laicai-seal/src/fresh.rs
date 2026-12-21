//! The freshness map: for every key, which log entry is the latest.
//!
//! An inclusion proof says "this entry was logged". It does not say "and
//! nothing newer was logged for the same thing since", which is exactly what
//! an agent quoting a position needs to know. Following `GlassDB` (Yue et
//! al., VLDB 2023), each tree head also commits to a sorted map of
//! `key → latest index`; a receipt carries a proof into that map too, so a
//! stale quote is caught by a verifier that never sees the log.
//!
//! The map is rebuilt into a tree only when a head is taken after it changed.
//! That is O(keys) per head, which is fine for heads taken per batch; a
//! persistent sorted Merkle structure would make it O(log keys), and is the
//! obvious upgrade if heads ever need to be cheap.

use std::collections::BTreeMap;

use laicai_core::{Digest, Domain};

use crate::tree::Tree;

/// Sorted `key → latest leaf index`, with a lazily rebuilt Merkle tree.
#[derive(Clone, Debug, Default)]
pub struct Freshness {
    latest: BTreeMap<Digest, u64>,
    tree: Option<Tree>,
}

/// A proof that `key → index` is an entry of the committed map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshProof {
    /// Position of the entry in key order.
    pub rank: u64,
    /// Number of keys in the committed map.
    pub size: u64,
    /// Audit path to the freshness root.
    pub path: Vec<Digest>,
}

impl Freshness {
    /// Records that `index` is now the latest entry for `key`.
    pub fn bump(&mut self, key: Digest, index: u64) {
        self.latest.insert(key, index);
        self.tree = None;
    }

    /// The latest index for `key`.
    pub fn latest(&self, key: &Digest) -> Option<u64> {
        self.latest.get(key).copied()
    }

    /// The root over the current map.
    pub fn root(&mut self) -> Digest {
        self.tree().root()
    }

    /// Proves `key`'s current entry against [`Freshness::root`].
    pub fn prove(&mut self, key: &Digest) -> Option<FreshProof> {
        let rank = self.latest.range(..key).count() as u64;
        self.latest.get(key)?;
        let tree = self.tree();
        let size = tree.len();
        let path = tree.inclusion(rank, size).ok()?;
        Some(FreshProof { rank, size, path })
    }

    fn tree(&mut self) -> &Tree {
        self.tree.get_or_insert_with(|| {
            let mut t = Tree::new();
            for (k, i) in &self.latest {
                t.push(entry(k, *i));
            }
            t
        })
    }
}

/// The leaf hash of one map entry.
pub fn entry(key: &Digest, index: u64) -> Digest {
    Domain::SealFresh.hash_parts(&[&key.0, &index.to_le_bytes()])
}
