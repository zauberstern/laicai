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
//! each other and not of everything that holds one of them. Where a line is
//! in doubt and the issuers are not held alike it grows with the fourth
//! power: once through the ring for every two funds in it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use laicai_core::Ppb;

use crate::graph::{Leaves, Sums, small};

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
        let found = (0..self.size).map(|fund| {
            visits
                .as_ref()
                .and_then(|v| self.lower_bounds(&v[fund * self.size..], sums))
                .unwrap_or_else(|| self.all_open())
        });
        let found = found.collect();
        self.settle(found)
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
    fn lower_bounds(&self, visits: &[u128], sums: &mut Sums<u128>) -> Option<Found> {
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
            let doubted: Vec<usize> = (0..lines.len()).filter(doubtful).collect();
            let certain: Vec<usize> = (0..lines.len()).filter(sure).collect();
            let places = left - certain.len();
            if places < doubted.len() && !self.alike(&lines, &doubted) {
                for at in &certain {
                    lines[*at].share += 1;
                }
                return Some(Found {
                    lines,
                    doubted,
                    places: Some(places),
                });
            }
            for at in certain.iter().chain(&doubted[..places]) {
                lines[*at].share += 1;
            }
        } else if left > 0 {
            for line in &mut lines {
                line.share += 1;
            }
        }
        Some(Found {
            lines,
            doubted: Vec::new(),
            places: Some(0),
        })
    }

    /// Whether the lines `doubted` are of issuers the ring holds alike:
    /// the same share of each in every fund. Then they are equal, and go by
    /// issuer. Mostly they are.
    fn alike(&self, lines: &[Line], doubted: &[usize]) -> bool {
        let mut held = doubted.iter().map(|at| self.held(lines[*at].slot));
        let first = held.next();
        held.all(|held| Some(held) == first)
    }

    /// What each fund of the ring holds of one issuer, outside the ring.
    fn held(&self, slot: u32) -> Vec<u64> {
        let of = |lines: &Vec<(u32, u64)>| {
            let at = lines.binary_search_by_key(&slot, |(slot, _)| *slot);
            at.map_or(0, |at| lines[at].1)
        };
        self.outside.iter().map(of).collect()
    }

    /// A fund's lines with nothing known of any but whose they are.
    fn all_open(&self) -> Found {
        let mut slots: Vec<u32> = self
            .outside
            .iter()
            .flatten()
            .map(|(slot, _)| *slot)
            .collect();
        slots.sort_unstable();
        slots.dedup();
        let line = |slot| Line {
            slot,
            share: 0,
            rest: 0,
        };
        Found {
            doubted: (0..slots.len()).collect(),
            lines: slots.into_iter().map(line).collect(),
            places: None,
        }
    }

    /// Settles what is in doubt, for all the ring's funds at once, by
    /// working those lines out with nothing approximate about any step.
    fn settle(&self, mut found: Vec<Found>) -> Vec<Leaves> {
        let mut asked = Vec::new();
        let mut held = BTreeMap::new();
        for (fund, found) in found.iter().enumerate() {
            for at in &found.doubted {
                let slot = found.lines[*at].slot;
                asked.push((fund, slot));
                held.entry(slot).or_insert_with(|| self.held(slot));
            }
        }
        if !asked.is_empty() {
            let exact = Exact::new(self, &asked, &held);
            let mut worked_out = exact.lines.iter();
            for found in &mut found {
                let mut turn = Vec::with_capacity(found.doubted.len());
                let mut left = ONE;
                for (at, line) in found.doubted.iter().zip(&mut worked_out) {
                    if found.places.is_none() {
                        found.lines[*at].share = exact.whole_parts(line);
                        left -= found.lines[*at].share;
                    }
                    turn.push((Reverse(exact.rest(line, found.lines[*at].share)), *at));
                }
                turn.sort_unstable();
                let all = || usize::try_from(left).expect("less than one for each line");
                for (_, at) in &turn[..found.places.unwrap_or_else(all)] {
                    found.lines[*at].share += 1;
                }
            }
        }
        found.into_iter().map(Found::kept).collect()
    }
}

/// One fund's lines, and which of them are not settled.
struct Found {
    lines: Vec<Line>,
    /// Lines by place, in order, of which some are a part short.
    doubted: Vec<usize>,
    /// How many of those are. `None` if nothing is known of their shares.
    places: Option<usize>,
}

impl Found {
    fn kept(self) -> Leaves {
        let lines = self.lines.into_iter().filter(|line| line.share != 0);
        lines.map(|line| (line.slot, small(line.share))).collect()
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

/// Some of the ring's lines with nothing left out.
///
/// With the ring written in whole numbers, `M = 10⁹ - W`, a line is
/// `(y · b) / det M` for a row `y` of whole numbers, all positive. Both
/// parts are below 10⁹ to the power of the ring's size and one, so what
/// they leave modulo primes whose product is larger is all there is to
/// know of them. `M` is turned over once for each prime, whatever the
/// number of funds and lines asked for.
struct Exact {
    primes: Vec<Prime>,
    /// `det M`.
    whole: Digits,
    /// The numerators of the lines asked for.
    lines: Vec<Digits>,
}

/// A whole number by its digits in the base the primes make: the first is
/// what it leaves over the first prime, the next counts that prime, and
/// each one after counts the product of all before it.
type Digits = Vec<u64>;

impl Exact {
    /// `asked` is of funds and issuers, and `held` what the ring's funds
    /// hold of each of those issuers.
    fn new(ring: &Ring, asked: &[(usize, u32)], held: &BTreeMap<u32, Vec<u64>>) -> Exact {
        // 10⁹ < 2³⁰, and every prime used is above 2⁶¹.
        let enough = 30 * (ring.size + 1) / 61 + 1;
        let mut exact = Exact {
            primes: Vec::new(),
            whole: Vec::new(),
            lines: vec![Vec::with_capacity(enough); asked.len()],
        };
        let mut below = 1u64 << 62;
        while exact.primes.len() < enough {
            below -= 1;
            if !is_prime(below) {
                continue;
            }
            let prime = Prime::new(below);
            // A prime that divides one of the pivots says nothing here.
            // There are few such, and the next one does as well.
            let Some((whole, inverse)) = ring.modulo(&prime) else {
                continue;
            };
            // What each earlier digit counts, and what undoes the last.
            let mut place = 1;
            let mut places = Vec::with_capacity(exact.primes.len());
            for earlier in &exact.primes {
                places.push(prime.ready(place));
                place = mul(place, earlier.p % below, below);
            }
            let lift = prime.ready(self::inverse(place, below));
            let digit = |residue: u64, digits: &Digits| {
                let earlier = digits.iter().zip(&places);
                let so_far = earlier.fold(0, |sum, (digit, place)| {
                    prime.add(sum, prime.mul(*digit, *place))
                });
                prime.mul(prime.add(residue, below - so_far), lift)
            };
            exact.whole.push(digit(whole, &exact.whole));
            let row = |fund: usize| &inverse[fund * ring.size..(fund + 1) * ring.size];
            let whole = prime.ready(whole);
            for ((fund, slot), digits) in asked.iter().zip(&mut exact.lines) {
                let line = row(*fund)
                    .iter()
                    .zip(&held[slot])
                    .filter(|(_, held)| **held != 0)
                    .fold(0, |sum, (y, b)| prime.add(sum, prime.mul(*b, *y)));
                digits.push(digit(prime.mul(line, whole), digits));
            }
            exact.primes.push(prime);
        }
        exact
    }

    /// `share` times `det M`. The base has room for it.
    fn times_whole(&self, share: u64) -> Digits {
        let mut carry = 0;
        let digits = self.whole.iter().zip(&self.primes);
        let digits = digits.map(|(digit, prime)| {
            let here = u128::from(*digit) * u128::from(share) + u128::from(carry);
            let p = u128::from(prime.p);
            carry = low(here / p);
            low(here % p)
        });
        let digits = digits.collect();
        debug_assert_eq!(carry, 0);
        digits
    }

    /// The whole parts per billion in a line.
    fn whole_parts(&self, line: &Digits) -> u64 {
        let reaches = |share| self.times_whole(share).iter().rev().le(line.iter().rev());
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

    /// What a line has beyond `share` whole parts, which it does have. The
    /// largest digit is first, so that such numbers compare as their digits
    /// do.
    fn rest(&self, line: &Digits, share: u64) -> Digits {
        let mut borrowed = 0;
        let less = self.times_whole(share);
        let digits = line.iter().zip(&less).zip(&self.primes);
        let mut rest: Digits = digits
            .map(|((digit, less), prime)| {
                let less = less + borrowed;
                borrowed = u64::from(*digit < less);
                digit + borrowed * prime.p - less
            })
            .collect();
        debug_assert_eq!(borrowed, 0);
        rest.reverse();
        rest
    }
}

impl Ring {
    /// `det M` modulo a prime, and `M`'s inverse, [`Prime::ready`]. `None`
    /// if the prime divides one of the pivots (Gauss and Jordan, in place).
    fn modulo(&self, prime: &Prime) -> Option<(u64, Vec<u64>)> {
        let (n, p) = (self.size, prime.p);
        let mut m: Vec<u64> = self.inside.iter().map(|w| (p - w) % p).collect();
        for k in 0..n {
            m[k * n + k] = prime.add(m[k * n + k], ONE);
        }
        let mut whole = 1;
        let mut row = vec![0; n];
        for k in 0..n {
            let pivot = m[k * n + k];
            if pivot == 0 {
                return None;
            }
            whole = mul(whole, pivot, p);
            let by = prime.ready(inverse(pivot, p));
            row.copy_from_slice(&m[k * n..(k + 1) * n]);
            row[k] = 1;
            for x in &mut row {
                *x = prime.mul(*x, by);
            }
            for (i, other) in m.chunks_mut(n).enumerate() {
                if i == k {
                    other.copy_from_slice(&row);
                    continue;
                }
                let less = std::mem::replace(&mut other[k], 0);
                if less == 0 {
                    continue;
                }
                let less = prime.ready(p - less);
                for (x, from) in other.iter_mut().zip(&row) {
                    *x = prime.add(*x, prime.mul(*from, less));
                }
            }
        }
        for x in &mut m {
            *x = prime.ready(*x);
        }
        Some((whole, m))
    }
}

/// An odd prime below 2⁶², to multiply by the same numbers many times
/// without dividing (Montgomery).
struct Prime {
    p: u64,
    /// `-1 / p` modulo 2⁶⁴.
    undo: u64,
}

impl Prime {
    fn new(p: u64) -> Prime {
        // Newton's iteration doubles the bits that are right, from three.
        let one_over = (0..5).fold(p, |x, _| {
            x.wrapping_mul(2u64.wrapping_sub(p.wrapping_mul(x)))
        });
        Prime {
            p,
            undo: one_over.wrapping_neg(),
        }
    }

    /// `a` as [`Prime::mul`] wants the second of its two: times 2⁶⁴.
    fn ready(&self, a: u64) -> u64 {
        low((u128::from(a) << 64) % u128::from(self.p))
    }

    /// The product of `a`, below 2⁶², and what `ready` was made of.
    #[inline]
    fn mul(&self, a: u64, ready: u64) -> u64 {
        const LOW: u128 = u64::MAX as u128;
        let product = u128::from(a) * u128::from(ready);
        let up = low(product & LOW).wrapping_mul(self.undo);
        let sum = (product + u128::from(up) * u128::from(self.p)) >> 64;
        self.once(low(sum))
    }

    #[inline]
    fn add(&self, a: u64, b: u64) -> u64 {
        self.once(a + b)
    }

    #[inline]
    fn once(&self, a: u64) -> u64 {
        if a >= self.p { a - self.p } else { a }
    }
}

/// What is known to fit.
#[inline]
fn low(a: u128) -> u64 {
    u64::try_from(a).expect("less than 2⁶⁴")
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

    use std::cmp::Reverse;

    use super::{ONE, Ring, is_prime};
    use crate::graph::{Leaves, Sums};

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

    impl Ring {
        /// Every line the exact way.
        fn to_the_end(&self) -> Vec<Leaves> {
            self.settle((0..self.size).map(|_| self.all_open()).collect())
        }
    }

    /// Funds that hold each other alike and each something of its own: every
    /// line but one is equal to every other and none is alike.
    #[test]
    fn a_ring_of_ties_is_settled_for_all_its_funds_at_once() {
        let n: u32 = 60;
        let inside = (0..n * n).map(|at| if at % (n + 1) == 0 { 0 } else { 10_000_000 });
        let outside = (0..n).map(|i| vec![(i, (ONE - 590_000_000) * ONE)]);
        let ring = Ring::new(inside.collect(), outside.collect());
        for (fund, lines) in (0..).zip(ring.solve(&mut Sums::new(n as usize))) {
            // 41 of 101 hundredths of itself first, and one more of each.
            let of = |slot: u32| if slot == fund { 415_841_584 } else { 9_900_990 };
            let meant: Vec<u32> = (0..n).map(of).collect();
            let given: Vec<u32> = lines.iter().map(|(_, w)| *w).collect();
            let more: Vec<u32> = given.iter().zip(&meant).map(|(g, m)| g - m).collect();
            assert!(more.iter().all(|m| *m < 2), "{more:?}");
            let own = fund as usize;
            let first = more.iter().enumerate().filter(|(at, _)| *at != own);
            assert!(first.map(|(_, m)| Reverse(*m)).is_sorted(), "{more:?}");
            assert_eq!(given.iter().sum::<u32>(), 1_000_000_000);
        }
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
            let to_the_end = ring.to_the_end();
            for (fund, lines) in ring.solve(&mut sums).iter().enumerate() {
                prop_assert_eq!(lines, &to_the_end[fund]);
                prop_assert_eq!(lines.iter().map(|(_, w)| u64::from(*w)).sum::<u64>(), ONE);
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
        assert_eq!(ring.to_the_end()[0], meant);
        assert_eq!(ring.solve(&mut Sums::new(2))[0], meant);
    }

    #[test]
    fn a_ring_of_ordinary_funds_needs_the_exact_way_for_no_whole_fund() {
        let raw = vec![(vec![300_000_000; 9], vec![(1, 7), (2, 90_000_001)]); 5];
        let ring = ring(&raw, Some(ONE / 3));
        let visits = ring.visits().expect("it leaks plenty");
        let mut sums = Sums::new(SLOTS as usize);
        for fund in 0..5 {
            assert!(ring.lower_bounds(&visits[fund * 5..], &mut sums).is_some());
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
