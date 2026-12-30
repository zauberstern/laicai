//! Every fund worked out to the issuers behind it.

use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use std::thread;

use super::order::{Edges, Order, Place};
use super::{ONE, dense};
use crate::ring::Ring;

/// An instrument's leaves while they are worked out: slots and weights.
///
/// A weight is at most one billion, and half the memory is half the wait.
pub(crate) type Leaves = Vec<(u32, u32)>;

/// A share of a fund as [`Leaves`] keeps it.
pub(crate) fn small(share: u64) -> u32 {
    u32::try_from(share).expect("no more than all of it")
}

/// Does `aside` and `work`, on a thread each if `apart`.
pub(super) fn beside<T: Send>(
    apart: bool,
    aside: impl FnOnce() -> T + Send,
    work: impl FnOnce(),
) -> T {
    if !apart {
        work();
        return aside();
    }
    thread::scope(|scope| {
        let aside = scope.spawn(aside);
        work();
        aside.join().expect("it does not panic")
    })
}

/// Constituents a level needs before a second thread is worth starting.
pub(super) const SHARED: usize = 4096;

/// The flattening of every fund.
pub(super) struct Flatten<'a> {
    pub(super) edges: &'a Edges,
    /// Each fund's leaves, once its level is done.
    pub(super) flat: &'a [OnceLock<Leaves>],
    pub(super) order: &'a Order,
    pub(super) slots: usize,
    pub(super) unmapped: u32,
}

/// A total for every slot, and which of them are not zero: a bit for each
/// slot, and a bit for each word of those. Reading them back is in order
/// without a sort, and passes over what was not touched.
pub(crate) struct Sums<T> {
    pub(super) totals: Vec<T>,
    pub(super) touched: Vec<u64>,
    pub(super) words: Vec<u64>,
    pub(super) count: usize,
}

impl<T: Copy + Default + PartialEq + std::ops::AddAssign> Sums<T> {
    pub(crate) fn new(slots: usize) -> Sums<T> {
        let words = slots.div_ceil(64);
        Sums {
            totals: vec![T::default(); slots],
            touched: vec![0; words],
            words: vec![0; words.div_ceil(64)],
            count: 0,
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, slot: u32, by: T) {
        let slot = slot as usize;
        let total = &mut self.totals[slot];
        if *total == T::default() && by != T::default() {
            self.touched[slot / 64] |= 1 << (slot % 64);
            self.words[slot / 4096] |= 1 << (slot / 64 % 64);
            self.count += 1;
        }
        *total += by;
    }

    /// Hands over every total that is not zero, by slot, and forgets it.
    pub(crate) fn drain(&mut self, mut each: impl FnMut(u32, T)) {
        for (at, words) in self.words.iter_mut().enumerate() {
            for word in ones(std::mem::take(words)) {
                let word = at * 64 + word;
                for slot in ones(std::mem::take(&mut self.touched[word])) {
                    let slot = word * 64 + slot;
                    each(dense(slot), std::mem::take(&mut self.totals[slot]));
                }
            }
        }
        self.count = 0;
    }
}

/// Where `bits` has ones, from the lowest.
fn ones(mut bits: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let at = bits.trailing_zeros() as usize;
        (bits != 0).then(|| {
            bits &= bits - 1;
            at
        })
    })
}

/// What one thread adds up in.
pub(super) struct Scratch {
    pub(super) sums: Sums<u64>,
    pub(super) rest: Vec<(u64, usize)>,
}

impl Scratch {
    pub(super) fn new(slots: usize) -> Scratch {
        Scratch {
            sums: Sums::new(slots),
            rest: Vec::new(),
        }
    }
}

impl Flatten<'_> {
    /// Works every level out with `workers` threads.
    pub(super) fn run(&self, workers: usize) {
        let mut scratch = vec![Scratch::new(self.slots)];
        for level in &self.order.levels {
            // The first fund of a ring stands for all of it.
            let stands = |fund: &&u32| self.order.first(**fund) == **fund;
            let mut funds: Vec<u32> = level.iter().filter(stands).copied().collect();
            let size = |fund: &u32| self.edges.of(*fund).len();
            if workers == 1 || level.iter().map(size).sum::<usize>() < SHARED {
                for fund in funds {
                    self.one(fund, &mut scratch[0]);
                }
                continue;
            }
            // The largest first, so that nobody begins one as the others
            // finish.
            funds.sort_unstable_by_key(|fund| std::cmp::Reverse(size(fund)));
            scratch.resize_with(workers, || Scratch::new(self.slots));
            let next = AtomicUsize::new(0);
            thread::scope(|scope| {
                for scratch in &mut scratch {
                    let (next, funds) = (&next, &funds);
                    scope.spawn(move || {
                        while let Some(fund) = funds.get(next.fetch_add(1, Ordering::Relaxed)) {
                            self.one(*fund, scratch);
                        }
                    });
                }
            });
        }
    }

    /// Adds up what `fund` holds outside its ring, if it is in one, at scale
    /// 10^18: its weights and a child's each come to 10^9, so all of it is
    /// exact. What it holds inside goes to `within`.
    pub(super) fn add_up(&self, fund: u32, sums: &mut Sums<u64>, mut within: impl FnMut(u32, u64)) {
        let mut left_out = ONE;
        for (part, weight) in self.edges.of(fund) {
            left_out -= weight;
            match part.place() {
                Place::Issuer(slot) => sums.add(slot, weight * ONE),
                Place::Fund(child) if self.order.together(fund, child) => within(child, *weight),
                Place::Fund(child) => {
                    let leaves = self.flat[child as usize].get();
                    for (slot, share) in leaves.expect("a level below") {
                        sums.add(*slot, weight * u64::from(*share));
                    }
                }
            }
        }
        sums.add(self.unmapped, left_out * ONE);
    }

    /// The leaves of a fund that holds no other fund and lists each issuer
    /// once, in order: what it holds, and what it leaves out. Most do.
    pub(super) fn as_it_stands(&self, fund: u32) -> Option<Leaves> {
        if self.edges.funds_in(fund).next().is_some() {
            return None;
        }
        let parts = self.edges.of(fund);
        let mut leaves: Leaves = Vec::with_capacity(parts.len() + 1);
        let mut left_out = ONE;
        let mut next = 0;
        for (part, weight) in parts {
            let Place::Issuer(slot) = part.place() else {
                return None;
            };
            if slot < next || slot == self.unmapped {
                return None;
            }
            next = slot + 1;
            left_out -= weight;
            leaves.push((slot, small(*weight)));
        }
        if left_out != 0 {
            leaves.push((self.unmapped, small(left_out)));
        }
        Some(leaves)
    }

    /// Flattens one fund whose constituents are flat, or the ring it is the
    /// first of.
    pub(super) fn one(&self, fund: u32, scratch: &mut Scratch) {
        if let Some(ring) = self.order.ring(fund) {
            return self.together(ring, scratch);
        }
        if let Some(leaves) = self.as_it_stands(fund) {
            self.flat[fund as usize].set(leaves).expect("once each");
            return;
        }
        let Scratch { sums, rest } = scratch;
        self.add_up(fund, sums, |_, _| ());
        // Back to 10^9 by the largest remainder, as `money::allocate` does.
        let mut left = ONE;
        let mut leaves: Leaves = Vec::with_capacity(sums.count);
        sums.drain(|slot, exact| {
            let share = exact / ONE;
            left -= share;
            rest.push((exact % ONE, leaves.len()));
            leaves.push((slot, small(share)));
        });
        let left = usize::try_from(left).expect("less than one for each leaf");
        if left > 0 {
            // Which have the largest matters, and not in what order.
            let largest = |a: &(u64, usize), b: &(u64, usize)| b.0.cmp(&a.0).then(a.1.cmp(&b.1));
            rest.select_nth_unstable_by(left - 1, largest);
            for (_, at) in &rest[..left] {
                leaves[*at].1 += 1;
            }
        }
        rest.clear();
        leaves.retain(|(_, share)| *share != 0);
        self.flat[fund as usize].set(leaves).expect("once each");
    }

    /// Flattens funds that hold each other.
    pub(super) fn together(&self, funds: &[u32], scratch: &mut Scratch) {
        let mut inside = vec![0; funds.len() * funds.len()];
        let mut outside = Vec::with_capacity(funds.len());
        for (fund, row) in funds.iter().zip(inside.chunks_mut(funds.len())) {
            self.add_up(*fund, &mut scratch.sums, |child, weight| {
                row[funds.binary_search(&child).expect("of the ring")] += weight;
            });
            let mut held = Vec::new();
            scratch.sums.drain(|slot, exact| held.push((slot, exact)));
            outside.push(held);
        }
        let solved = Ring::new(inside, outside).solve(&mut Sums::new(self.slots));
        for (fund, leaves) in funds.iter().zip(solved) {
            self.flat[*fund as usize].set(leaves).expect("once each");
        }
    }
}
