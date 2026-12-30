//! # laicai-seal
//!
//! Everything laicai tells an agent, it also writes down where it cannot be
//! quietly changed. This crate is that place.
//!
//! - [`tree`] is the Merkle tree of RFC 9162, with inclusion and consistency
//!   proofs, hashed with domain-separated BLAKE3.
//! - [`head`] signs the tree's state with ed25519.
//! - [`fresh`] commits, with every head, to which entry is the latest for each
//!   key, so a receipt also proves its payload was not stale.
//! - [`log`] ties those together and issues [`Receipt`]s that anyone holding
//!   the notary's public key can check offline.
//! - [`total`] is a signed sum of what several parties have, in which each can
//!   check its own part.
//! - [`archive`] is the on-disk form an auditor replays.
//! - [`witness`] lets a second party countersign heads, so the notary cannot
//!   show different histories to different people.
//! - [`claims`] checks the numbers in an agent's prose against facts that
//!   came with receipts.
//!
//! The log does not decide what is true. It makes lying expensive to hide.

pub mod archive;
pub mod claims;
pub mod fresh;
pub mod head;
pub mod log;
pub mod total;
pub mod tree;
pub mod witness;

pub use head::{Notary, SignedHead, TreeHead};
pub use log::{Log, Receipt, ReceiptError};
pub use tree::{ProofError, Tree};
pub use witness::{Cosignature, Evidence, Witness};

/// Work items one thread is through with sooner than a second could start.
const ALONE: usize = 4096;

/// How many threads are worth starting for `items` pieces of work, of which
/// one thread should have at least `least`.
fn hands(items: usize, least: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    cores.min(items / least).max(1)
}

/// `f` of every one of `items`, in order, worked out on every core.
fn shared<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let hands = hands(items.len(), ALONE);
    if hands == 1 {
        return items.iter().map(f).collect();
    }
    let f = &f;
    std::thread::scope(|scope| {
        let parts: Vec<_> = items
            .chunks(items.len().div_ceil(hands))
            .map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<U>>()))
            .collect();
        let mut all = Vec::with_capacity(items.len());
        for part in parts {
            all.extend(part.join().expect("hashing does not panic"));
        }
        all
    })
}
