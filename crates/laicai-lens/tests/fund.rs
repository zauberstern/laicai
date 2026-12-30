//! Which account pays which bill, against every way of paying them.

use laicai_lens::fund::{Bill, Comes, DAYS, Move, No, Question, Way, plan};
use proptest::prelude::*;

/// The least it can cost, or that it cannot be done: day by day, every
/// amount along every move and way.
fn tried(q: &Question) -> Option<u128> {
    type State = (Vec<u64>, Vec<(u32, u32, u64)>, Vec<u64>);
    let last = q.bills.iter().map(|b| b.due).max().unwrap_or(0);
    let owed: Vec<u64> = q.bills.iter().map(|b| b.amount).collect();
    let mut states: std::collections::BTreeMap<State, u128> =
        [((vec![0; q.pots as usize], Vec::new(), owed), 0)].into();
    for day in 0..=last {
        let mut now = std::collections::BTreeMap::new();
        for ((mut pots, mut coming, owed), cost) in states {
            for c in q.comes.iter().filter(|c| c.day == day) {
                pots[c.pot as usize] += c.amount;
            }
            coming.retain(|(pot, on, amount)| {
                if *on == day {
                    pots[*pot as usize] += amount;
                }
                *on != day
            });
            // What was sent at once and what took a day are the same by now.
            let known = now.entry((pots, coming, owed)).or_insert(cost);
            *known = (*known).min(cost);
        }
        // A move that takes no time may be followed by another.
        for _ in 0..3 {
            for m in &q.moves {
                let mut next = now.clone();
                for ((pots, coming, owed), cost) in &now {
                    for amount in 1..=pots[m.from as usize] {
                        let (mut pots, mut coming) = (pots.clone(), coming.clone());
                        pots[m.from as usize] -= amount;
                        if m.days == 0 {
                            pots[m.to as usize] += amount;
                        } else {
                            coming.push((m.to, day + m.days, amount));
                            coming.sort_unstable();
                        }
                        let cost = cost + u128::from(m.cost * amount);
                        let known = next.entry((pots, coming, owed.clone())).or_insert(cost);
                        *known = (*known).min(cost);
                    }
                }
                now = next;
            }
        }
        for w in q
            .ways
            .iter()
            .filter(|w| q.bills[w.bill as usize].due == day)
        {
            let mut next = now.clone();
            for ((pots, coming, owed), cost) in &now {
                let most = pots[w.pot as usize].min(owed[w.bill as usize]);
                for amount in 1..=most {
                    let (mut pots, mut owed) = (pots.clone(), owed.clone());
                    pots[w.pot as usize] -= amount;
                    owed[w.bill as usize] -= amount;
                    let cost = cost + u128::from(w.cost * amount);
                    let known = next.entry((pots, coming.clone(), owed)).or_insert(cost);
                    *known = (*known).min(cost);
                }
            }
            now = next;
        }
        let paid = |owed: &[u64]| {
            q.bills
                .iter()
                .zip(owed)
                .all(|(b, o)| b.due > day || *o == 0)
        };
        now.retain(|(_, _, owed), _| paid(owed));
        states = now;
    }
    states.into_values().min()
}

fn question() -> impl Strategy<Value = Question> {
    let comes =
        (0u32..3, 0u32..3, 1u64..3).prop_map(|(pot, day, amount)| Comes { pot, day, amount });
    let bill = (1u64..3, 0u32..3).prop_map(|(amount, due)| Bill { amount, due });
    let way = (0u32..3, 0u32..2, 0u64..4).prop_map(|(pot, bill, cost)| Way { pot, bill, cost });
    let step = (0u32..3, 1u32..3, 0u32..2, 0u64..3).prop_map(|(from, by, days, cost)| Move {
        from,
        to: (from + by) % 3,
        days,
        cost,
    });
    (
        prop::collection::vec(comes, 0..4),
        prop::collection::vec(bill, 2),
        prop::collection::vec(way, 0..5),
        prop::collection::vec(step, 0..3),
    )
        .prop_map(|(comes, bills, ways, moves)| Question {
            pots: 3,
            comes,
            bills,
            ways,
            moves,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn a_plan_is_the_cheapest_and_no_means_no(q in question()) {
        match plan(&q) {
            Ok(plan) => prop_assert_eq!(Some(plan.cost), tried(&q)),
            Err(No::Short(short)) => {
                prop_assert_eq!(tried(&q), None);
                prop_assert!(short.have < short.need);
                // The bills it names cannot be paid even with no others.
                let only = |b: u32| short.bills.iter().position(|s| *s == b as usize);
                let ways = q.ways.iter().filter_map(|w| {
                    let bill = u32::try_from(only(w.bill)?).unwrap();
                    Some(Way { bill, ..*w })
                });
                let alone = Question {
                    bills: short.bills.iter().map(|b| q.bills[*b]).collect(),
                    ways: ways.collect(),
                    ..q.clone()
                };
                prop_assert_eq!(tried(&alone), None);
            }
            Err(other) => prop_assert!(false, "{other:?}"),
        }
    }
}

fn two_calls() -> Question {
    Question {
        pots: 2,
        comes: vec![
            Comes {
                pot: 0,
                day: 0,
                amount: 100,
            },
            Comes {
                pot: 1,
                day: 0,
                amount: 50,
            },
            Comes {
                pot: 1,
                day: 5,
                amount: 500,
            },
        ],
        bills: vec![
            Bill {
                amount: 120,
                due: 3,
            },
            Bill { amount: 30, due: 9 },
        ],
        ways: vec![
            Way {
                pot: 0,
                bill: 0,
                cost: 0,
            },
            Way {
                pot: 1,
                bill: 1,
                cost: 0,
            },
        ],
        moves: vec![Move {
            from: 1,
            to: 0,
            days: 2,
            cost: 10,
        }],
    }
}

#[test]
fn money_is_moved_early_enough_and_no_more_than_needed() {
    let plan = plan(&two_calls()).unwrap();
    assert_eq!(plan.pays, [(0, 120), (1, 30)]);
    assert_eq!(plan.cost, 200);
    assert_eq!(plan.moved.iter().map(|(_, _, a)| a).sum::<u64>(), 20);
    assert!(plan.moved.iter().all(|(_, day, _)| *day <= 1));
}

#[test]
fn who_is_short_is_named_and_nobody_else() {
    let mut q = two_calls();
    q.bills[0].amount = 170;
    let Err(No::Short(short)) = plan(&q) else {
        panic!("150 cannot pay 170");
    };
    assert_eq!((short.bills, short.need, short.have), (vec![0], 170, 150));
}

#[test]
fn a_question_that_makes_no_sense_is_refused() {
    let with = |change: fn(&mut Question)| {
        let mut q = two_calls();
        change(&mut q);
        plan(&q).unwrap_err()
    };
    assert_eq!(with(|q| q.comes[1].pot = 2), No::Comes(1));
    assert_eq!(with(|q| q.comes[1].day = DAYS + 1), No::Comes(1));
    assert_eq!(with(|q| q.bills[1].amount = 0), No::Bill(1));
    assert_eq!(with(|q| q.bills[1].due = DAYS + 1), No::Bill(1));
    assert_eq!(with(|q| q.ways[1].bill = 2), No::Way(1));
    assert_eq!(with(|q| q.ways[1].pot = 2), No::Way(1));
    assert_eq!(with(|q| q.moves[0].to = 1), No::Move(0));
    assert_eq!(with(|q| q.moves[0].days = DAYS + 1), No::Move(0));
    assert_eq!(with(|q| q.comes[0].amount = u64::MAX / 4), No::TooMuch);
    let none = Question::default();
    assert_eq!(plan(&none).unwrap().cost, 0);
}
