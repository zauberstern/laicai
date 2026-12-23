//! Machine-checked proofs about the two verifiers, run by `cargo kani`.
//!
//! A receipt is only as good as the code that says yes to it. Tests show
//! that honest proofs pass and that the forgeries somebody thought of
//! fail. These show that *no* forgery passes: Kani hands the verifier
//! every hash an attacker could put in every place of the path, and a
//! solver looks for an assignment that breaks the claim.
//!
//! BLAKE3 itself is out of a solver's reach, so it is replaced by what is
//! assumed of it: the same pair always joins to the same hash, and two
//! different pairs never do. That is [`Hash`], and it is the whole of the
//! assumption. The verifiers are the ones in `tree.rs`, not a copy.
//!
//! The bound is the size of the tree, [`LEAVES`]. Within it every size,
//! every place and every path length is tried, and nothing is sampled.

use super::{climb, extend, split};

/// Trees of up to this many leaves are covered.
const LEAVES: usize = 8;
/// The longest path tried: one more than any honest one needs.
const PATH: usize = 5;

/// How many pairs one proof joins at most.
const JOINS: usize = 24;

/// A hash without collisions, invented as it goes: a pair not seen before
/// gets any value no other pair has.
struct Hash {
    seen: [[u8; 3]; JOINS],
    len: usize,
}

impl Hash {
    fn new() -> Self {
        Hash {
            seen: [[0; 3]; JOINS],
            len: 0,
        }
    }

    fn join(&mut self, left: u8, right: u8) -> u8 {
        let out: u8 = kani::any();
        for i in 0..self.len {
            let [l, r, o] = self.seen[i];
            kani::assume((l == left && r == right) == (o == out));
        }
        self.seen[self.len] = [left, right, out];
        self.len += 1;
        out
    }

    /// `MTH`, as the RFC defines it, over `leaves`.
    fn root(&mut self, leaves: &[u8]) -> u8 {
        if leaves.len() == 1 {
            return leaves[0];
        }
        let k = usize::try_from(split(leaves.len() as u64)).unwrap();
        let left = self.root(&leaves[..k]);
        let right = self.root(&leaves[k..]);
        self.join(left, right)
    }
}

/// The one length of path a verifier does not turn away. What the hashes
/// are cannot matter to that: the verifier is written for a type it can
/// only copy and join, so it has no way to look at one.
fn only_length(accepts: impl Fn(usize) -> bool) -> usize {
    let mut found = None;
    for len in 0..=PATH {
        if accepts(len) {
            assert!(found.is_none());
            found = Some(len);
        }
    }
    found.unwrap()
}

/// If the verifier accepts a leaf at a place in a tree, that leaf is what
/// stands there. Nobody can prove an answer the log does not hold.
fn inclusion_is_sound(size: usize) {
    let leaves: [u8; LEAVES] = kani::any();
    for index in 0..size {
        let (at, of) = (index as u64, size as u64);
        let len = only_length(|len| climb(&(), at, of, &[(); PATH][..len], |(), ()| ()).is_ok());
        let mut hash = Hash::new();
        let root = hash.root(&leaves[..size]);
        let claimed: u8 = kani::any();
        let path: [u8; PATH] = kani::any();
        let reached = climb(&claimed, at, of, &path[..len], |l, r| hash.join(*l, *r));
        if reached == Ok(root) {
            assert!(claimed == leaves[index]);
        }
    }
}

/// If the verifier accepts that a tree of `new` leaves extends an older
/// root, that root is the root of its first `old` leaves. Nobody can
/// rewrite the past and prove they did not.
fn consistency_is_sound(new: usize) {
    let leaves: [u8; LEAVES] = kani::any();
    for old in 1..new {
        let (from, to) = (old as u64, new as u64);
        let len = only_length(|len| extend(from, &(), to, &[(); PATH][..len], |(), ()| ()).is_ok());
        let mut hash = Hash::new();
        let new_root = hash.root(&leaves[..new]);
        let honest = hash.root(&leaves[..old]);
        let claimed: u8 = kani::any();
        let proof: [u8; PATH] = kani::any();
        let reached = extend(from, &claimed, to, &proof[..len], |l, r| hash.join(*l, *r));
        if reached == Ok((claimed, new_root)) {
            assert!(claimed == honest);
        }
    }
}

macro_rules! for_each_size {
    ($($size:literal: $inclusion:ident $(, $consistency:ident)?;)*) => {$(
        #[kani::proof]
        #[kani::unwind(25)]
        fn $inclusion() {
            inclusion_is_sound($size);
        }
        $(
            #[kani::proof]
            #[kani::unwind(25)]
            fn $consistency() {
                consistency_is_sound($size);
            }
        )?
    )*};
}

for_each_size! {
    1: inclusion_is_sound_for_1;
    2: inclusion_is_sound_for_2, consistency_is_sound_for_2;
    3: inclusion_is_sound_for_3, consistency_is_sound_for_3;
    4: inclusion_is_sound_for_4, consistency_is_sound_for_4;
    5: inclusion_is_sound_for_5, consistency_is_sound_for_5;
    6: inclusion_is_sound_for_6, consistency_is_sound_for_6;
    7: inclusion_is_sound_for_7, consistency_is_sound_for_7;
    8: inclusion_is_sound_for_8, consistency_is_sound_for_8;
}

/// An honest path is accepted: the proofs above are not true merely
/// because the verifier turns everybody away.
#[kani::proof]
#[kani::unwind(25)]
fn an_honest_path_is_accepted() {
    let leaves: [u8; 3] = kani::any();
    let mut hash = Hash::new();
    let pair = hash.join(leaves[0], leaves[1]);
    let root = hash.join(pair, leaves[2]);
    let to = |leaf: u8, index, path: &[u8], hash: &mut Hash| {
        climb(&leaf, index, 3, path, |l, r| hash.join(*l, *r))
    };
    assert!(to(leaves[0], 0, &[leaves[1], leaves[2]], &mut hash) == Ok(root));
    assert!(to(leaves[1], 1, &[leaves[0], leaves[2]], &mut hash) == Ok(root));
    assert!(to(leaves[2], 2, &[pair], &mut hash) == Ok(root));
    let grown = extend(2, &pair, 3, &[leaves[2]], |l, r| hash.join(*l, *r));
    assert!(grown == Ok((pair, root)));
}

/// No index or size, out of all there are, makes a verifier panic,
/// overflow or run on.
#[kani::proof]
#[kani::unwind(66)]
fn following_a_path_never_panics() {
    let path: [u8; 2] = kani::any();
    let _ = climb(&0u8, kani::any(), kani::any(), &path, |l, r| l ^ r);
}

/// The same for the consistency verifier.
#[kani::proof]
#[kani::unwind(66)]
fn following_a_consistency_proof_never_panics() {
    let proof: [u8; 2] = kani::any();
    let (old, new): (u64, u64) = (kani::any(), kani::any());
    kani::assume(0 < old && old < new);
    let _ = extend(old, &0u8, new, &proof, |l, r| l ^ r);
}
