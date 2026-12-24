//! The freshness map: for every key, which log entry is the latest.
//!
//! An inclusion proof says "this entry was logged". It does not say "and
//! nothing newer was logged for the same thing since", which is exactly what
//! an agent quoting a position needs to know. Following `GlassDB` (Yue et
//! al., VLDB 2023), each tree head also commits to a map of `key → latest
//! index`; a receipt carries a proof into that map too, so a stale quote is
//! caught by a verifier that never sees the log.
//!
//! The map is a binary trie over the bits of the key, with every run of
//! bits that decides nothing left out (Morrison's PATRICIA, 1968, with a
//! hash at each fork). Keys are digests, so the trie is as deep as the
//! logarithm of its size, whatever the questions were. A new question
//! touches one path from leaf to root, and the hundred-thousandth costs
//! about what the hundredth did.
//!
//! The first format of the map was a Merkle tree over the sorted list of
//! its entries. A key inserted in the middle of a list moves everything
//! after it, so every new question rehashed the whole of it, and one agent
//! asking many could slow all the others. [`Freshness::listed_root`] still
//! computes that root, for auditing archives written then.

use laicai_core::{Digest, Domain};

use crate::tree::{self, ProofError, Tree};
use crate::{ALONE, hands, shared};

/// Bits in a key.
const BITS: u16 = 256;

/// `key → latest leaf index`, with a root that commits to all of it.
#[derive(Clone, Debug, Default)]
pub struct Freshness {
    /// Leaves and forks, in the order they were made; none is ever removed.
    nodes: Vec<Node>,
    root: Option<usize>,
}

#[derive(Clone, Debug)]
enum Node {
    Leaf {
        key: Digest,
        index: u64,
        hash: Digest,
    },
    /// The keys below agree on every bit before `bit` and part there.
    Fork {
        bit: u8,
        sides: [usize; 2],
        hash: Digest,
    },
}

impl Node {
    fn hash(&self) -> Digest {
        match self {
            Node::Leaf { hash, .. } | Node::Fork { hash, .. } => *hash,
        }
    }
}

/// A proof that `key → index` is an entry of the committed map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshProof {
    /// From the leaf up: the bit each fork parts on, and the hash of the
    /// side not taken.
    pub path: Vec<(u8, Digest)>,
}

impl FreshProof {
    /// Checks that the map under `root` says `index` is the latest entry
    /// for `key`.
    ///
    /// # Errors
    ///
    /// The path is not one a trie could have, or leads elsewhere.
    pub fn verify(&self, key: &Digest, index: u64, root: &Digest) -> Result<(), ProofError> {
        let mut below = BITS;
        let mut hash = entry(key, index);
        for (bit, other) in &self.path {
            // Forks part on earlier bits the nearer they are to the root.
            if u16::from(*bit) >= below {
                return Err(ProofError::OutOfRange);
            }
            below = u16::from(*bit);
            hash = if side(key, *bit) == 0 {
                fork(*bit, &hash, other)
            } else {
                fork(*bit, other, &hash)
            };
        }
        if hash == *root {
            Ok(())
        } else {
            Err(ProofError::RootMismatch)
        }
    }
}

impl Freshness {
    /// The map that bumping each of `keys` in turn would build, the first
    /// being entry 0.
    pub(crate) fn of(keys: &[Digest]) -> Freshness {
        let mut entries: Vec<(Digest, u64)> = keys.iter().copied().zip(0..).collect();
        let hands = hands(entries.len(), ALONE);
        std::thread::scope(|scope| {
            for part in entries.chunks_mut(keys.len().div_ceil(hands).max(1)) {
                scope.spawn(|| part.sort_unstable());
            }
        });
        // The stable sort finds the sorted stretches and merges them.
        entries.sort();
        entries.dedup_by(|later, kept| {
            let same = later.0 == kept.0;
            if same {
                kept.1 = later.1;
            }
            same
        });
        let mut nodes = shared(&entries, |(key, index)| Node::Leaf {
            key: *key,
            index: *index,
            hash: entry(key, *index),
        });
        let leaves = nodes.len();
        let unmade = Node::Fork {
            bit: 0,
            sides: [0; 2],
            hash: Digest::ZERO,
        };
        nodes.resize(leaves + leaves.saturating_sub(1), unmade);
        let (done, forks) = nodes.split_at_mut(leaves);
        let root = (leaves > 0).then(|| fork_over(done, forks, 0, leaves, hands).0);
        Freshness { nodes, root }
    }

    /// Records that `index` is now the latest entry for `key`. Returns how
    /// many nodes had to be hashed for it, which is the whole cost.
    pub fn bump(&mut self, key: Digest, index: u64) -> usize {
        let leaf = Node::Leaf {
            key,
            index,
            hash: entry(&key, index),
        };
        let Some(root) = self.root else {
            self.root = Some(self.add(leaf));
            return 1;
        };
        let (mut path, nearest) = self.walk(root, &key, BITS);
        let Node::Leaf { key: other, .. } = &self.nodes[nearest] else {
            unreachable!("a walk over every bit ends at a leaf");
        };
        if let Some(bit) = first_difference(&key, other) {
            // The key is new. Its fork goes above everything that parts on
            // a later bit than it does.
            let (above, displaced) = self.walk(root, &key, u16::from(bit));
            path = above;
            let added = self.add(leaf);
            let mut sides = [displaced; 2];
            sides[side(&key, bit)] = added;
            let made = self.add(Node::Fork {
                bit,
                sides,
                hash: Digest::ZERO,
            });
            match path.last() {
                None => self.root = Some(made),
                Some(&parent) => {
                    if let Node::Fork { bit, sides, .. } = &mut self.nodes[parent] {
                        sides[side(&key, *bit)] = made;
                    }
                }
            }
            path.push(made);
        } else {
            self.nodes[nearest] = leaf;
        }
        for &at in path.iter().rev() {
            self.rehash(at);
        }
        1 + path.len()
    }

    /// The latest index for `key`.
    pub fn latest(&self, key: &Digest) -> Option<u64> {
        let (_, at) = self.walk(self.root?, key, BITS);
        match &self.nodes[at] {
            Node::Leaf { key: k, index, .. } if k == key => Some(*index),
            _ => None,
        }
    }

    /// The root over the current map.
    pub fn root(&self) -> Digest {
        self.root
            .map_or_else(tree::empty, |root| self.nodes[root].hash())
    }

    /// Proves `key`'s current entry against [`Freshness::root`].
    pub fn prove(&self, key: &Digest) -> Option<FreshProof> {
        self.latest(key)?;
        let (forks, _) = self.walk(self.root?, key, BITS);
        let path = forks
            .iter()
            .rev()
            .filter_map(|&at| match &self.nodes[at] {
                Node::Fork { bit, sides, .. } => {
                    let other = sides[1 - side(key, *bit)];
                    Some((*bit, self.nodes[other].hash()))
                }
                Node::Leaf { .. } => None,
            })
            .collect();
        Some(FreshProof { path })
    }

    /// The root as the first format had it: a Merkle tree over the entries
    /// in key order. It costs a pass over the whole map.
    pub fn listed_root(&self) -> Digest {
        let mut listed = Tree::new();
        let mut ahead: Vec<usize> = self.root.into_iter().collect();
        while let Some(at) = ahead.pop() {
            match &self.nodes[at] {
                Node::Leaf { hash, .. } => {
                    listed.push(*hash);
                }
                Node::Fork { sides, .. } => ahead.extend([sides[1], sides[0]]),
            }
        }
        listed.root()
    }

    fn add(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Follows `key` down from `at` through the forks that part before
    /// `until`. Returns those forks and the node after them.
    fn walk(&self, mut at: usize, key: &Digest, until: u16) -> (Vec<usize>, usize) {
        let mut forks = Vec::new();
        while let Node::Fork { bit, sides, .. } = &self.nodes[at]
            && u16::from(*bit) < until
        {
            forks.push(at);
            at = sides[side(key, *bit)];
        }
        (forks, at)
    }

    fn rehash(&mut self, at: usize) {
        if let Node::Fork { bit, sides, .. } = self.nodes[at] {
            let now = fork(
                bit,
                &self.nodes[sides[0]].hash(),
                &self.nodes[sides[1]].hash(),
            );
            if let Node::Fork { hash, .. } = &mut self.nodes[at] {
                *hash = now;
            }
        }
    }
}

/// Makes the forks over `leaves`, which are in key order, and returns where
/// the uppermost is and its hash. `first` is the place of the first of them
/// among all the map's leaves, of which there are `all`, and so also of
/// their forks: a trie has a fork between any two neighbours, the one where
/// they part.
fn fork_over(
    leaves: &[Node],
    forks: &mut [Node],
    first: usize,
    all: usize,
    hands: usize,
) -> (usize, Digest) {
    let key = |at: usize| match &leaves[at] {
        Node::Leaf { key, .. } => key,
        Node::Fork { .. } => unreachable!("only leaves are handed in"),
    };
    let Some(bit) = first_difference(key(0), key(leaves.len() - 1)) else {
        return (first, leaves[0].hash());
    };
    let zeros = leaves.partition_point(|leaf| match leaf {
        Node::Leaf { key, .. } => side(key, bit) == 0,
        Node::Fork { .. } => false,
    });
    let (left, right) = leaves.split_at(zeros);
    let (before, rest) = forks.split_at_mut(zeros - 1);
    let (here, after) = rest.split_first_mut().expect("one fork fewer than leaves");
    let half = hands / 2;
    let mut one = || fork_over(right, after, first + zeros, all, hands - half);
    let (zero, one) = if half == 0 {
        (fork_over(left, before, first, all, 1), one())
    } else {
        std::thread::scope(|scope| {
            let one = scope.spawn(one);
            let zero = fork_over(left, before, first, all, half);
            (zero, one.join().expect("hashing does not panic"))
        })
    };
    let hash = fork(bit, &zero.1, &one.1);
    *here = Node::Fork {
        bit,
        sides: [zero.0, one.0],
        hash,
    };
    (all + first + zeros - 1, hash)
}

/// Which way `key` goes at `bit`, counting from its most significant.
fn side(key: &Digest, bit: u8) -> usize {
    usize::from(key.0[usize::from(bit / 8)] >> (7 - bit % 8) & 1)
}

fn first_difference(a: &Digest, b: &Digest) -> Option<u8> {
    let (byte, differ) = (0u8..)
        .zip(a.0.iter().zip(&b.0))
        .map(|(at, (a, b))| (at, a ^ b))
        .find(|(_, differ)| *differ != 0)?;
    let within = u8::try_from(differ.leading_zeros()).expect("a byte has eight bits");
    Some(byte * 8 + within)
}

/// The hash of a fork: which bit it parts on, and its two sides.
fn fork(bit: u8, zero: &Digest, one: &Digest) -> Digest {
    Domain::SealFreshNode.hash_parts(&[&[bit], &zero.0, &one.0])
}

/// The leaf hash of one map entry.
pub fn entry(key: &Digest, index: u64) -> Digest {
    Domain::SealFresh.hash_parts(&[&key.0, &index.to_le_bytes()])
}
