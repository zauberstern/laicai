//! Pairs and splits, against every pairing and every sum.

use laicai_lens::flow::Fault;
use laicai_lens::pair::{Maybe, Split, pair, split};
use proptest::prelude::*;

/// Every pairing, as the places of the possible pairs in it, with its cost.
fn every(ones: u32, others: u32, maybes: &[Maybe], alone: u64) -> Vec<(u64, Vec<usize>)> {
    let mut all = Vec::new();
    'sets: for set in 0u32..1 << maybes.len() {
        let chosen: Vec<usize> = (0..maybes.len()).filter(|i| set & 1 << i != 0).collect();
        let mut used = std::collections::BTreeSet::new();
        for m in chosen.iter().map(|i| maybes[*i]) {
            if !used.insert((0, m.one)) || !used.insert((1, m.other)) {
                continue 'sets;
            }
        }
        let paired = chosen.iter().map(|i| maybes[*i].cost).sum::<u64>();
        let left = u64::from(ones + others) - 2 * chosen.len() as u64;
        all.push((paired + left * alone, chosen));
    }
    all
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    #[test]
    fn no_pairing_costs_less_and_a_sure_pair_is_in_every_best(
        ends in prop::collection::btree_map((0u32..4, 0u32..4), 0u64..6, 0..9),
        alone in 0u64..4,
    ) {
        let maybes: Vec<Maybe> =
            ends.into_iter().map(|((one, other), cost)| Maybe { one, other, cost }).collect();
        let pairs = pair(4, 4, &maybes, alone).unwrap();
        let mut found: Vec<usize> = pairs.iter().map(|p| p.maybe).collect();
        found.sort_unstable();
        let all = every(4, 4, &maybes, alone);
        let least = all.iter().map(|(cost, _)| *cost).min().unwrap();
        prop_assert!(all.contains(&(least, found)));
        let best: Vec<_> = all.iter().filter(|(cost, _)| *cost == least).collect();
        for p in &pairs {
            prop_assert_eq!(p.sure, best.iter().all(|(_, set)| set.contains(&p.maybe)));
        }
    }

    #[test]
    fn a_split_is_the_only_one_or_it_is_not_given(
        parts in prop::collection::vec(0u64..9, 0..9),
        whole in 0u64..25,
        most in 0usize..5,
    ) {
        let sets: Vec<Vec<usize>> = (0u32..1 << parts.len())
            .map(|set| (0..parts.len()).filter(|i| set & 1 << i != 0).collect::<Vec<_>>())
            .filter(|set| (2..=most).contains(&set.len()))
            .filter(|set| set.iter().all(|i| parts[*i] > 0))
            .filter(|set| set.iter().map(|i| parts[*i]).sum::<u64>() == whole)
            .collect();
        let truth = match &sets[..] {
            [] => Split::None,
            [one] => Split::Only(one.clone()),
            _ => Split::Several,
        };
        prop_assert_eq!(split(whole, &parts, most, 100_000), truth);
    }
}

#[test]
fn taking_the_nearest_first_would_be_wrong() {
    // The first line is near both, the second only the one the first likes
    // best.
    let maybe = |one, other, cost| Maybe { one, other, cost };
    let maybes = [maybe(0, 0, 1), maybe(0, 1, 2), maybe(1, 0, 3)];
    let pairs = pair(2, 2, &maybes, 10).unwrap();
    assert_eq!(pairs.iter().map(|p| p.maybe).collect::<Vec<_>>(), [1, 2]);
    assert!(pairs.iter().all(|p| p.sure));
}

#[test]
fn what_cannot_be_answered_is_said() {
    let bad = Maybe {
        one: 2,
        other: 0,
        cost: 0,
    };
    assert_eq!(pair(2, 1, &[bad], 1), Err(Fault::Arc(0)));
    let parts: Vec<u64> = (0..60).map(|i| 1_000 + i * 2).collect();
    assert_eq!(split(5_001, &parts, 5, 1_000), Split::Unknown);
}
