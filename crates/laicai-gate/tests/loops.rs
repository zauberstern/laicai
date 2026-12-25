//! Clearing around loops, held to a search that tries everything.

use laicai_gate::netting::{Clearing, Debt, Fault, Purse, Total, Unfit, clear, verify};
use proptest::prelude::*;

fn debt(from: u32, to: u32, amount: u64) -> Debt {
    Debt { from, to, amount }
}

fn purse(party: u32, cash: u64) -> Purse {
    Purse { party, cash }
}

fn cleared(parties: u32, debts: &[Debt], purses: &[Purse]) -> (Clearing, Total) {
    let clearing = clear(parties, debts, purses).expect("a fair question");
    let total = verify(parties, debts, purses, &clearing).expect("a proven answer");
    (clearing, total)
}

/// The most cancelled, and the least cash that does it, by trying every
/// amount of every debt.
fn tried(parties: u32, debts: &[Debt], purses: &[Purse]) -> Total {
    fn go(debts: &[Debt], purses: &[Purse], moved: &mut Vec<i64>, sum: u64, best: &mut Total) {
        let Some((d, rest)) = debts.split_first() else {
            // Whoever is let off more than it lets off pays the rest.
            let mut cash = 0;
            for (party, moved) in (0u32..).zip(moved.iter()) {
                let owed = u64::try_from(*moved).unwrap_or(0);
                let has = purses.iter().find(|p| p.party == party);
                if owed > has.map_or(0, |p| p.cash) {
                    return;
                }
                cash += owed;
            }
            if sum > best.cleared || sum == best.cleared && cash < best.cash {
                *best = Total { cleared: sum, cash };
            }
            return;
        };
        for amount in 0..=d.amount {
            let signed = i64::try_from(amount).unwrap();
            moved[d.from as usize] += signed;
            moved[d.to as usize] -= signed;
            go(rest, purses, moved, sum + amount, best);
            moved[d.from as usize] -= signed;
            moved[d.to as usize] += signed;
        }
    }
    let mut best = Total::default();
    go(debts, purses, &mut vec![0; parties as usize], 0, &mut best);
    best
}

#[test]
fn three_who_owe_each_other_ten_owe_nothing() {
    let debts = [debt(0, 1, 10), debt(1, 2, 10), debt(2, 0, 10)];
    let (clearing, total) = cleared(3, &debts, &[]);
    assert_eq!(clearing.cleared, [10, 10, 10]);
    assert_eq!(
        total,
        Total {
            cleared: 30,
            cash: 0
        }
    );
}

#[test]
fn the_larger_of_two_loops_through_one_debt_is_taken() {
    // 0 owes 1 five; the way back is one debt or two.
    let debts = [debt(0, 1, 5), debt(1, 0, 5), debt(1, 2, 5), debt(2, 0, 5)];
    let (clearing, total) = cleared(3, &debts, &[]);
    assert_eq!(clearing.cleared, [5, 0, 5, 5]);
    assert_eq!(total.cleared, 15);
}

#[test]
fn a_debt_on_no_loop_stays_and_a_little_cash_goes_all_the_way_down() {
    let debts = [debt(0, 1, 100), debt(1, 2, 100), debt(2, 3, 100)];
    assert_eq!(cleared(4, &debts, &[]).1, Total::default());
    let (clearing, total) = cleared(4, &debts, &[purse(0, 40)]);
    assert_eq!(clearing.cleared, [40, 40, 40]);
    assert_eq!(
        (clearing.paid, clearing.received),
        (vec![40], vec![0, 0, 0, 40])
    );
    assert_eq!(
        total,
        Total {
            cleared: 120,
            cash: 40
        }
    );
}

#[test]
fn no_cash_is_asked_for_that_a_loop_can_spare() {
    let debts = [debt(0, 1, 10), debt(1, 0, 10)];
    let (_, total) = cleared(2, &debts, &[purse(0, 10), purse(1, 10)]);
    assert_eq!(
        total,
        Total {
            cleared: 20,
            cash: 0
        }
    );
}

#[test]
fn a_question_that_makes_no_sense_is_refused() {
    let ok = debt(0, 1, 1);
    for bad in [debt(0, 0, 1), debt(0, 2, 1), debt(2, 0, 1), debt(0, 1, 0)] {
        assert_eq!(clear(2, &[ok, bad], &[]), Err(Unfit::Debt(1)));
    }
    for bad in [purse(2, 1), purse(1, 0), purse(0, 1)] {
        assert_eq!(clear(2, &[ok], &[purse(0, 1), bad]), Err(Unfit::Purse(1)));
    }
    let most = i64::MAX.unsigned_abs();
    assert_eq!(clear(2, &[ok, debt(0, 1, most)], &[]), Err(Unfit::TooMuch));
    let (_, total) = cleared(2, &[debt(0, 1, most / 2), debt(1, 0, most / 2)], &[]);
    assert_eq!(total.cleared, most - 1);
}

#[test]
fn nothing_owed_is_nothing_cleared() {
    assert_eq!(cleared(0, &[], &[]).1, Total::default());
    assert_eq!(cleared(3, &[], &[purse(1, 5)]).1, Total::default());
}

#[test]
fn a_ring_of_a_hundred_thousand_is_cleared() {
    // Deep enough that a search written as a recursion would fall over.
    let n = 100_000;
    let debts: Vec<Debt> = (0..n).map(|i| debt(i, (i + 1) % n, 7)).collect();
    assert_eq!(cleared(n, &debts, &[]).1.cleared, 700_000);
}

/// Every way of spoiling a proven answer by one unit is caught.
#[test]
fn an_answer_that_was_touched_is_not_believed() {
    let debts = [
        debt(0, 1, 9),
        debt(1, 2, 6),
        debt(2, 0, 8),
        debt(1, 3, 5),
        debt(3, 2, 4),
    ];
    let purses = [purse(1, 2)];
    let (good, total) = cleared(4, &debts, &purses);
    assert!(total.cash > 0);
    let mut spoilt = Vec::new();
    for at in 0..debts.len() {
        for up in [true, false] {
            let mut bad = good.clone();
            let amount = &mut bad.cleared[at];
            *amount = if up {
                *amount + 1
            } else {
                amount.wrapping_sub(1)
            };
            spoilt.push(bad);
        }
    }
    let mut bad = good.clone();
    bad.paid[0] += 1;
    spoilt.push(bad);
    for party in 0..4 {
        let mut bad = good.clone();
        bad.received[party] += 1;
        spoilt.push(bad);
    }
    for bad in spoilt {
        assert!(verify(4, &debts, &purses, &bad).is_err(), "{bad:?}");
    }
    let mut short = good.clone();
    short.certificate.levels.pop();
    assert_eq!(verify(4, &debts, &purses, &short), Err(Fault::Shape));
}

fn questions(most: u64) -> impl Strategy<Value = (u32, Vec<Debt>, Vec<Purse>)> {
    (2u32..6).prop_flat_map(move |n| {
        let one = (0..n, 1..n, 1..=most).prop_map(move |(from, on, amount)| Debt {
            from,
            to: (from + on) % n,
            amount,
        });
        let purses = proptest::collection::btree_map(0..n, 1..=most, 0..3);
        let purses = purses.prop_map(|p| p.into_iter().map(|(p, c)| purse(p, c)).collect());
        (Just(n), proptest::collection::vec(one, 0..8), purses)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// The answer is what trying everything finds, for debt and for cash.
    #[test]
    fn nothing_better_can_be_found_by_trying_everything((n, debts, purses) in questions(3)) {
        prop_assert_eq!(cleared(n, &debts, &purses).1, tried(n, &debts, &purses));
    }

    /// The checker believes nothing that trying everything can better,
    /// whatever the levels say.
    #[test]
    fn a_false_proof_is_not_believed(
        (n, debts, purses) in questions(2),
        amounts in proptest::collection::vec(0u64..3, 8),
        cash in proptest::collection::vec(0u64..3, 8),
        levels in proptest::collection::vec(-1i64..4, 6),
        raised in proptest::collection::vec(any::<bool>(), 6),
        keep in any::<bool>(),
    ) {
        let mut answer = cleared(n, &debts, &purses).0;
        answer.certificate.levels.copy_from_slice(&levels[..n as usize]);
        answer.certificate.raised.copy_from_slice(&raised[..n as usize]);
        answer.certificate.outside = levels[5];
        if !keep {
            for (to, from) in answer.cleared.iter_mut().zip(&amounts) { *to = *from; }
            for (to, from) in answer.paid.iter_mut().zip(&cash) { *to = *from; }
        }
        if let Ok(total) = verify(n, &debts, &purses, &answer) {
            prop_assert_eq!(total, tried(n, &debts, &purses));
        }
    }
}

/// A graph like real payments: a few parties deal with nearly everybody,
/// most with one or two, and amounts run from cents to millions.
fn crowd(seed: u64, parties: u32, debts: u64) -> Vec<Debt> {
    let mut state = seed;
    let mut draw = move |below: u64| {
        // SplitMix64, so that the same seed is the same graph everywhere.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ z >> 31) % below
    };
    let mut debts: Vec<Debt> = (0..debts)
        .map(|_| {
            let mut party = || {
                let within = u64::from(parties) >> draw(12);
                u32::try_from(draw(within.max(2))).unwrap()
            };
            let (from, to) = (party(), party());
            let size = 10u64.pow(u32::try_from(draw(9)).unwrap());
            debt(from, to, 1 + draw(size))
        })
        .collect();
    debts.retain(|d| d.from != d.to);
    debts
}

#[test]
fn a_crowd_is_cleared_and_the_proof_holds() {
    for seed in 0..150 {
        let parties = 20 + u32::try_from(seed % 7).unwrap() * 130;
        let debts = crowd(seed, parties, u64::from(parties) * (1 + seed % 4));
        let (_, none) = cleared(parties, &debts, &[]);
        let purses = [purse(1, 5_000), purse(7, 1 + seed * 1_000), purse(19, 40)];
        let (_, some) = cleared(parties, &debts, &purses);
        assert!(some.cleared >= none.cleared);
    }
}
