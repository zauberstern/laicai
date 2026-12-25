//! The shapes of payments, held against a telling of the same rules that
//! keeps no index, takes no shortcut and shares no code with them.

use std::collections::{BTreeMap, BTreeSet};

use laicai_lens::shapes::{LONGEST, Late, Payment, Rules, Seen, Shape, Shapes, Traffic};
use proptest::prelude::*;

/// A payment in units of nothing in particular.
fn paid(time: u64, from: u32, to: u32, amount: u128) -> Payment {
    Payment {
        time,
        from,
        to,
        currency: 0,
        amount,
    }
}

const RULES: Rules = Rules {
    within: 100,
    spread_within: 100,
    longest_loop: 6,
    steps: 100_000,
};

/// What the last of `payments` completes.
fn last(rules: Rules, payments: &[Payment]) -> Seen {
    let mut shapes = Shapes::new(rules);
    payments
        .iter()
        .map(|p| shapes.pay(*p).expect("in order"))
        .last()
        .expect("at least one")
}

/// The rules told plainly: `past` in full, for every question.
mod plainly {
    use super::*;

    pub(crate) fn loops(rules: Rules, past: &[Payment], p: Payment) -> [u64; LONGEST + 1] {
        let mut ways = BTreeSet::new();
        let since = p.time.saturating_sub(rules.within);
        go(rules, past, p, since, &mut vec![p.to], &mut ways);
        let mut loops = [0; LONGEST + 1];
        for way in ways {
            loops[way.len()] += 1;
        }
        loops
    }

    /// Every sequence of accounts from the payee to the payer.
    fn go(
        rules: Rules,
        past: &[Payment],
        p: Payment,
        from: u64,
        way: &mut Vec<u32>,
        ways: &mut BTreeSet<Vec<u32>>,
    ) {
        if way.len() == rules.longest_loop {
            return;
        }
        for q in past {
            if q.from != way[way.len() - 1] || way.contains(&q.to) {
                continue;
            }
            if q.time < from || q.time >= p.time {
                continue;
            }
            way.push(q.to);
            if q.to == p.from {
                ways.insert(way.clone());
            } else {
                go(rules, past, p, q.time + 1, way, ways);
            }
            way.pop();
        }
    }

    pub(crate) fn spreads(rules: Rules, past: &[Payment], p: Payment) -> Vec<usize> {
        let since = p.time.saturating_sub(rules.spread_within);
        let mut through: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for first in past {
            for second in past.iter().chain([&p]) {
                let joined = first.to == second.from && second.to == p.to && first.from != p.to;
                let real = first.from != first.to && second.from != second.to;
                if joined && real && first.time >= since && first.time < second.time {
                    through.entry(first.from).or_default().insert(first.to);
                }
            }
        }
        let mut sizes: Vec<usize> = through
            .into_values()
            .filter(|over| over.contains(&p.from) && over.len() > 1)
            .map(|over| over.len())
            .collect();
        sizes.sort_unstable();
        sizes
    }

    pub(crate) fn gathered(rules: Rules, past: &[Payment], p: Payment) -> usize {
        let since = p.time.saturating_sub(rules.within);
        let (mut left, mut payers) = (p.amount, BTreeSet::new());
        for q in past.iter().rev() {
            let small = q.amount * 2 <= p.amount && q.currency == p.currency;
            let there = q.to == p.from && q.from != q.to && q.time >= since && q.time < p.time;
            if there && small && left > 0 {
                left = left.saturating_sub(q.amount);
                payers.insert(q.from);
            }
        }
        if left == 0 && payers.len() >= 3 {
            payers.len()
        } else {
            0
        }
    }

    /// Payments and parties of one side of an account.
    pub(crate) fn traffic(
        rules: Rules,
        past: &[Payment],
        p: Payment,
        end: impl Fn(&Payment) -> (u32, u32),
        account: u32,
    ) -> Traffic {
        let since = p.time.saturating_sub(rules.within);
        let there: Vec<&Payment> = past
            .iter()
            .filter(|q| q.time >= since && q.from != q.to && end(q).0 == account)
            .collect();
        let amounts = there
            .iter()
            .filter(|q| q.currency == p.currency)
            .map(|q| q.amount);
        Traffic {
            payments: there.len(),
            parties: there
                .iter()
                .map(|q| end(q).1)
                .collect::<BTreeSet<_>>()
                .len(),
            total: amounts.clone().sum(),
            largest: amounts.max().unwrap_or(0),
            times: there
                .first()
                .zip(there.last())
                .map(|(a, b)| (a.time, b.time)),
        }
    }
}

/// Holds one answer against the plain telling, and what it shows for it
/// against the payments themselves.
fn agrees(rules: Rules, past: &[Payment], p: Payment, seen: &Seen) {
    assert_eq!(seen.loops_to, rules.longest_loop);
    assert!(seen.spreads_whole && seen.gathered_whole && seen.traffic_whole);
    if p.from == p.to {
        assert_eq!((seen.loops, seen.gathered), ([0; LONGEST + 1], 0));
        return;
    }
    assert_eq!(seen.loops, plainly::loops(rules, past, p));
    assert_eq!(seen.spreads, plainly::spreads(rules, past, p));
    assert_eq!(seen.gathered, plainly::gathered(rules, past, p));
    let sides = [
        (seen.payer.0, p.from, true),
        (seen.payer.1, p.from, false),
        (seen.payee.0, p.to, true),
        (seen.payee.1, p.to, false),
    ];
    for (traffic, account, paying) in sides {
        let end = |q: &Payment| {
            if paying {
                (q.from, q.to)
            } else {
                (q.to, q.from)
            }
        };
        let plain = plainly::traffic(rules, past, p, end, account);
        assert_eq!(traffic, plain);
    }
    let again = past.iter().rfind(|q| (q.from, q.to) == (p.from, p.to));
    let again = again.map(|q| q.time);
    assert_eq!(
        seen.last_paid,
        again.filter(|t| *t >= p.time.saturating_sub(rules.within))
    );
    shown(rules, past, p, seen);
}

/// What is shown is there, and is the shape it is said to be.
fn shown(rules: Rules, past: &[Payment], p: Payment, seen: &Seen) {
    let at = |n: u64| past[usize::try_from(n).expect("small")];
    let shortest = (2..=LONGEST).find(|n| seen.loops[*n] > 0);
    let widest = seen.spreads.last().copied();
    let expected = [shortest, widest, Some(seen.gathered).filter(|g| *g > 0)];
    assert_eq!(seen.shapes.len(), expected.iter().flatten().count());
    for shape in &seen.shapes {
        match shape {
            Shape::Loop(numbers) => {
                assert_eq!(Some(numbers.len() + 1), shortest);
                let way: Vec<Payment> = numbers.iter().map(|n| at(*n)).chain([p]).collect();
                assert_eq!(way[0].from, p.to);
                assert!(way[0].time >= p.time.saturating_sub(rules.within));
                for pair in way.windows(2) {
                    assert_eq!(pair[0].to, pair[1].from);
                    assert!(pair[0].time < pair[1].time);
                }
            }
            Shape::Spread { source, legs } => {
                assert_eq!(Some(legs.len()), widest);
                for (i, (first, second)) in legs.iter().enumerate() {
                    let (first, second) = (at(*first), second.map_or(p, at));
                    assert_eq!((first.from, second.to), (*source, p.to));
                    assert_eq!(first.to, second.from);
                    assert!(first.time < second.time);
                    assert_eq!(i + 1 == legs.len(), second == p && legs[i].1.is_none());
                }
            }
            Shape::Gathering(numbers) => {
                let sum: u128 = numbers.iter().map(|n| at(*n).amount).sum();
                assert!(sum >= p.amount);
                assert!(numbers.iter().all(|n| at(*n).to == p.from));
            }
        }
    }
}

#[test]
fn money_that_comes_back_round_is_a_loop() {
    let round = [paid(1, 1, 2, 9), paid(2, 2, 3, 9), paid(3, 3, 1, 9)];
    let seen = last(RULES, &round);
    assert_eq!(seen.loops[3], 1);
    assert_eq!(seen.shapes, [Shape::Loop(vec![0, 1])]);
    // Out of order it did not come back: it was never there.
    let not = [paid(1, 2, 3, 9), paid(2, 1, 2, 9), paid(3, 3, 1, 9)];
    assert_eq!(last(RULES, &not).loops, [0; LONGEST + 1]);
    // Nor do payments of one moment follow each other.
    let at_once = [paid(1, 1, 2, 9), paid(1, 2, 3, 9), paid(2, 3, 1, 9)];
    assert_eq!(last(RULES, &at_once).loops, [0; LONGEST + 1]);
}

#[test]
fn several_payments_between_two_accounts_are_one_loop() {
    let twice = [
        paid(1, 1, 2, 9),
        paid(2, 1, 2, 9),
        paid(3, 2, 3, 9),
        paid(4, 2, 3, 9),
        paid(5, 3, 1, 9),
    ];
    assert_eq!(last(RULES, &twice).loops[3], 1);
}

#[test]
fn a_loop_is_as_long_as_the_rules_say_and_as_old_as_the_window() {
    let ring: Vec<Payment> = (0..6)
        .map(|i| paid(u64::from(i), i, (i + 1) % 6, 9))
        .collect();
    assert_eq!(last(RULES, &ring).loops[6], 1);
    let shorter = Rules {
        longest_loop: 5,
        ..RULES
    };
    assert_eq!(last(shorter, &ring).loops, [0; LONGEST + 1]);
    // The far edge of the window belongs to it.
    let edge = [paid(1, 1, 2, 9), paid(101, 2, 1, 9)];
    assert_eq!(last(RULES, &edge).loops[2], 1);
    let beyond = [paid(1, 1, 2, 9), paid(102, 2, 1, 9)];
    assert_eq!(last(RULES, &beyond).loops[2], 0);
}

#[test]
fn one_source_through_several_accounts_to_one_is_a_spread() {
    let spread = [
        paid(1, 1, 2, 9),
        paid(2, 1, 3, 9),
        paid(3, 2, 4, 9),
        paid(4, 3, 4, 9),
    ];
    let seen = last(RULES, &spread);
    assert_eq!(seen.spreads, [2]);
    let legs = vec![(0, Some(2)), (1, None)];
    assert_eq!(seen.shapes, [Shape::Spread { source: 1, legs }]);
    // An account that paid the target before it was paid passed nothing on.
    let before = [
        paid(1, 2, 4, 9),
        paid(2, 1, 2, 9),
        paid(3, 1, 3, 9),
        paid(4, 3, 4, 9),
    ];
    assert_eq!(last(RULES, &before).spreads, [0; 0]);
}

#[test]
fn small_payments_in_and_one_out_is_a_gathering() {
    let mut payments = vec![
        paid(1, 1, 9, 40),
        paid(2, 2, 9, 40),
        paid(3, 3, 9, 40),
        paid(4, 9, 5, 100),
    ];
    let seen = last(RULES, &payments);
    assert_eq!(seen.gathered, 3);
    assert_eq!(seen.shapes, [Shape::Gathering(vec![2, 1, 0])]);
    // One that is more than half of what went out is not one of many.
    payments[1].amount = 60;
    assert_eq!(last(RULES, &payments).gathered, 0);
    // What came in another currency did not pay for this.
    payments[1].amount = 40;
    payments[1].currency = 7;
    assert_eq!(last(RULES, &payments).gathered, 0);
}

#[test]
fn a_payment_from_before_the_last_is_not_taken() {
    let mut shapes = Shapes::new(RULES);
    shapes.pay(paid(5, 1, 2, 9)).expect("the first");
    assert_eq!(shapes.pay(paid(4, 2, 1, 9)), Err(Late { latest: 5 }));
    assert_eq!(shapes.added(), 1);
    assert_eq!(shapes.pay(paid(6, 2, 1, 9)).expect("later").loops[2], 1);
}

#[test]
fn asking_adds_nothing() {
    let mut shapes = Shapes::new(RULES);
    shapes.pay(paid(1, 1, 2, 9)).expect("the first");
    let asked = shapes.look(paid(2, 2, 1, 9)).expect("in order");
    assert_eq!(asked, shapes.look(paid(2, 2, 1, 9)).expect("in order"));
    assert_eq!(asked.loops[2], 1);
    assert_eq!(shapes.added(), 1);
    assert_eq!(shapes.pay(paid(3, 1, 2, 9)).expect("later").loops[2], 0);
}

/// A hub that pays and is paid by everybody, and a payment into the thick
/// of it.
#[test]
fn a_busy_account_costs_no_more_than_the_rules_allow_and_the_answer_says_so() {
    let mut shapes = Shapes::new(Rules {
        steps: 200,
        within: 100_000,
        spread_within: 100_000,
        ..RULES
    });
    let (hub, other) = (0, 1);
    let mut time = 0;
    for i in 0..2_000 {
        for (from, to) in [
            (hub, 10 + i),
            (10 + i, other),
            (other, 10 + i),
            (10 + i, hub),
        ] {
            time += 1;
            shapes.pay(paid(time, from, to, 1)).expect("in order");
        }
    }
    let quiet = shapes
        .look(paid(time + 1, other, hub, 1))
        .expect("in order");
    assert_eq!(quiet.loops_to, 2, "both ends are too busy for more");
    assert_eq!(quiet.loops, [0; LONGEST + 1]);
    assert!(!quiet.spreads_whole);
    // That the two paid each other is seen however busy they are.
    shapes.pay(paid(time + 1, hub, other, 1)).expect("in order");
    let seen = shapes
        .look(paid(time + 2, other, hub, 1))
        .expect("in order");
    assert_eq!((seen.loops[2], seen.loops_to), (1, 2));
}

/// Everything of a busy account leaves the window at once.
#[test]
fn what_is_too_much_to_forget_at_once_is_said_and_forgotten_in_time() {
    let mut shapes = Shapes::new(Rules { steps: 10, ..RULES });
    for i in 0..30 {
        shapes.pay(paid(1, 0, i + 1, 1)).expect("in order");
    }
    let mut whole = Vec::new();
    for _ in 0..4 {
        let seen = shapes.look(paid(1_000, 0, 50, 1)).expect("in order");
        whole.push(seen.traffic_whole);
        if seen.traffic_whole {
            assert_eq!((seen.payer.0.payments, seen.payer.0.parties), (0, 0));
        }
    }
    assert_eq!(whole.first(), Some(&false));
    assert_eq!(whole.last(), Some(&true));
}

fn streams() -> impl Strategy<Value = (Rules, Vec<Payment>)> {
    let payment = (0u64..4, 0u32..7, 0u32..7, 0u32..2, 1u128..12);
    let rules = (1u64..40, 0u64..40, 2usize..=LONGEST);
    (rules, prop::collection::vec(payment, 1..60)).prop_map(|((within, spread, longest), list)| {
        let rules = Rules {
            within,
            spread_within: spread.min(within),
            longest_loop: longest,
            steps: 10_000_000,
        };
        let mut time = 0;
        let payments = list
            .into_iter()
            .map(|(wait, from, to, currency, amount)| {
                time += wait;
                Payment {
                    time,
                    from,
                    to,
                    currency,
                    amount,
                }
            })
            .collect();
        (rules, payments)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn every_answer_is_the_one_the_rules_told_plainly_give((rules, payments) in streams()) {
        let mut shapes = Shapes::new(rules);
        for (i, p) in payments.iter().enumerate() {
            let seen = shapes.pay(*p).expect("in order");
            agrees(rules, &payments[..i], *p, &seen);
        }
    }

    /// With few steps an answer may be short of the truth, and then says
    /// so; what it does count is there.
    #[test]
    fn a_short_answer_says_so_and_never_too_much((rules, payments) in streams(), steps in 0usize..40) {
        let mut shapes = Shapes::new(Rules { steps, ..rules });
        for (i, p) in payments.iter().enumerate() {
            let seen = shapes.pay(*p).expect("in order");
            if p.from == p.to { continue; }
            let loops = plainly::loops(rules, &payments[..i], *p);
            for (n, count) in loops.iter().enumerate() {
                prop_assert!(seen.loops[n] <= *count);
                prop_assert!(n > seen.loops_to || seen.loops[n] == *count);
            }
            let spreads = plainly::spreads(rules, &payments[..i], *p);
            prop_assert!(seen.spreads.len() <= spreads.len());
            prop_assert!(seen.spreads.last() <= spreads.last());
            prop_assert!(!seen.spreads_whole || seen.spreads == spreads);
            let gathered = plainly::gathered(rules, &payments[..i], *p);
            prop_assert!(seen.gathered == gathered || (!seen.gathered_whole && seen.gathered == 0));
        }
    }
}

#[test]
fn a_spread_from_a_source_that_pays_thousands_is_shown_all_the_same() {
    let rules = Rules {
        within: 10_000,
        spread_within: 10_000,
        longest_loop: 4,
        steps: 100,
    };
    let mut shapes = Shapes::new(rules);
    let (source, target, ways) = (0, 1, [2, 3, 4]);
    for (i, way) in ways.into_iter().enumerate() {
        shapes.pay(paid(i as u64, source, way, 5)).unwrap();
    }
    for i in 0..3000 {
        shapes
            .add(paid(10 + u64::from(i), source, 100 + i, 5))
            .unwrap();
    }
    for (i, way) in ways.into_iter().enumerate().take(2) {
        shapes.pay(paid(4000 + i as u64, way, target, 5)).unwrap();
    }
    let seen = shapes.pay(paid(5000, 4, target, 5)).unwrap();
    assert!(seen.spreads_whole);
    let legs = vec![(0, Some(3003)), (1, Some(3004)), (2, None)];
    assert_eq!(seen.shapes, [Shape::Spread { source, legs }]);
}

#[test]
fn the_end_of_time_is_not_a_time() {
    let mut shapes = Shapes::new(Rules {
        within: 5,
        spread_within: 5,
        longest_loop: 4,
        steps: 100,
    });
    shapes.pay(paid(u64::MAX - 2, 0, 1, 5)).unwrap();
    assert!(shapes.pay(paid(u64::MAX, 1, 0, 5)).is_err());
    let seen = shapes.pay(paid(u64::MAX - 1, 1, 0, 5)).unwrap();
    assert_eq!(seen.loops[2], 1);
}

#[test]
fn of_two_spreads_the_wider_is_shown_whichever_is_read_first() {
    for (wide, narrow) in [(0, 1), (1, 0)] {
        let mut past = Vec::new();
        for source in [0, 1] {
            let ways = if source == wide { 2..6 } else { 4..6 };
            for way in ways {
                past.push(paid(past.len() as u64, source, way, 5));
            }
        }
        for way in 2..5 {
            past.push(paid(past.len() as u64, way, 9, 5));
        }
        let p = paid(50, 5, 9, 5);
        past.push(p);
        let seen = last(RULES, &past);
        assert_eq!(seen.spreads, [2, 4], "{narrow}");
        assert!(
            matches!(&seen.shapes[..], [Shape::Spread { source, legs }] if *source == wide && legs.len() == 4)
        );
    }
}

#[test]
fn more_money_than_a_number_holds_is_said_and_forgotten() {
    let mut shapes = Shapes::new(RULES);
    shapes.pay(paid(1, 0, 1, u128::MAX)).unwrap();
    shapes.pay(paid(50, 0, 1, 7)).unwrap();
    let both = shapes.look(paid(60, 0, 2, 1)).unwrap().payer.0;
    assert_eq!((both.total, both.largest), (u128::MAX, u128::MAX));
    let later = shapes.look(paid(120, 0, 2, 1)).unwrap().payer.0;
    assert_eq!(
        (later.total, later.largest, later.times),
        (7, 7, Some((50, 50)))
    );
}
