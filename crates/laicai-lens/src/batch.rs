//! Look-through for many portfolios at once, in vector instructions.
//!
//! The one-portfolio kernel in [`Graph::accumulate`] walks a holding's leaves
//! and scatters `value × weight` into an accumulator: one 128-bit multiply
//! and one random write per leaf. That is hard to vectorise, because no
//! mainstream vector unit multiplies 64-bit integers into 128, and a scatter
//! defeats the rest.
//!
//! Turning the problem on its side removes both obstacles. Put the same
//! holding of many portfolios next to each other in memory. Then one leaf
//! of one instrument is the same weight applied to a whole row of values,
//! landing in a whole row of sums: `acc[k] += x[k] * w`, the textbook
//! [axpy](https://en.wikipedia.org/wiki/Basic_Linear_Algebra_Subprograms#Level_1).
//! To keep each multiply within what NEON (`umull`) and AVX2 (`vpmuludq`)
//! do natively, 32 bits in and 64 out, a value is split into two limbs:
//!
//! ```text
//! value = hi · 2²⁴ + lo        0 ≤ lo < 2²⁴,   |hi| ≤ 2²³
//! ```
//!
//! A weight is at most 10⁹ < 2³⁰ and one instrument's weights sum to 10⁹,
//! so one row adds less than 2⁵⁴ to any sum. The sums are 64-bit, so they
//! are folded into exact 128-bit totals every `FOLD_EVERY` rows, long
//! before they could overflow. Nothing is rounded and nothing is
//! approximated: a property test holds the result equal to the scalar
//! kernel's, to the unit.
//!
//! There is no `unsafe` and no intrinsic here. The loops are written so
//! that LLVM's vectoriser has nothing left to prove.
//!
//! When to use it: when portfolios share instruments (model portfolios, a
//! house view applied to thousands of clients) so the rows are dense. How
//! much it buys depends on the machine. Where the scalar 64 × 64 → 128
//! multiplier is already fast, as on Apple silicon, the gain is modest;
//! `docs/BENCHMARKS.md` has the measurements. For portfolios with little
//! in common, [`many`](crate::many) is the better tool.

use laicai_core::InstrumentId;

use crate::graph::Graph;

/// Bits in the low limb.
const LIMB: u32 = 24;

/// Values must be smaller than this in magnitude to be split into two
/// limbs: 2⁴⁷ minor units, about 1.4 trillion of a two-decimal currency in
/// a single holding. Anything larger belongs in the scalar kernel.
pub const MAX_VALUE: i128 = 1 << 47;

/// Rows between folds. Each row adds less than 2⁵⁴ to a low sum and at most
/// 2⁵³ in magnitude to a high sum, so 256 rows stay under 2⁶².
const FOLD_EVERY: usize = 256;

/// Portfolios computed together, so the sums being written stay in cache
/// however many portfolios there are. Measured: 16 beats 8 and 64.
const TILE: usize = 16;

/// A holding too large for the batch kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Holdings of many portfolios, stored by instrument: one row per
/// instrument, one column per portfolio.
#[derive(Clone, Debug)]
pub struct Block {
    width: usize,
    rows: Vec<InstrumentId>,
    lo: Vec<u32>,
    hi: Vec<i32>,
}

impl Block {
    /// An empty block for `width` portfolios.
    #[must_use]
    pub fn new(width: usize) -> Block {
        Block {
            width,
            rows: Vec::new(),
            lo: Vec::new(),
            hi: Vec::new(),
        }
    }

    /// How many portfolios the block holds.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Adds one instrument's value in every portfolio (zero where it is not
    /// held).
    ///
    /// # Errors
    ///
    /// [`TooLarge`] if any value reaches [`MAX_VALUE`] in magnitude; the
    /// block is left unchanged.
    ///
    /// # Panics
    ///
    /// If `values` does not have one entry per portfolio.
    pub fn push(&mut self, instrument: InstrumentId, values: &[i128]) -> Result<(), TooLarge> {
        assert_eq!(values.len(), self.width, "one value per portfolio");
        if values
            .iter()
            .any(|v| v.unsigned_abs() >= MAX_VALUE.unsigned_abs())
        {
            return Err(TooLarge);
        }
        self.rows.push(instrument);
        for v in values {
            let v = i64::try_from(*v).map_err(|_| TooLarge)?;
            self.lo
                .push(u32::try_from(v & ((1 << LIMB) - 1)).map_err(|_| TooLarge)?);
            self.hi
                .push(i32::try_from(v >> LIMB).map_err(|_| TooLarge)?);
        }
        Ok(())
    }

    /// Computes every portfolio's exposure to every issuer.
    ///
    /// `out[slot * width + portfolio]` receives `Σ value × weight`, undivided,
    /// for the issuer at `graph.slots()[slot]`; it is added to what is
    /// there. Rows for instruments the graph does not know are skipped and
    /// returned, so the caller can book them as unmapped.
    ///
    /// # Panics
    ///
    /// If `out` is not `graph.slots().len() * width` long.
    pub fn accumulate(&self, graph: &Graph, out: &mut [i128]) -> Vec<InstrumentId> {
        let (width, slots) = (self.width, graph.slots().len());
        assert_eq!(
            out.len(),
            slots * width,
            "one total per issuer and portfolio"
        );
        let unknown = self
            .rows
            .iter()
            .filter(|i| graph.row(**i).is_none())
            .copied()
            .collect();
        let mut sum_lo = vec![0u64; slots * TILE];
        let mut sum_hi = vec![0i64; slots * TILE];
        for first in (0..width).step_by(TILE) {
            let tile = TILE.min(width - first);
            for (chunk, rows) in self.rows.chunks(FOLD_EVERY).enumerate() {
                for (r, instrument) in rows.iter().enumerate() {
                    let Some((leaf_slots, weights)) = graph.row(*instrument) else {
                        continue;
                    };
                    let at = (chunk * FOLD_EVERY + r) * width + first;
                    let (lo, hi) = (&self.lo[at..at + tile], &self.hi[at..at + tile]);
                    for (slot, weight) in leaf_slots.iter().zip(weights) {
                        // A flattened weight is between 0 and 10⁹ by construction.
                        let Ok(weight) = u32::try_from(*weight) else {
                            unreachable!("flattened weights are parts of a billion")
                        };
                        let to = *slot as usize * TILE;
                        axpy_lo(&mut sum_lo[to..to + tile], lo, weight);
                        axpy_hi(&mut sum_hi[to..to + tile], hi, weight);
                    }
                }
                for slot in 0..slots {
                    let (from, to) = (slot * TILE, slot * width + first);
                    fold(
                        &mut out[to..to + tile],
                        &mut sum_lo[from..from + tile],
                        &mut sum_hi[from..from + tile],
                    );
                }
            }
        }
        unknown
    }
}

/// `acc += x · w`, unsigned 32 × 32 → 64.
#[inline]
fn axpy_lo(acc: &mut [u64], x: &[u32], w: u32) {
    let w = u64::from(w);
    for (a, x) in acc.iter_mut().zip(x) {
        // Wrapping on purpose: the fold schedule keeps these sums far from
        // the edge, and an overflow check in this loop would stop the
        // compiler from vectorising it.
        *a = a.wrapping_add(u64::from(*x).wrapping_mul(w));
    }
}

/// `acc += x · w`, signed 32 × 32 → 64.
#[inline]
fn axpy_hi(acc: &mut [i64], x: &[i32], w: u32) {
    let w = i64::from(w);
    for (a, x) in acc.iter_mut().zip(x) {
        *a = a.wrapping_add(i64::from(*x).wrapping_mul(w));
    }
}

/// Moves the limb sums into the exact totals and clears them.
fn fold(out: &mut [i128], lo: &mut [u64], hi: &mut [i64]) {
    for ((total, lo), hi) in out.iter_mut().zip(lo).zip(hi) {
        *total += i128::from(*lo) + (i128::from(*hi) << LIMB);
        (*lo, *hi) = (0, 0);
    }
}
