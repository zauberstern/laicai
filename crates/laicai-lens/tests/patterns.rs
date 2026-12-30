//! Drawn figures, groups and go-betweens, against plainer searches.

use std::collections::BTreeSet;

use laicai_lens::groups::Dealings;
use laicai_lens::pattern::{Paid, Pattern, Step, Unfit, WHOLE, Watch};
use proptest::prelude::*;

/// Every earlier choice of payments that makes the figure with the last.
fn every(steps: &[Step], within: u64, paid: &[Paid]) -> Vec<Vec<u64>> {
    let last = paid.len() - 1;
    let mut chosen: Vec<Vec<usize>> = vec![vec![last]];
    for _ in 1..steps.len() {
        chosen = chosen
            .into_iter()
            .flat_map(|way| (0..way[0]).map(move |at| [vec![at], way.clone()].concat()))
            .collect();
    }
    let fits = |way: &Vec<usize>| {
        let of: Vec<Paid> = way.iter().map(|i| paid[*i]).collect();
        let mut parties = std::collections::BTreeMap::new();
        let mut one = |party: u8, account: u32| *parties.entry(party).or_insert(account) == account;
        let ends = steps
            .iter()
            .zip(&of)
            .all(|(s, p)| one(s.from, p.from) && one(s.to, p.to));
        let distinct = parties.values().collect::<BTreeSet<_>>().len() == parties.len();
        let each = steps.iter().zip(&of).all(|(s, p)| {
            (s.amount.0..=s.amount.1).contains(&p.amount) && p.currency == of[0].currency
        });
        let next = steps[1..].iter().zip(of.windows(2)).all(|(s, two)| {
            let (part, all) = (two[1].amount * u128::from(WHOLE), two[0].amount);
            two[1].time - two[0].time <= s.within
                && part >= all * u128::from(s.share.0)
                && part <= all * u128::from(s.share.1)
        });
        ends && distinct && each && next && of[of.len() - 1].time - of[0].time <= within
    };
    chosen.retain(fits);
    chosen.sort_by(|a, b| b.iter().rev().cmp(a.iter().rev()));
    let number = |way: Vec<usize>| way.into_iter().map(|i| i as u64).collect();
    chosen.into_iter().map(number).collect()
}

fn step() -> impl Strategy<Value = Step> {
    let share = prop_oneof![
        Just((0, u64::MAX >> 8)),
        Just((500_000, WHOLE)),
        Just((WHOLE, WHOLE))
    ];
    (0u8..4, 1u8..4, 0u64..9, share, 0u128..3).prop_map(|(from, by, within, share, least)| Step {
        from,
        to: (from + by) % 4,
        within,
        share,
        amount: (least, 9),
    })
}

fn paid() -> impl Strategy<Value = Vec<Paid>> {
    let one = (0u64..3, 0u32..5, 0u32..5, 0u32..2, 0u128..5);
    prop::collection::vec(one, 1..14).prop_map(|all| {
        let mut time = 0;
        let paid = all.into_iter().map(|(later, from, to, currency, amount)| {
            time += later;
            Paid {
                time,
                from,
                to,
                currency,
                amount,
            }
        });
        paid.collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    #[test]
    fn a_figure_is_found_as_often_as_it_is_there(
        steps in prop::collection::vec(step(), 1..4),
        within in 0u64..12,
        paid in paid(),
    ) {
        let Ok(pattern) = Pattern::new(steps.clone(), within) else { return Ok(()) };
        let mut watch = Watch::new(pattern.clone(), usize::MAX);
        let mut short = Watch::new(pattern, 3);
        for (at, one) in paid.iter().enumerate() {
            let ways = every(&steps, within, &paid[..=at]);
            let found = watch.pay(*one);
            prop_assert!(found.whole);
            prop_assert_eq!(found.times, ways.len() as u64);
            prop_assert_eq!(&found.first, &ways.first().cloned().unwrap_or_default());
            let less = short.pay(*one);
            prop_assert!(less.times <= found.times && (!less.whole || less == found));
            prop_assert!(less.first.is_empty() || ways.contains(&less.first));
        }
    }

    #[test]
    fn a_group_is_what_is_left_when_the_lonely_go(
        pairs in prop::collection::vec((0u32..9, 0u32..9), 0..22),
        least in 1u32..5,
    ) {
        let mut left: BTreeSet<u32> = (0..9).collect();
        let deals = |a: u32, b: u32| a != b && (pairs.contains(&(a, b)) || pairs.contains(&(b, a)));
        loop {
            let few = |a: &u32| left.iter().filter(|b| deals(*a, **b)).count() < least as usize;
            let Some(gone) = left.iter().copied().find(few) else { break };
            left.remove(&gone);
        }
        let groups = Dealings::new(9, pairs.iter().copied()).groups(least);
        let all: BTreeSet<u32> = groups.iter().flatten().copied().collect();
        prop_assert_eq!(all, left);
        prop_assert!(groups.windows(2).all(|two| two[0].len() >= two[1].len()));
        for (at, group) in groups.iter().enumerate() {
            let near = reach(group[0], None, &deals, |a| group.contains(&a));
            prop_assert_eq!(near.len(), group.len());
            for other in &groups[at + 1..] {
                prop_assert!(group.iter().all(|a| other.iter().all(|b| !deals(*a, *b))));
            }
        }
    }

    #[test]
    fn a_go_between_is_one_without_whom_others_are_apart(
        pairs in prop::collection::vec((0u32..9, 0u32..9), 0..16),
    ) {
        let deals = |a: u32, b: u32| a != b && (pairs.contains(&(a, b)) || pairs.contains(&(b, a)));
        let mut truth = BTreeSet::new();
        for gone in 0..9 {
            let mut rest = reach(gone, None, &deals, |_| true);
            rest.remove(&gone);
            let mut parts = Vec::new();
            while let Some(first) = rest.first().copied() {
                let part = reach(first, Some(gone), &deals, |_| true);
                rest.retain(|a| !part.contains(a));
                parts.push(part.len());
            }
            parts.sort_unstable_by(|a, b| b.cmp(a));
            if parts.len() > 1 {
                truth.insert((gone, parts));
            }
        }
        let found = Dealings::new(9, pairs.iter().copied()).go_betweens();
        let apart = |parts: &[usize]| parts[1..].iter().sum::<usize>();
        prop_assert!(found.windows(2).all(|t| apart(&t[0].parts) >= apart(&t[1].parts)));
        let found: BTreeSet<_> = found.into_iter().map(|b| (b.account, b.parts)).collect();
        prop_assert_eq!(found, truth);
    }
}

fn reach(
    from: u32,
    without: Option<u32>,
    deals: &impl Fn(u32, u32) -> bool,
    within: impl Fn(u32) -> bool,
) -> BTreeSet<u32> {
    let mut near = BTreeSet::from([from]);
    let mut open = vec![from];
    while let Some(a) = open.pop() {
        for b in (0..9).filter(|b| deals(a, *b) && Some(*b) != without && within(*b)) {
            if near.insert(b) {
                open.push(b);
            }
        }
    }
    near
}

#[test]
fn a_pattern_that_cannot_be_looked_for_is_refused() {
    let step = |from, to| Step {
        from,
        to,
        within: 9,
        share: (0, WHOLE),
        amount: (0, u128::MAX),
    };
    assert_eq!(Pattern::new(vec![], 9), Err(Unfit::Length));
    assert_eq!(Pattern::new(vec![step(0, 1); 9], 9), Err(Unfit::Length));
    assert_eq!(
        Pattern::new(vec![step(0, 1), step(1, 1)], 9),
        Err(Unfit::Step(1))
    );
    let apart = vec![step(0, 1), step(2, 3)];
    assert_eq!(Pattern::new(apart, 9), Err(Unfit::Apart(0)));
}
