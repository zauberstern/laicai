//! What can have come from whom, against every way of telling it apart.

use std::collections::{BTreeMap, BTreeSet};

use laicai_lens::trace::{Bounds, Limit, Paid, Trace, Untraceable};
use proptest::prelude::*;

fn paid(from: u32, to: u32, amount: u64) -> Paid {
    Paid { from, to, amount }
}

/// Every amount of marked money the target can have received, by letting
/// each payment take each mix its payer could have paid. An account of
/// which nothing is known begins with more than all payments together.
fn every_way(
    payments: &[Paid],
    opening: &BTreeMap<u32, u64>,
    marked: &BTreeSet<u32>,
    target: u32,
) -> BTreeSet<u64> {
    let all: u64 = payments.iter().map(|p| p.amount).sum();
    let start = (0..5).map(|a| (0, opening.get(&a).copied().unwrap_or(all)));
    // By account, how much is marked and how much is not; and what the
    // target got.
    let mut states: BTreeSet<(Vec<(u64, u64)>, u64)> = BTreeSet::from([(start.collect(), 0)]);
    for p in payments.iter().filter(|p| p.from != p.to) {
        let mut next = BTreeSet::new();
        for (held, got) in states {
            let (theirs, others) = held[p.from as usize];
            let mixes = if marked.contains(&p.from) {
                vec![(p.amount, None)]
            } else if p.from == target {
                vec![(0, None)]
            } else {
                (0..=p.amount.min(theirs))
                    .filter(|m| p.amount - m <= others)
                    .map(|m| (m, Some((theirs - m, others - (p.amount - m)))))
                    .collect()
            };
            for (mix, left) in mixes {
                let mut held = held.clone();
                if let Some(left) = left {
                    held[p.from as usize] = left;
                }
                let to = &mut held[p.to as usize];
                *to = (to.0 + mix, to.1 + p.amount - mix);
                next.insert((held, got + if p.to == target { mix } else { 0 }));
            }
        }
        states = next;
    }
    states.into_iter().map(|(_, got)| got).collect()
}

fn case() -> impl Strategy<Value = (Vec<Paid>, BTreeMap<u32, u64>, BTreeSet<u32>)> {
    let one = (0u32..5, 0u32..5, 0u64..4).prop_map(|(f, t, a)| paid(f, t, a));
    (
        prop::collection::vec(one, 0..8),
        prop::collection::btree_map(1u32..5, 0u64..5, 0..5),
        prop::collection::btree_set(1u32..5, 0..3),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn the_bounds_are_the_least_and_the_most_of_every_way(
        (payments, opening, marked) in case(),
    ) {
        let Ok(trace) = Trace::new(payments.clone(), &opening) else { return Ok(()) };
        let bounds = trace.bounds(&marked, 0).unwrap();
        let ways = every_way(&payments, &opening, &marked, 0);
        prop_assert_eq!(Some(&bounds.least), ways.first());
        prop_assert_eq!(Some(&bounds.most), ways.last());
        prop_assert_eq!(bounds.limits.iter().map(|(_, a)| a).sum::<u64>(), bounds.most);
        let in_turn = trace.in_turn(&marked, Some(0)).first().copied().unwrap_or(0);
        prop_assert!(ways.contains(&in_turn), "{in_turn} of {ways:?}");
    }

    /// The fewest payments, against following every one of them.
    #[test]
    fn a_way_is_as_short_as_any_and_goes_forward((payments, _, marked) in case()) {
        let trace = Trace::new(payments.clone(), &BTreeMap::new()).unwrap();
        let ways = trace.ways(&marked);
        let mut reached: BTreeMap<u32, usize> = BTreeMap::new();
        let mut open: Vec<(u32, usize, usize)> = marked.iter().map(|m| (*m, 0, 0)).collect();
        while let Some((who, from, far)) = open.pop() {
            for (at, p) in payments.iter().enumerate().skip(from) {
                if p.from == who && p.amount > 0 && !marked.contains(&p.to) {
                    let known = reached.entry(p.to).or_insert(far + 1);
                    *known = (*known).min(far + 1);
                    open.push((p.to, at + 1, far + 1));
                }
            }
        }
        let found = ways.reached().collect();
        prop_assert_eq!(&reached, &found);
        for who in reached.keys() {
            let way = ways.to(*who);
            prop_assert_eq!(way.len(), reached[who]);
            prop_assert!(marked.contains(&payments[way[0]].from));
            prop_assert_eq!(payments[way[way.len() - 1]].to, *who);
            for step in way.windows(2) {
                prop_assert!(step[0] < step[1]);
                prop_assert_eq!(payments[step[0]].to, payments[step[1]].from);
            }
        }
    }
}

#[test]
fn a_mixed_account_is_told_apart_no_further_than_it_can_be() {
    // 1 is a thief, 2 had 100 of its own and pays 60 to 0.
    let payments = vec![paid(1, 2, 50), paid(2, 0, 60)];
    let marked = BTreeSet::from([1]);
    let known = Trace::new(payments.clone(), &BTreeMap::from([(2, 100)])).unwrap();
    let bounds = known.bounds(&marked, 0).unwrap();
    let said = Bounds {
        received: 60,
        least: 0,
        most: 50,
        limits: vec![(Limit::Payment(0), 50)],
    };
    assert_eq!(bounds, said);
    // What it had first goes out first, and that was its own.
    assert_eq!(known.in_turn(&marked, None)[0], 0);
    // With 20 of its own, at least 40 of the 60 was the thief's.
    let poorer = Trace::new(payments, &BTreeMap::from([(2, 20)])).unwrap();
    let bounds = poorer.bounds(&marked, 0).unwrap();
    assert_eq!((bounds.least, bounds.most), (40, 50));
    assert_eq!(poorer.in_turn(&marked, None)[0], 40);
}

#[test]
fn money_that_goes_round_is_counted_once() {
    let payments = vec![paid(1, 0, 100), paid(0, 2, 100), paid(2, 0, 100)];
    let trace = Trace::new(payments, &BTreeMap::from([(2, 0)])).unwrap();
    let bounds = trace.bounds(&BTreeSet::from([1]), 0).unwrap();
    assert_eq!(
        (bounds.received, bounds.least, bounds.most),
        (200, 100, 100)
    );
    assert_eq!(trace.in_turn(&BTreeSet::from([1]), Some(0))[0], 100);
    assert_eq!(trace.in_turn(&BTreeSet::from([1]), None)[0], 200);
}

#[test]
fn what_nobody_can_have_done_is_refused() {
    let opening = BTreeMap::from([(1, 5)]);
    let more = Trace::new(vec![paid(1, 0, 5), paid(1, 0, 1)], &opening);
    assert_eq!(more.unwrap_err(), Untraceable::Overdrawn(1));
    let half = u64::MAX / 8;
    let all = Trace::new(
        vec![paid(1, 0, half), paid(1, 0, half + 9)],
        &BTreeMap::new(),
    );
    assert_eq!(all.unwrap_err(), Untraceable::TooMuch);
    let last = Trace::new(vec![paid(u32::MAX, 0, 1)], &BTreeMap::new());
    assert_eq!(last.unwrap_err(), Untraceable::TooMuch);
}
