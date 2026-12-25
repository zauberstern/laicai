//! Funds that hold each other.
//!
//! A fund of funds that holds shares of a fund that holds shares of it has
//! no bottom to walk to, and still has an answer. Write `W` for what the
//! funds of the ring hold of each other and `b` for what they hold
//! outside it. Then what each holds in the end is `x = Wx + b`: a small
//! linear system, with one solution as long as any of the ring's money
//! leaves the ring at all. Going round again and again would approach it
//! and never arrive, so it is solved instead.
//!
//! What comes out is the *exact* solution, rounded once to whole parts
//! per billion by the largest remainder, as every other fund is. That is
//! done in two steps, neither with a floating-point number in it.
//!
//! 1. **From below.** Taking the ring's funds out one at a time (Kleene's
//!    algorithm, or Gauss's without a subtraction that matters) gives how
//!    often a euro put into fund `i` comes past fund `j`. Every sum and
//!    product is of positive numbers and is rounded down, so every line
//!    that follows is at most the true one. The true lines add to one;
//!    how much these lack of it is therefore a bound on the error of each
//!    of them, and it is read off rather than estimated.
//! 2. **To the end, where that leaves a doubt.** The bound settles nearly
//!    every line. Where the last part to be handed out could go to either
//!    of two issuers, the two are worked out exactly: modulo enough primes
//!    to tell any two such fractions apart, and put in order by their
//!    digits in the mixed base those primes make (Garner).
//!
//! The work grows with the cube of the ring, which is of funds that hold
//! each other and not of everything that holds one of them.

use std::cmp::Reverse;

use laicai_core::Ppb;

use crate::graph::{Leaves, Sums};

const ONE: u64 = Ppb::ONE.0.unsigned_abs();

/// Binary places kept while funds are taken out of the ring.
const FINE: u32 = 96;
/// Nothing kept that finely may reach this, so that products fit.
const MOST: u128 = 1 << 126;
/// Binary places kept while lines are added up.
const PLACES: u32 = 66;
/// One part per billion of a fund, as lines are added up: contributions
/// have eighteen decimal places and then [`PLACES`] binary ones.
const PART: u128 = (ONE as u128) << PLACES;

/// Funds that all hold each other, directly or through one another.
pub(crate) struct Ring {
    /// How many there are.
    size: usize,
    /// `inside[i * size + j]`: what `i` holds of `j`, in parts per billion.
    inside: Vec<u64>,
    /// What each holds outside the ring by issuer slot, in order, at
    /// eighteen decimal places. With `inside` it comes to exactly one.
    outside: Vec<Vec<(u32, u64)>>,
}

impl Ring {
    pub(crate) fn new(inside: Vec<u64>, outside: Vec<Vec<(u32, u64)>>) -> Ring {
        Ring {
            size: outside.len(),
            inside,
            outside,
        }
    }

    /// What each fund holds in the end. Something has to leave the ring.
    pub(crate) fn solve(&self, sums: &mut Sums<u128>) -> Vec<Leaves> {
        let visits = self.visits();
        (0..self.size)
            .map(|fund| {
                visits
                    .as_ref()
                    .and_then(|v| self.lower_bounds(fund, &v[fund * self.size..], sums))
                    .unwrap_or_else(|| self.to_the_end(fund))
            })
            .collect()
    }

    /// How often a euro put into each fund comes past each other one, a
    /// little less than that, or `None` if that is too often to write.
    fn visits(&self) -> Option<Vec<u128>> {
        let n = self.size;
        let fine = |w: &u64| (u128::from(*w) << FINE) / u128::from(ONE);
        let mut past: Vec<u128> = self.inside.iter().map(fine).collect();
        for k in 0..n {
            let again = star(past[k * n + k])?;
            let through: Vec<u128> = past[k * n..(k + 1) * n].to_vec();
            for i in 0..n {
                let to = past[i * n + k];
                if to == 0 {
                    continue;
                }
                let to = times(to, again)?;
                for (cell, onward) in past[i * n..(i + 1) * n].iter_mut().zip(&through) {
                    if *onward != 0 {
                        *cell = Some(*cell + times(to, *onward)?).filter(|p| *p < MOST)?;
                    }
                }
            }
        }
        for k in 0..n {
            past[k * n + k] += 1 << FINE;
        }
        Some(past)
    }

    /// One fund's lines from its visits, or `None` if those are too coarse
    /// to go by.
    fn lower_bounds(&self, fund: usize, visits: &[u128], sums: &mut Sums<u128>) -> Option<Leaves> {
        for (held, times) in self.outside.iter().zip(visits) {
            let times = times >> (FINE - PLACES);
            for (slot, share) in held {
                sums.add(*slot, times * u128::from(*share));
            }
        }
        let mut lacking = PART * u128::from(ONE);
        let mut left = ONE;
        let mut lines: Vec<Line> = Vec::new();
        sums.drain(|slot, low| {
            lacking -= low;
            let share = u64::try_from(low >> PLACES).expect("no more than one") / ONE;
            left -= share;
            lines.push(Line {
                slot,
                share,
                rest: low - u128::from(share) * PART,
            });
        });
        // A line may in truth be past the next whole part. It is then first
        // in turn for one, which makes it right, and may have no second:
        // that holds while the lines cannot be a whole part out together.
        let most: usize = self.outside.iter().map(Vec::len).sum();
        if lacking >= PART / (most as u128 + 1) {
            return None;
        }
        let left = usize::try_from(left).expect("less than one for each line");
        if left > 0 && left < lines.len() {
            let mut turn: Vec<usize> = (0..lines.len()).collect();
            let first = |at: &usize| (Reverse(lines[*at].rest), *at);
            turn.select_nth_unstable_by_key(left, first);
            // The least that gets a part and the most that gets none.
            let out = lines[turn[left]].rest;
            let least = turn[..left].iter().map(|at| lines[*at].rest).min()?;
            let sure = |at: &usize| lines[*at].rest > out + lacking;
            let doubtful = |at: &usize| !sure(at) && lines[*at].rest + lacking >= least;
            let mut doubted: Vec<usize> = (0..lines.len()).filter(doubtful).collect();
            let certain: Vec<usize> = (0..lines.len()).filter(sure).collect();
            let places = left - certain.len();
            if places < doubted.len() {
                self.put_in_order(fund, &lines, &mut doubted);
            }
            for at in certain.iter().chain(&doubted[..places]) {
                lines[*at].share += 1;
            }
        } else if left > 0 {
            for line in &mut lines {
                line.share += 1;
            }
        }
        Some(kept(lines.iter().map(|line| (line.slot, line.share))))
    }

    /// Puts `doubted` in the order their remainders truly have, the
    /// largest first and equal ones by issuer.
    fn put_in_order(&self, fund: usize, lines: &[Line], doubted: &mut Vec<usize>) {
        let held: Vec<Vec<u64>> = doubted
            .iter()
            .map(|at| self.held(lines[*at].slot))
            .collect();
        // Mostly they are two lines of the same size in the same funds.
        if held.windows(2).all(|two| two[0] == two[1]) {
            return;
        }
        let exact = Exact::new(self, fund);
        let mut keyed: Vec<_> = doubted
            .iter()
            .zip(&held)
            .map(|(at, held)| (Reverse(exact.rest(held, lines[*at].share)), *at))
            .collect();
        keyed.sort_unstable();
        *doubted = keyed.into_iter().map(|(_, at)| at).collect();
    }

    /// What each fund of the ring holds of one issuer, outside the ring.
    fn held(&self, slot: u32) -> Vec<u64> {
        let of = |lines: &Vec<(u32, u64)>| {
            let at = lines.binary_search_by_key(&slot, |(slot, _)| *slot);
            at.map_or(0, |at| lines[at].1)
        };
        self.outside.iter().map(of).collect()
    }

    /// One fund's lines with nothing approximate about any step.
    fn to_the_end(&self, fund: usize) -> Leaves {
        let mut slots: Vec<u32> = self
            .outside
            .iter()
            .flatten()
            .map(|(slot, _)| *slot)
            .collect();
        slots.sort_unstable();
        slots.dedup();
        let exact = Exact::new(self, fund);
        let mut left = ONE;
        let mut lines: Vec<(u32, u64)> = Vec::new();
        let mut turn = Vec::new();
        for (at, slot) in slots.into_iter().enumerate() {
            let held = self.held(slot);
            let share = exact.whole(&held);
            left -= share;
            turn.push((Reverse(exact.rest(&held, share)), at));
            lines.push((slot, share));
        }
        turn.sort_unstable();
        let left = usize::try_from(left).expect("less than one for each line");
        for (_, at) in &turn[..left] {
            lines[*at].1 += 1;
        }
        kept(lines.into_iter())
    }
}

/// One issuer while a fund's lines are rounded.
struct Line {
    slot: u32,
    /// Whole parts per billion.
    share: u64,
    /// What is left over, of [`PART`].
    rest: u128,
}

fn kept(lines: impl Iterator<Item = (u32, u64)>) -> Leaves {
    lines
        .filter(|(_, share)| *share != 0)
        .map(|(slot, share)| (slot, share.cast_signed()))
        .collect()
}

/// `1 + p + p² + …`, which is `1 / (1 - p)`, rounded down.
fn star(p: u128) -> Option<u128> {
    let whole = 1u128 << FINE;
    let leaves = whole.checked_sub(p)?;
    if leaves <= whole >> (126 - FINE) {
        return None;
    }
    let (mut quotient, mut rest) = (whole / leaves, whole % leaves);
    for _ in 0..FINE {
        rest <<= 1;
        quotient <<= 1;
        if rest >= leaves {
            rest -= leaves;
            quotient |= 1;
        }
    }
    Some(quotient)
}

/// The product of two numbers below [`MOST`] with [`FINE`] places each,
/// rounded down.
fn times(a: u128, b: u128) -> Option<u128> {
    const LOW: u128 = u64::MAX as u128;
    let ((a1, a0), (b1, b0)) = ((a >> 64, a & LOW), (b >> 64, b & LOW));
    let middle = a1 * b0 + a0 * b1 + ((a0 * b0) >> 64);
    let high = a1 * b1;
    let product = (high < MOST >> 33).then(|| (high << 32) + (middle >> 32))?;
    Some(product).filter(|p| *p < MOST)
}

/// The solution for one fund, modulo several primes.
///
/// With the ring written in whole numbers, `M = 10⁹ - W`, a line is
/// `(y · b) / det M` for a row `y` of whole numbers, all positive. Both
/// parts are below 10⁹ to the power of the ring's size and one, so primes
/// whose product is larger hold all there is to know of them.
struct Exact {
    primes: Vec<u64>,
    /// What each prime's digit is multiplied by, in [`Exact::digits`].
    lift: Vec<u64>,
    /// `det M` by prime.
    whole: Vec<u64>,
    /// `y`, by prime.
    row: Vec<Vec<u64>>,
}

/// A whole number by its digits in the base the primes make, the largest
/// first: such numbers compare as their digits do.
type Digits = Vec<u64>;

impl Exact {
    fn new(ring: &Ring, fund: usize) -> Exact {
        // 10⁹ < 2³⁰, and every prime used is above 2⁶¹.
        let enough = 30 * (ring.size + 1) / 61 + 1;
        let mut exact = Exact {
            primes: Vec::new(),
            lift: Vec::new(),
            whole: Vec::new(),
            row: Vec::new(),
        };
        let mut below = 1u64 << 62;
        while exact.primes.len() < enough {
            below -= 1;
            if !is_prime(below) {
                continue;
            }
            // A prime that divides one of the pivots says nothing here.
            // There are few such, and the next one does as well.
            let Some((whole, row)) = ring.modulo(fund, below) else {
                continue;
            };
            let before = exact
                .primes
                .iter()
                .fold(1, |all, p| mul(all, p % below, below));
            exact.lift.push(inverse(before, below));
            exact.primes.push(below);
            exact.whole.push(whole);
            exact.row.push(row);
        }
        exact
    }

    fn digits(&self, residue: impl Fn(usize) -> u64) -> Digits {
        let mut digits: Digits = Vec::with_capacity(self.primes.len());
        for (at, p) in self.primes.iter().enumerate() {
            let (mut so_far, mut place) = (0, 1);
            for (digit, prime) in digits.iter().zip(&self.primes) {
                so_far = (so_far + mul(digit % p, place, *p)) % p;
                place = mul(place, prime % p, *p);
            }
            digits.push(mul(residue(at) + p - so_far, self.lift[at], *p));
        }
        digits.reverse();
        digits
    }

    /// The numerator of a line, modulo prime number `at`.
    fn line(&self, held: &[u64], at: usize) -> u64 {
        let p = self.primes[at];
        let terms = held.iter().zip(&self.row[at]);
        terms.fold(0, |sum, (b, y)| (sum + mul(b % p, *y, p)) % p)
    }

    /// The whole parts per billion in a line.
    fn whole(&self, held: &[u64]) -> u64 {
        let line = self.digits(|at| self.line(held, at));
        let reaches =
            |share: u64| self.digits(|at| mul(share, self.whole[at], self.primes[at])) <= line;
        let (mut low, mut high) = (0, ONE + 1);
        while high - low > 1 {
            let middle = low.midpoint(high);
            if reaches(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    }

    /// What a line has beyond `share` whole parts, which it does have.
    fn rest(&self, held: &[u64], share: u64) -> Digits {
        self.digits(|at| {
            let p = self.primes[at];
            (self.line(held, at) + p - mul(share, self.whole[at], p)) % p
        })
    }
}

impl Ring {
    /// `det M` and `det M` times row `fund` of `M`'s inverse, modulo `p`.
    /// `None` if `p` divides one of the pivots.
    fn modulo(&self, fund: usize, p: u64) -> Option<(u64, Vec<u64>)> {
        let n = self.size;
        // Turned over, so that a row of the inverse is a column to solve for.
        let mut m = vec![0; n * n];
        for i in 0..n {
            for j in 0..n {
                let own = if i == j { ONE } else { 0 };
                m[j * n + i] = (own + p - self.inside[i * n + j]) % p;
            }
        }
        let mut y = vec![0; n];
        y[fund] = 1;
        let mut whole = 1;
        for k in 0..n {
            let pivot = m[k * n + k];
            if pivot == 0 {
                return None;
            }
            whole = mul(whole, pivot, p);
            let by = inverse(pivot, p);
            let (above, below) = m.split_at_mut((k + 1) * n);
            let above = &mut above[k * n..];
            above.iter_mut().skip(k).for_each(|x| *x = mul(*x, by, p));
            y[k] = mul(y[k], by, p);
            for (row, i) in below.chunks_mut(n).zip(k + 1..) {
                let less = row[k];
                if less == 0 {
                    continue;
                }
                for (x, from) in row.iter_mut().zip(&*above).skip(k) {
                    *x = (*x + p - mul(less, *from, p)) % p;
                }
                y[i] = (y[i] + p - mul(less, y[k], p)) % p;
            }
        }
        for k in (0..n).rev() {
            for i in 0..k {
                y[i] = (y[i] + p - mul(m[i * n + k], y[k], p)) % p;
            }
        }
        for x in &mut y {
            *x = mul(*x, whole, p);
        }
        Some((whole, y))
    }
}

fn mul(a: u64, b: u64, p: u64) -> u64 {
    u64::try_from(u128::from(a) * u128::from(b) % u128::from(p)).expect("less than p")
}

fn power(mut base: u64, mut exponent: u64, p: u64) -> u64 {
    let mut result = 1;
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = mul(result, base, p);
        }
        base = mul(base, base, p);
        exponent >>= 1;
    }
    result
}

/// What `a` is multiplied by to give one, modulo a prime (Fermat).
fn inverse(a: u64, p: u64) -> u64 {
    power(a, p - 2, p)
}

/// Miller and Rabin's test. With these twelve bases it is no guess for any
/// number below 3 × 10²³ (Sorenson and Webster, 2015).
fn is_prime(n: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if let Some(by) = BASES.iter().find(|b| n.is_multiple_of(**b)) {
        return n == *by;
    }
    if n < 2 {
        return false;
    }
    let twos = (n - 1).trailing_zeros();
    BASES.iter().all(|base| {
        let mut x = power(*base, (n - 1) >> twos, n);
        if x == 1 || x == n - 1 {
            return true;
        }
        (1..twos).any(|_| {
            x = mul(x, x, n);
            x == n - 1
        })
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{ONE, Ring, is_prime};
    use crate::graph::Sums;

    const SLOTS: u32 = 12;

    /// Numbers to make one fund of: for inside the ring, and for outside.
    type Raw = (Vec<u64>, Vec<(u32, u64)>);

    /// A ring of funds from raw numbers: what each holds of the next is
    /// `close` or drawn, so that rings that hardly leak are among them.
    fn ring(raw: &[Raw], close: Option<u64>) -> Ring {
        let n = raw.len();
        let mut inside = vec![0; n * n];
        let mut outside = Vec::new();
        for (i, (within, without)) in raw.iter().enumerate() {
            let mut room = ONE;
            let mut take = |want: u64| {
                let w = want.min(room);
                room -= w;
                w
            };
            inside[i * n + (i + 1) % n] += take(close.unwrap_or(1 + within[0] % ONE));
            for (j, w) in within.iter().enumerate().take(n) {
                inside[i * n + j] += take(w % (ONE / 4));
            }
            let mut held = vec![0; SLOTS as usize];
            for (slot, w) in without {
                held[(slot % (SLOTS - 1)) as usize] += take(w % (ONE / 4)) * ONE;
            }
            held[SLOTS as usize - 1] = room * ONE;
            outside.push((0..).zip(held).filter(|(_, w)| *w != 0).collect());
        }
        Ring::new(inside, outside)
    }

    proptest! {
        /// The two ways have nothing in common but the question. Whatever
        /// the quick one is willing to answer, the exact one answers too.
        #[test]
        fn the_quick_way_says_what_the_exact_one_does(
            raw in proptest::collection::vec(
                (proptest::collection::vec(any::<u64>(), 9), proptest::collection::vec(
                    (any::<u32>(), prop_oneof![any::<u64>(), Just(50_000_000), Just(3)]), 0..9)), 1..9),
            close in prop_oneof![Just(None), Just(Some(ONE - 1)), Just(Some(ONE - 40)), Just(Some(ONE / 2)), Just(Some(1))],
        ) {
            let ring = ring(&raw, close);
            prop_assume!(ring.outside.iter().any(|held| !held.is_empty()));
            let mut sums = Sums::new(SLOTS as usize);
            for (fund, lines) in ring.solve(&mut sums).iter().enumerate() {
                prop_assert_eq!(lines, &ring.to_the_end(fund));
                prop_assert_eq!(lines.iter().map(|(_, w)| w).sum::<i64>(), ONE.cast_signed());
            }
        }
    }

    /// Two lines that part by less than the quick way can see, and the
    /// later one is the larger: only by working both out is that known.
    #[test]
    fn a_doubt_too_fine_to_see_is_settled_by_working_it_out() {
        let inside = vec![
            0,
            83_993_908,
            39_414_002,
            13_075_954,
            138_098_702,
            0,
            94_611_097,
            15_953_893,
            130_225_127,
            10_090_122,
            0,
            112_438_485,
            18_252_353,
            24_577_814,
            109_061_981,
            0,
        ];
        let halves = [
            (431_758_067_599_624_360, 431_758_068_400_375_640),
            (375_668_152_519_974_709, 375_668_155_480_025_291),
            (373_623_133_653_294_388, 373_623_132_346_705_612),
            (424_053_926_150_559_233, 424_053_925_849_440_767),
        ];
        let outside = halves.map(|(one, other)| vec![(0, one), (1, other)]);
        let ring = Ring::new(inside, outside.into());
        let meant = vec![(0, 499_999_999), (1, 500_000_001)];
        assert_eq!(ring.to_the_end(0), meant);
        assert_eq!(ring.solve(&mut Sums::new(2))[0], meant);
    }

    #[test]
    fn a_ring_of_ordinary_funds_needs_the_exact_way_for_no_whole_fund() {
        let raw = vec![(vec![300_000_000; 9], vec![(1, 7), (2, 90_000_001)]); 5];
        let ring = ring(&raw, Some(ONE / 3));
        let visits = ring.visits().expect("it leaks plenty");
        let mut sums = Sums::new(SLOTS as usize);
        for fund in 0..5 {
            assert!(
                ring.lower_bounds(fund, &visits[fund * 5..], &mut sums)
                    .is_some()
            );
        }
    }

    #[test]
    fn primes_are_told_from_what_looks_like_them() {
        let small: Vec<u64> = (0..60).filter(|n| is_prime(*n)).collect();
        assert_eq!(
            small,
            [
                2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59
            ]
        );
        // The largest below 2^61, 2^62 and 2^63; a square; and a number that
        // passes for one with the first nine of the bases.
        for prime in [(1 << 61) - 1, (1 << 62) - 57, (1 << 63) - 25] {
            assert!(is_prime(prime), "{prime}");
        }
        for not in [
            (1u64 << 62) - 1,
            2_147_483_647 * 2_147_483_647,
            3_825_123_056_546_413_051,
        ] {
            assert!(!is_prime(not), "{not}");
        }
    }
}
