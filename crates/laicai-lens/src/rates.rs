//! Exchange rates that contradict each other.
//!
//! If a dollar is 0.90 euros, a pound 1.20 euros and a pound 1.50 dollars,
//! one of the three is wrong: by the first and the last a pound is 1.35
//! euros. Nothing in a list of rates says so, and a portfolio valued by
//! one of them and hedged by another is out by an eighth. [`contradicting`]
//! goes through the list and, for every rate, works out what the shortest
//! chain of the *others* says it should be.
//!
//! It is all in whole numbers of any length, so a contradiction is one, and
//! not the noise of a calculation. Real rates are rounded when they are
//! published, so chains never meet exactly: the caller says how far apart
//! is still the same.
//!
//! The shortest detour of a rate that is also given the other way round is
//! that inverse, and says nothing about a third currency. So a tree of rates
//! that reaches every currency is laid out as well, and the loop that each
//! other rate closes with it is worked out. Every loop of rates is a sum of
//! those, so if nothing is found there is no contradiction hidden in a
//! longer loop, but for what rounding adds up to along it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A million, in which differences are told.
const WHOLE: u32 = 1_000_000;

/// One unit of `from` is `scaled` parts of `scale` units of `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Given {
    /// The currency that is priced, by any numbering.
    pub from: u32,
    /// The one it is priced in.
    pub to: u32,
    /// The rate, in the scale all of them share. More than nothing.
    pub scaled: u64,
}

/// A rate that the others say is another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contradiction {
    /// The rate, by its place.
    pub rate: usize,
    /// The chain of others from its one end to its other, by their places,
    /// and whether each is taken as it is given or the other way round.
    pub by: Vec<(usize, bool)>,
    /// How far the rate is from what the chain says, in millionths of the
    /// smaller of the two, rounded down. No more than `u32::MAX`.
    pub apart: u32,
}

/// The rates that are more than `most` millionths from what the shortest
/// chain of the others makes of them, or that are on a longer loop which is
/// as far from closing, the furthest apart first. In a loop of three that
/// does not hold all three are named: which of them is wrong is not in the
/// numbers. `scale` is what `scaled` counts parts of.
///
/// A rate of nothing, or of a currency in itself, is passed over.
pub fn contradicting(rates: &[Given], scale: u64, most: u32) -> Vec<Contradiction> {
    let sound = |r: &Given| r.scaled > 0 && r.from != r.to;
    let mut near: BTreeMap<u32, Vec<(u32, usize, bool)>> = BTreeMap::new();
    for (at, r) in rates.iter().enumerate().filter(|(_, r)| sound(r)) {
        near.entry(r.from).or_default().push((r.to, at, true));
        near.entry(r.to).or_default().push((r.from, at, false));
    }
    // rate / scale against the product of the chain, both sides multiplied
    // out: `ours` is what this rate says and `theirs` what the others do.
    let off = |at: usize, by: &[(usize, bool)]| {
        let (mut ours, mut theirs) = (Long::from(rates[at].scaled), Long::from(scale));
        for (other, forth) in by {
            let (over, under) = (rates[*other].scaled, scale);
            let (over, under) = if *forth { (over, under) } else { (under, over) };
            theirs.times(over);
            ours.times(under);
        }
        apart(&ours, &theirs)
    };
    let mut found = BTreeMap::new();
    for (at, r) in rates.iter().enumerate().filter(|(_, r)| sound(r)) {
        let Some(by) = chain(&near, r.from, r.to, |rate| rate != at) else {
            continue;
        };
        let apart = off(at, &by);
        if apart > most {
            found.insert(at, (by, apart));
        }
    }
    let tree = tree(&near);
    for (at, r) in rates.iter().enumerate().filter(|(_, r)| sound(r)) {
        if tree.contains(&at) {
            continue;
        }
        let by = chain(&near, r.from, r.to, |rate| tree.contains(&rate));
        let by = by.unwrap_or_default();
        if off(at, &by) <= most {
            continue;
        }
        // Once round: along the chain, and back by this rate.
        let mut round = by;
        round.push((at, false));
        for (place, (rate, forth)) in round.iter().enumerate() {
            let rest = round[place + 1..].iter().chain(&round[..place]).copied();
            // The rest leads from where this one ends to where it begins.
            let rest: Vec<(usize, bool)> = if *forth {
                rest.rev().map(|(rate, forth)| (rate, !forth)).collect()
            } else {
                rest.collect()
            };
            let apart = off(*rate, &rest);
            found.entry(*rate).or_insert((rest, apart));
        }
    }
    let found = found.into_iter();
    let mut found: Vec<Contradiction> = found
        .map(|(rate, (by, apart))| Contradiction { rate, by, apart })
        .collect();
    found.sort_by_key(|c| (std::cmp::Reverse(c.apart), c.rate));
    found
}

/// Rates that lead from every currency to every other there is a way to, by
/// one way each.
fn tree(near: &BTreeMap<u32, Vec<(u32, usize, bool)>>) -> BTreeSet<usize> {
    let mut tree = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for root in near.keys() {
        if !seen.insert(*root) {
            continue;
        }
        let mut open = VecDeque::from([*root]);
        while let Some(here) = open.pop_front() {
            for (there, rate, _) in &near[&here] {
                if seen.insert(*there) {
                    tree.insert(*rate);
                    open.push_back(*there);
                }
            }
        }
    }
    tree
}

/// The fewest of the rates that `may` be used that lead from one currency
/// to another, the first of the list among as few.
fn chain(
    near: &BTreeMap<u32, Vec<(u32, usize, bool)>>,
    from: u32,
    to: u32,
    may: impl Fn(usize) -> bool,
) -> Option<Vec<(usize, bool)>> {
    let mut came: BTreeMap<u32, (u32, usize, bool)> = BTreeMap::new();
    let mut open = VecDeque::from([from]);
    while let Some(here) = open.pop_front() {
        if here == to {
            let mut chain = Vec::new();
            let mut at = to;
            while at != from {
                let (before, rate, forth) = came[&at];
                chain.push((rate, forth));
                at = before;
            }
            chain.reverse();
            return Some(chain);
        }
        for (there, rate, forth) in near.get(&here).into_iter().flatten() {
            if may(*rate) && *there != from && !came.contains_key(there) {
                came.insert(*there, (here, *rate, *forth));
                open.push_back(*there);
            }
        }
    }
    None
}

/// How many whole millionths of the smaller the larger is above it.
fn apart(one: &Long, other: &Long) -> u32 {
    let (small, large) = if one.cmp(other).is_lt() {
        (one, other)
    } else {
        (other, one)
    };
    let mut large = large.clone();
    large.times(u64::from(WHOLE));
    // The largest n for which small × (million + n) is no more than that.
    let holds = |n: u32| {
        let mut small = small.clone();
        small.times(u64::from(WHOLE) + u64::from(n));
        small.cmp(&large).is_le()
    };
    let (mut low, mut high) = (0u32, u32::MAX);
    if holds(high) {
        return high;
    }
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if holds(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// A whole number of any length, the lowest digits first.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Long(Vec<u64>);

impl Long {
    fn from(n: u64) -> Long {
        Long(vec![n])
    }

    fn times(&mut self, by: u64) {
        let mut carry = 0u128;
        for digit in &mut self.0 {
            let product = u128::from(*digit) * u128::from(by) + carry;
            // The low half of 128 bits, and the high one.
            *digit = u64::try_from(product & u128::from(u64::MAX)).unwrap_or(u64::MAX);
            carry = product >> 64;
        }
        if let Ok(carry @ 1..) = u64::try_from(carry) {
            self.0.push(carry);
        }
    }

    fn cmp(&self, other: &Long) -> std::cmp::Ordering {
        let length = self.0.len().cmp(&other.0.len());
        length.then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn given(from: u32, to: u32, scaled: u64) -> Given {
        Given { from, to, scaled }
    }

    #[test]
    fn three_rates_that_do_not_meet_are_all_named() {
        let rates = [given(1, 0, 900), given(2, 0, 1_200), given(2, 1, 1_500)];
        let found = contradicting(&rates, 1_000, 1_000);
        // 1.35 is an eighth above 1.20, whichever of the three is asked.
        let apart: Vec<_> = found.iter().map(|c| (c.rate, c.apart)).collect();
        assert_eq!(apart, [(0, 125_000), (1, 125_000), (2, 125_000)]);
        assert_eq!(found[1].by, [(2, true), (0, true)]);
        assert_eq!(found[2].by, [(1, true), (0, false)]);
        assert_eq!(contradicting(&rates, 1_000, 125_000), []);
    }

    #[test]
    fn a_rate_and_its_inverse_are_held_against_each_other() {
        let rates = [given(0, 1, 2_000), given(1, 0, 500)];
        assert_eq!(contradicting(&rates, 1_000, 0), []);
        let rates = [
            given(0, 1, 2_000),
            given(1, 0, 600),
            given(3, 4, 7),
            given(5, 5, 1),
        ];
        assert_eq!(contradicting(&rates, 1_000, 0).len(), 2);
        assert_eq!(contradicting(&[given(0, 1, 0), given(1, 0, 1)], 9, 0), []);
        let far = [given(0, 1, u64::MAX), given(1, 0, u64::MAX)];
        assert_eq!(contradicting(&far, 1, 0)[0].apart, u32::MAX);
    }

    #[test]
    fn a_wrong_loop_is_found_though_every_rate_has_a_shorter_one() {
        // Each rate and its exact inverse, and the three do not meet.
        let (a, b, c) = ([800, 1_250], [1_250, 800], [2_000, 500]);
        let rates = [
            given(1, 0, a[0]),
            given(0, 1, a[1]),
            given(2, 0, b[0]),
            given(0, 2, b[1]),
            given(2, 1, c[0]),
            given(1, 2, c[1]),
        ];
        let found = contradicting(&rates, 1_000, 1_000);
        assert!(found.len() >= 3);
        assert!(found.iter().all(|c| c.apart == 280_000 && c.by.len() == 2));
    }

    proptest! {
        /// There is something to report exactly if no one price for each
        /// currency fits all the rates.
        #[test]
        fn nothing_is_found_only_if_every_loop_closes(
            rates in prop::collection::vec((0u32..5, 0u32..5, 0u32..3), 0..9),
        ) {
            let rates: Vec<Given> = rates.into_iter().filter(|(a, b, _)| a != b)
                .map(|(a, b, power)| given(a, b, 1 << (20 + power))).collect();
            let found = contradicting(&rates, 1 << 20, 0);
            // A price for each currency, from the first one's on.
            let consistent = {
                let mut at = [None::<i64>; 5];
                let mut good = true;
                for root in 0..5 {
                    if at[root].is_none() { at[root] = Some(0); }
                    for _ in 0..5 {
                        for r in &rates {
                            let (f, t) = (r.from as usize, r.to as usize);
                            let step = i64::from(r.scaled.trailing_zeros()) - 20;
                            match (at[f], at[t]) {
                                (Some(x), None) => at[t] = Some(x - step),
                                (None, Some(x)) => at[f] = Some(x + step),
                                (Some(x), Some(y)) => good &= x - y == step,
                                (None, None) => {}
                            }
                        }
                    }
                }
                good
            };
            prop_assert_eq!(consistent, found.is_empty());
            for c in found {
                // What it is said to contradict leads from its one end to
                // its other.
                let mut here = rates[c.rate].from;
                for (rate, forth) in c.by {
                    let r = rates[rate];
                    let (from, to) = if forth { (r.from, r.to) } else { (r.to, r.from) };
                    prop_assert_eq!(here, from);
                    here = to;
                }
                prop_assert_eq!(here, rates[c.rate].to);
            }
        }

        /// Currencies with one price each never contradict, and one rate
        /// that is moved is always noticed.
        #[test]
        fn rates_from_one_price_list_hold_and_a_wrong_one_is_noticed(
            prices in prop::collection::vec(1u64..50, 5),
            pairs in prop::collection::btree_set((0u32..5, 0u32..5), 0..10),
            wrong in 0usize..10,
        ) {
            // A scale that every price divides.
            let scale: u64 = prices.iter().product::<u64>() * 1_000;
            let mut rates: Vec<Given> = pairs.into_iter().filter(|(a, b)| a != b).map(|(a, b)| {
                given(a, b, scale / prices[b as usize] * prices[a as usize])
            }).collect();
            prop_assert_eq!(contradicting(&rates, scale, 0), []);
            if let Some(rate) = rates.get_mut(wrong) {
                rate.scaled *= 2;
                let found = contradicting(&rates, scale, 0);
                let on_a_loop = found.iter().any(|c| c.rate == wrong);
                prop_assert_eq!(on_a_loop, !found.is_empty());
                prop_assert!(!on_a_loop || found[0].apart == 1_000_000);
                let mut near = BTreeMap::new();
                for (at, r) in rates.iter().enumerate() {
                    near.entry(r.from).or_insert_with(Vec::new).push((r.to, at, true));
                    near.entry(r.to).or_insert_with(Vec::new).push((r.from, at, false));
                }
                let r = rates[wrong];
                prop_assert_eq!(on_a_loop, chain(&near, r.from, r.to, |at| at != wrong).is_some());
            }
        }
    }
}
