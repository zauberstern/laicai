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
use crate::{ALONE, hands};

/// Bits in a key.
const BITS: u16 = 256;

/// `key → latest leaf index`, with a root that commits to all of it.
#[derive(Clone, Debug, Default)]
pub struct Freshness {
    /// Leaves and forks, in the order they were made; none is ever removed.
    /// There is a leaf for every question ever asked and for everything that
    /// ever happened, so they are kept small: a leaf's hash is worked out
    /// when it is wanted, which is once for each path that ends beside it.
    leaves: Vec<Leaf>,
    forks: Vec<Fork>,
    root: Option<At>,
}

#[derive(Clone, Copy, Debug)]
struct Leaf {
    key: Digest,
    index: u64,
}

/// The keys below agree on every bit before `bit` and part there.
#[derive(Clone, Copy, Debug)]
struct Fork {
    hash: Digest,
    sides: [At; 2],
    bit: u8,
}

/// The place of a leaf or, with the highest bit set, of a fork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct At(u32);

enum Node {
    Leaf(usize),
    Fork(usize),
}

impl At {
    const FORK: u32 = 1 << 31;

    fn new(place: usize, kind: u32) -> At {
        let place = u32::try_from(place).ok().filter(|p| *p < At::FORK);
        At(place.expect("a log of two thousand million questions is out of memory") | kind)
    }

    fn leaf(place: usize) -> At {
        At::new(place, 0)
    }

    fn fork(place: usize) -> At {
        At::new(place, At::FORK)
    }

    fn node(self) -> Node {
        let place = (self.0 & !At::FORK) as usize;
        if self.0 & At::FORK == 0 {
            Node::Leaf(place)
        } else {
            Node::Fork(place)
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
        let leaves: Vec<Leaf> = entries
            .into_iter()
            .map(|(key, index)| Leaf { key, index })
            .collect();
        let unmade = Fork {
            hash: Digest::ZERO,
            sides: [At(0); 2],
            bit: 0,
        };
        let mut forks = vec![unmade; leaves.len().saturating_sub(1)];
        let root = (!leaves.is_empty()).then(|| fork_over(&leaves, &mut forks, 0, hands).0);
        Freshness {
            leaves,
            forks,
            root,
        }
    }

    /// Records that `index` is now the latest entry for `key`. Returns how
    /// many nodes had to be hashed for it, which is the whole cost.
    pub fn bump(&mut self, key: Digest, index: u64) -> usize {
        let leaf = Leaf { key, index };
        let Some(root) = self.root else {
            self.leaves.push(leaf);
            self.root = Some(At::leaf(0));
            return 1;
        };
        let (mut path, nearest) = self.walk(root, &key, BITS);
        let Node::Leaf(nearest) = nearest.node() else {
            unreachable!("a walk over every bit ends at a leaf");
        };
        if let Some(bit) = first_difference(&key, &self.leaves[nearest].key) {
            // The key is new. Its fork goes above everything that parts on
            // a later bit than it does.
            let (above, displaced) = self.walk(root, &key, u16::from(bit));
            path = above;
            let mut sides = [displaced; 2];
            sides[side(&key, bit)] = At::leaf(self.leaves.len());
            self.leaves.push(leaf);
            let made = self.forks.len();
            self.forks.push(Fork {
                hash: Digest::ZERO,
                sides,
                bit,
            });
            match path.last() {
                None => self.root = Some(At::fork(made)),
                Some(&parent) => {
                    let Fork { bit, sides, .. } = &mut self.forks[parent];
                    sides[side(&key, *bit)] = At::fork(made);
                }
            }
            path.push(made);
        } else {
            self.leaves[nearest] = leaf;
        }
        // From the leaf up, each fork needs the one side that changed, which
        // was just worked out, and the other as it was.
        let mut hash = entry(&key, index);
        for &at in path.iter().rev() {
            let Fork { bit, sides, .. } = self.forks[at];
            let mine = side(&key, bit);
            let other = self.hash(sides[1 - mine]);
            let [zero, one] = if mine == 0 {
                [&hash, &other]
            } else {
                [&other, &hash]
            };
            hash = fork(bit, zero, one);
            self.forks[at].hash = hash;
        }
        1 + path.len()
    }

    /// The latest index for `key`.
    pub fn latest(&self, key: &Digest) -> Option<u64> {
        match self.walk(self.root?, key, BITS).1.node() {
            Node::Leaf(at) if self.leaves[at].key == *key => Some(self.leaves[at].index),
            _ => None,
        }
    }

    /// The root over the current map.
    pub fn root(&self) -> Digest {
        self.root.map_or_else(tree::empty, |root| self.hash(root))
    }

    /// Proves `key`'s current entry against [`Freshness::root`].
    pub fn prove(&self, key: &Digest) -> Option<FreshProof> {
        self.latest(key)?;
        let (forks, _) = self.walk(self.root?, key, BITS);
        let path = forks
            .iter()
            .rev()
            .map(|&at| {
                let Fork { bit, sides, .. } = self.forks[at];
                (bit, self.hash(sides[1 - side(key, bit)]))
            })
            .collect();
        Some(FreshProof { path })
    }

    /// The root as the first format had it: a Merkle tree over the entries
    /// in key order. It costs a pass over the whole map.
    pub fn listed_root(&self) -> Digest {
        let mut listed = Tree::new();
        let mut ahead: Vec<At> = self.root.into_iter().collect();
        while let Some(at) = ahead.pop() {
            match at.node() {
                Node::Leaf(_) => {
                    listed.push(self.hash(at));
                }
                Node::Fork(at) => {
                    let [zero, one] = self.forks[at].sides;
                    ahead.extend([one, zero]);
                }
            }
        }
        listed.root()
    }

    fn hash(&self, at: At) -> Digest {
        match at.node() {
            Node::Leaf(at) => entry(&self.leaves[at].key, self.leaves[at].index),
            Node::Fork(at) => self.forks[at].hash,
        }
    }

    /// Follows `key` down from `at` through the forks that part before
    /// `until`. Returns those forks and the node after them.
    fn walk(&self, mut at: At, key: &Digest, until: u16) -> (Vec<usize>, At) {
        let mut forks = Vec::new();
        while let Node::Fork(place) = at.node()
            && let Fork { bit, sides, .. } = &self.forks[place]
            && u16::from(*bit) < until
        {
            forks.push(place);
            at = sides[side(key, *bit)];
        }
        (forks, at)
    }
}

/// Makes the forks over `leaves`, which are in key order, and returns where
/// the uppermost is and its hash. `first` is the place of the first of them
/// among all the map's leaves, and so also of their forks: a trie has a fork
/// between any two neighbours, the one where they part.
fn fork_over(leaves: &[Leaf], forks: &mut [Fork], first: usize, hands: usize) -> (At, Digest) {
    let (Leaf { key, index }, last) = (&leaves[0], &leaves[leaves.len() - 1]);
    let Some(bit) = first_difference(key, &last.key) else {
        return (At::leaf(first), entry(key, *index));
    };
    let zeros = leaves.partition_point(|leaf| side(&leaf.key, bit) == 0);
    let (left, right) = leaves.split_at(zeros);
    let (before, rest) = forks.split_at_mut(zeros - 1);
    let (here, after) = rest.split_first_mut().expect("one fork fewer than leaves");
    let half = hands / 2;
    let mut one = || fork_over(right, after, first + zeros, hands - half);
    let (zero, one) = if half == 0 {
        (fork_over(left, before, first, 1), one())
    } else {
        std::thread::scope(|scope| {
            let one = scope.spawn(one);
            let zero = fork_over(left, before, first, half);
            (zero, one.join().expect("hashing does not panic"))
        })
    };
    let hash = fork(bit, &zero.1, &one.1);
    *here = Fork {
        hash,
        sides: [zero.0, one.0],
        bit,
    };
    (At::fork(first + zeros - 1), hash)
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
