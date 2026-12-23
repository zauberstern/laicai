//! The Merkle tree of RFC 9162 (Certificate Transparency 2.0), §2.1.
//!
//! Two departures from the RFC, both deliberate. Leaves and interior nodes are
//! separated by BLAKE3 key-derivation contexts instead of the `0x00`/`0x01`
//! prefix bytes, which gives the same second-preimage protection and lets the
//! freshness map reuse this tree with its own leaf domain. And the tree keeps
//! every complete, aligned subtree it has ever formed, so the root of any
//! prefix costs O(log n) lookups rather than a rehash of the whole log.
//!
//! The proof algorithms are transcribed from the RFC and named after it, so a
//! reader can hold the two side by side:
//! <https://www.rfc-editor.org/rfc/rfc9162#section-2.1>.

use laicai_core::{Digest, Domain};

use crate::shared;

/// An append-only Merkle tree over pre-hashed leaves.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// `levels[k][i]` is the root of the complete subtree covering leaves
    /// `i·2ᵏ .. (i+1)·2ᵏ`. Level 0 is the leaves themselves.
    levels: Vec<Vec<Digest>>,
}

/// Why a proof did not check out. Deliberately unspecific beyond the shape:
/// a verifier should treat every failure the same way, by not trusting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProofError {
    /// The index or size does not describe a leaf of the tree.
    OutOfRange,
    /// The proof has the wrong number of hashes for the claimed sizes.
    WrongLength,
    /// The hashes do not lead to the claimed root.
    RootMismatch,
}

impl Tree {
    /// An empty tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// The tree that pushing `leaves` one by one would build.
    pub(crate) fn of(leaves: Vec<Digest>) -> Tree {
        let mut levels = Vec::new();
        let mut row = leaves;
        while !row.is_empty() {
            let above = shared(row.as_chunks::<2>().0, |[left, right]| node(left, right));
            levels.push(std::mem::replace(&mut row, above));
        }
        Tree { levels }
    }

    /// Number of leaves.
    pub fn len(&self) -> u64 {
        self.levels.first().map_or(0, |l| l.len() as u64)
    }

    /// Whether the tree has no leaves.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The leaf hash at `index`.
    pub fn leaf(&self, index: u64) -> Option<Digest> {
        self.levels
            .first()?
            .get(usize::try_from(index).ok()?)
            .copied()
    }

    /// Appends a leaf hash and returns its index. Amortised O(1).
    pub fn push(&mut self, leaf: Digest) -> u64 {
        let index = self.len();
        let mut carry = leaf;
        let mut level = 0;
        loop {
            if self.levels.len() == level {
                self.levels.push(Vec::new());
            }
            self.levels[level].push(carry);
            let row = &self.levels[level];
            if row.len() % 2 == 1 {
                break;
            }
            carry = node(&row[row.len() - 2], &row[row.len() - 1]);
            level += 1;
        }
        index
    }

    /// The root of the whole tree.
    pub fn root(&self) -> Digest {
        self.root_at(self.len())
            .expect("the current size is always in range")
    }

    /// The root the tree had when it held `size` leaves: `MTH(D[0:size])`.
    pub fn root_at(&self, size: u64) -> Option<Digest> {
        (size <= self.len()).then(|| self.mth(0, size))
    }

    /// The audit path for `index` in the tree of `size` leaves: `PATH(m, D[n])`.
    pub fn inclusion(&self, index: u64, size: u64) -> Result<Vec<Digest>, ProofError> {
        if index >= size || size > self.len() {
            return Err(ProofError::OutOfRange);
        }
        let mut path = Vec::new();
        self.path(index, 0, size, &mut path);
        Ok(path)
    }

    /// The consistency proof between sizes `old` and `new`: `PROOF(m, D[n])`.
    pub fn consistency(&self, old: u64, new: u64) -> Result<Vec<Digest>, ProofError> {
        if old > new || new > self.len() {
            return Err(ProofError::OutOfRange);
        }
        let mut proof = Vec::new();
        if old > 0 && old < new {
            self.subproof(old, 0, new, true, &mut proof);
        }
        Ok(proof)
    }

    fn mth(&self, start: u64, size: u64) -> Digest {
        if size == 0 {
            return empty();
        }
        if size.is_power_of_two() && start.is_multiple_of(size) {
            let level = size.trailing_zeros() as usize;
            return self.levels[level][usize::try_from(start / size).expect("index fits")];
        }
        let k = split(size);
        node(&self.mth(start, k), &self.mth(start + k, size - k))
    }

    fn path(&self, m: u64, start: u64, n: u64, out: &mut Vec<Digest>) {
        if n == 1 {
            return;
        }
        let k = split(n);
        if m < k {
            self.path(m, start, k, out);
            out.push(self.mth(start + k, n - k));
        } else {
            self.path(m - k, start + k, n - k, out);
            out.push(self.mth(start, k));
        }
    }

    fn subproof(&self, m: u64, start: u64, n: u64, whole: bool, out: &mut Vec<Digest>) {
        if m == n {
            if !whole {
                out.push(self.mth(start, n));
            }
            return;
        }
        let k = split(n);
        if m <= k {
            self.subproof(m, start, k, whole, out);
            out.push(self.mth(start + k, n - k));
        } else {
            self.subproof(m - k, start + k, n - k, false, out);
            out.push(self.mth(start, k));
        }
    }
}

/// Checks an audit path: RFC 9162 §2.1.3.2.
pub fn verify_inclusion(
    leaf: &Digest,
    index: u64,
    size: u64,
    path: &[Digest],
    root: &Digest,
) -> Result<(), ProofError> {
    if climb(leaf, index, size, path, node)? == *root {
        Ok(())
    } else {
        Err(ProofError::RootMismatch)
    }
}

/// The root an audit path leads to.
///
/// Written for any hash type and any way of joining two, so that the
/// proofs in `tree/proofs.rs` are about this very code, with the hash
/// function replaced by the one thing assumed of it.
fn climb<H: Copy>(
    leaf: &H,
    index: u64,
    size: u64,
    path: &[H],
    mut node: impl FnMut(&H, &H) -> H,
) -> Result<H, ProofError> {
    if index >= size {
        return Err(ProofError::OutOfRange);
    }
    let (mut f, mut s) = (index, size - 1);
    let mut r = *leaf;
    for p in path {
        if s == 0 {
            return Err(ProofError::WrongLength);
        }
        if f & 1 == 1 || f == s {
            r = node(p, &r);
            while f & 1 == 0 && f != 0 {
                f >>= 1;
                s >>= 1;
            }
        } else {
            r = node(&r, p);
        }
        f >>= 1;
        s >>= 1;
    }
    if s != 0 {
        return Err(ProofError::WrongLength);
    }
    Ok(r)
}

/// Checks that the tree of `new_size` leaves extends the tree of `old_size`
/// leaves without rewriting any of them: RFC 9162 §2.1.4.2.
pub fn verify_consistency(
    old_size: u64,
    old_root: &Digest,
    new_size: u64,
    new_root: &Digest,
    proof: &[Digest],
) -> Result<(), ProofError> {
    if old_size > new_size {
        return Err(ProofError::OutOfRange);
    }
    if old_size == new_size || old_size == 0 {
        if !proof.is_empty() {
            return Err(ProofError::WrongLength);
        }
        // Only the empty tree has size zero, and it has one root.
        let expected = if old_size == 0 { empty() } else { *new_root };
        return if *old_root == expected {
            Ok(())
        } else {
            Err(ProofError::RootMismatch)
        };
    }
    if extend(old_size, old_root, new_size, proof, node)? == (*old_root, *new_root) {
        Ok(())
    } else {
        Err(ProofError::RootMismatch)
    }
}

/// The two roots a consistency proof leads to, for `0 < old_size <
/// new_size`. Generic for the same reason as [`climb`].
fn extend<H: Copy>(
    old_size: u64,
    old_root: &H,
    new_size: u64,
    proof: &[H],
    mut node: impl FnMut(&H, &H) -> H,
) -> Result<(H, H), ProofError> {
    // A tree of 2ᵏ leaves is itself the first node of the path, and the
    // proof leaves it out because the verifier already has it.
    let (first, rest) = if old_size.is_power_of_two() {
        (old_root, proof)
    } else {
        proof.split_first().ok_or(ProofError::WrongLength)?
    };
    let (mut f, mut s) = (old_size - 1, new_size - 1);
    while f & 1 == 1 {
        f >>= 1;
        s >>= 1;
    }
    let (mut fr, mut sr) = (*first, *first);
    for c in rest {
        if s == 0 {
            return Err(ProofError::WrongLength);
        }
        if f & 1 == 1 || f == s {
            fr = node(c, &fr);
            sr = node(c, &sr);
            while f & 1 == 0 && f != 0 {
                f >>= 1;
                s >>= 1;
            }
        } else {
            sr = node(&sr, c);
        }
        f >>= 1;
        s >>= 1;
    }
    if s != 0 {
        return Err(ProofError::WrongLength);
    }
    Ok((fr, sr))
}

/// The hash of an interior node.
pub fn node(left: &Digest, right: &Digest) -> Digest {
    Domain::SealNode.hash_parts(&[&left.0, &right.0])
}

/// The root of an empty tree: `MTH({}) = HASH()`.
pub fn empty() -> Digest {
    Domain::SealNode.hash(&[])
}

/// The largest power of two strictly below `n` (for `n > 1`).
fn split(n: u64) -> u64 {
    1 << (n - 1).ilog2()
}

#[cfg(kani)]
mod proofs;
