//! Everything laicai tells an agent, written down where it cannot be quietly
//! changed.
//!
//! - [`tree`], [`head`], [`fresh`]: a Merkle tree, its signed state, and
//!   which entry is the latest for each key.
//! - [`log`] ties them together and issues [`Receipt`]s that anyone with the
//!   notary's public key can check offline.
//! - [`together`]: one proof for all that was said about one key.
//! - [`archive`]: the log on disk, for an auditor to replay.
//! - [`witness`]: a second party who countersigns heads.
//! - [`total`]: a signed sum in which each party can check its own part.
//! - [`claims`]: the numbers in an agent's prose, checked against the log.

pub mod archive;
pub mod claims;
pub mod fresh;
pub mod head;
pub mod log;
pub mod together;
pub mod total;
pub mod tree;
pub mod witness;

pub use head::{Notary, SignedHead, TreeHead};
pub use log::{Log, Receipt, ReceiptError};
pub use tree::{ProofError, Tree};
pub use witness::{Cosignature, Evidence, Witness};

use laicai_core::share::{cores, shared};

/// Work items one thread is through with sooner than a second could start.
const ALONE: usize = 4096;

/// How many threads are worth starting for `items` pieces of work, of which
/// one thread should have at least `least`.
fn hands(items: usize, least: usize) -> usize {
    cores().min(items / least).max(1)
}

/// `f` of every one of `items`, in order, worked out on every core.
fn on_every_core<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let hands = hands(items.len(), ALONE);
    if hands == 1 {
        return items.iter().map(f).collect();
    }
    let parts = items.chunks(items.len().div_ceil(hands)).collect();
    let some = |part: &[T]| part.iter().map(&f).collect::<Vec<U>>();
    shared(parts, hands, some).into_iter().flatten().collect()
}
