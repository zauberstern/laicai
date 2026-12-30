//! Oldest debts first, the fewest payments for the rest, and who fails with
//! whom, each held to a search that tries everything.

use std::collections::BTreeMap;

use laicai_gate::netting::{
    Clearing, Debt, Fault, clear, fails, just_enough, oldest_first, settle, verify_oldest,
};
use proptest::prelude::*;

fn debt(from: u32, to: u32, amount: u64) -> Debt {
    Debt { from, to, amount }
}

/// Every fair way to cancel some of `debts`.
fn fair(parties: u32, debts: &[Debt]) -> Vec<Vec<u64>> {
    let mut all = vec![Vec::new()];
    for d in debts {
        all = all
            .into_iter()
            .flat_map(|c: Vec<u64>| (0..=d.amount).map(move |a| [&c[..], &[a]].concat()))
            .collect();
    }
    all.retain(|cleared| {
        let mut moved = vec![0i64; parties as usize];
        for (d, c) in debts.iter().zip(cleared) {
            moved[d.from as usize] += i64::try_from(*c).unwrap();
            moved[d.to as usize] -= i64::try_from(*c).unwrap();
        }
        moved.iter().all(|m| *m == 0)
    });
    all
}

fn aged(cleared: &[u64], days: &[u32]) -> (u64, u64) {
    let old = cleared.iter().zip(days).map(|(c, d)| c * u64::from(*d));
    (cleared.iter().sum(), old.sum())
}

fn debts(n: u32, most: u64, many: usize) -> impl Strategy<Value = Vec<(Debt, u32)>> {
    let one = (0..n, 1..n, 1..=most, 0u32..5);
    let one =
        one.prop_map(move |(from, by, amount, days)| (debt(from, (from + by) % n, amount), days));
    prop::collection::vec(one, 0..many)
}

/// The most even groups, with each party in a group of its own or in one
/// there is already.
fn groups(rest: &[i128], sums: &mut Vec<i128>) -> usize {
    let Some((one, rest)) = rest.split_first() else {
        let even = sums.iter().all(|s| *s == 0);
        return if even { sums.len() } else { 0 };
    };
    let mut most = 0;
    for at in 0..sums.len() {
        sums[at] += one;
        most = most.max(groups(rest, sums));
        sums[at] -= one;
    }
    sums.push(*one);
    most = most.max(groups(rest, sums));
    sums.pop();
    most
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    #[test]
    fn no_other_way_to_cancel_the_most_cancels_older_debts(owed in debts(4, 2, 8)) {
        let (debts, days): (Vec<Debt>, Vec<u32>) = owed.into_iter().unzip();
        let mut clearing = clear(4, &debts, &[]).unwrap();
        let seconds = oldest_first(4, &debts, &days, &mut clearing).unwrap();
        prop_assert!(verify_oldest(4, &debts, &days, &clearing, &seconds).is_ok());
        let all = fair(4, &debts);
        let best = all.iter().map(|c| aged(c, &days)).max().unwrap();
        prop_assert_eq!(aged(&clearing.cleared, &days), best);
        // The proof holds for every clearing as good, and for no other.
        for cleared in all {
            let good = aged(&cleared, &days) == best;
            let other = Clearing { cleared, ..clearing.clone() };
            let believed = verify_oldest(4, &debts, &days, &other, &seconds).is_ok();
            prop_assert_eq!(believed, good);
        }
    }

    #[test]
    fn nobody_settles_with_fewer_payments(net in prop::collection::vec(-4i128..5, 1..8)) {
        let mut net: BTreeMap<u32, i128> = (0u32..).zip(net).collect();
        net.insert(9, -net.values().sum::<i128>());
        let settled = settle(&net).unwrap();
        let mut left = net.clone();
        for p in &settled.payments {
            prop_assert!(p.amount > 0 && net[&p.from] > 0 && net[&p.to] < 0);
            *left.get_mut(&p.from).unwrap() -= i128::from(p.amount);
            *left.get_mut(&p.to).unwrap() += i128::from(p.amount);
        }
        prop_assert!(left.values().all(|n| *n == 0));
        let open: Vec<i128> = net.into_values().filter(|n| *n != 0).collect();
        let fewest = open.len() - groups(&open, &mut Vec::new());
        prop_assert_eq!(settled.payments.len(), fewest);
        prop_assert_eq!(settled.at_least, fewest);
    }

    #[test]
    fn whoever_is_said_to_fail_does_and_nobody_else(
        owed in debts(4, 3, 6),
        own in prop::collection::vec(0u64..3, 4),
    ) {
        let debts: Vec<Debt> = owed.into_iter().map(|(d, _)| d).collect();
        let found = fails(4, &debts, &own, &[0]).unwrap();
        prop_assert!(found.whole);
        let owes: Vec<u64> = (0..4).map(|p| {
            debts.iter().filter(|d| d.from == p).map(|d| d.amount).sum()
        }).collect();
        let gets = |pays: &[u64], party: u32| -> u64 {
            let to = debts.iter().filter(|d| d.to == party && owes[d.from as usize] > 0);
            to.map(|d| (d.amount * pays[d.from as usize]).div_ceil(owes[d.from as usize])).sum()
        };
        // Of all payments at which everybody pays all they owe or all they
        // have, the greatest.
        let mut greatest = [0u64; 4];
        for a in 0..=owes[1] { for b in 0..=owes[2] { for c in 0..=owes[3] {
            let pays = [0, a, b, c];
            let rest = (1u32..4).all(|p| {
                let at = p as usize;
                pays[at] == owes[at].min(own[at] + gets(&pays, p))
            });
            if rest {
                for (most, pays) in greatest.iter_mut().zip(pays) {
                    *most = (*most).max(pays);
                }
            }
        }}}
        for party in 1u32..4 {
            let at = party as usize;
            let pays = found.cannot_pay.get(&party).copied().unwrap_or(owes[at]);
            prop_assert_eq!(pays, greatest[at]);
        }
        for party in 0u32..4 {
            let all: u64 = debts.iter().filter(|d| d.to == party).map(|d| d.amount).sum();
            let lost = found.lost.get(&party).copied().unwrap_or(0);
            prop_assert_eq!(all - lost, gets(&greatest, party));
        }
    }
}

#[test]
fn the_older_of_two_loops_goes_and_a_worse_choice_is_not_believed() {
    // One debt that two equal loops need.
    let debts = [debt(0, 1, 5), debt(1, 0, 5), debt(1, 0, 5)];
    for (days, cleared) in [([0, 9, 1], [5, 5, 0]), ([0, 1, 9], [5, 0, 5])] {
        let mut clearing = clear(2, &debts, &[]).unwrap();
        let seconds = oldest_first(2, &debts, &days, &mut clearing).unwrap();
        assert_eq!(clearing.cleared, cleared);
        clearing.cleared.swap(1, 2);
        let refused = verify_oldest(2, &debts, &days, &clearing, &seconds);
        assert!(matches!(refused, Err(Fault::DebtUnproven(1 | 2))));
        let refused = verify_oldest(2, &debts, &days, &clearing, &seconds[..1]);
        assert_eq!(refused, Err(Fault::Shape));
    }
}

#[test]
fn what_does_not_add_up_is_not_settled_and_many_have_a_bound() {
    assert_eq!(settle(&BTreeMap::from([(1, 5), (2, -4)])), None);
    // Sixty who owe one, two, three and so on, and one who is owed it all:
    // each has to pay, so there is nothing to look for.
    let mut net: BTreeMap<u32, i128> = (1..=60).map(|p| (p, i128::from(p))).collect();
    net.insert(99, -1_830);
    let settled = settle(&net).unwrap();
    assert_eq!((settled.payments.len(), settled.at_least), (60, 60));
}

#[test]
fn a_failure_goes_as_far_as_the_money_was_only_passing_through() {
    // 0 owes 1 owes 2 owes 3, and 2 has something put by.
    let debts = [debt(0, 1, 100), debt(1, 2, 100), debt(2, 3, 100)];
    assert_eq!(just_enough(4, &debts), [100, 0, 0, 0]);
    let found = fails(4, &debts, &[100, 0, 60, 0], &[0]).unwrap();
    assert_eq!(found.cannot_pay, BTreeMap::from([(1, 0), (2, 60)]));
    assert_eq!(found.lost, BTreeMap::from([(1, 100), (2, 100), (3, 40)]));
}

#[test]
fn the_largest_amounts_are_settled_and_larger_ones_refused() {
    // Each fits by itself, and no two of a side do together.
    let e = |n: i128| n * 1_000_000_000_000_000_000;
    let net = BTreeMap::from([(1, e(6)), (2, e(7)), (3, e(-5)), (4, e(-4)), (5, e(-4))]);
    let settled = settle(&net).unwrap();
    assert_eq!((settled.payments.len(), settled.at_least), (4, 4));
    let max = i128::from(u64::MAX);
    let two = settle(&BTreeMap::from([(1, max), (2, -max)])).unwrap();
    assert_eq!(two.payments[0].amount, u64::MAX);
    assert_eq!(settle(&BTreeMap::from([(1, max + 1), (2, -max - 1)])), None);
}

#[test]
fn what_rounding_hides_is_said() {
    // 1 owes ninety-nine others a unit each, and gets one of ninety-nine.
    let mut debts = vec![debt(0, 1, 98), debt(2, 1, 1)];
    debts.extend((3..102).map(|to| debt(1, to, 1)));
    let own = just_enough(102, &debts);
    let found = fails(102, &debts, &own, &[0]).unwrap();
    assert_eq!(found.cannot_pay, BTreeMap::from([(1, 1)]));
    // The one unit there is is less than one for each of them.
    assert_eq!(
        (found.lost.values().sum::<u64>(), found.at_most),
        (98, 98 + 99)
    );
    assert!(found.whole);

    // 1 and 2 owe each other the same, and 1 a unit more that it does not
    // get. Going round, that unit takes all of it.
    let much = 9_999_999;
    let debts = [
        debt(3, 1, 1),
        debt(1, 2, much),
        debt(1, 0, 1),
        debt(2, 1, much),
    ];
    let own = just_enough(4, &debts);
    let found = fails(4, &debts, &own, &[3]).unwrap();
    assert!(!found.whole);
    let debts = [debt(3, 1, 1), debt(1, 2, 99), debt(1, 0, 1), debt(2, 1, 99)];
    let found = fails(4, &debts, &just_enough(4, &debts), &[3]).unwrap();
    assert_eq!((found.whole, found.at_most), (true, 200));
}
