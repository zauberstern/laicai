//! What can settle together, held to a search that tries every answer.

use laicai_gate::paying::release::{
    Fault, Half, Pair, Payment, Question, Queue, Release, Unfit, release, verify,
};
use proptest::prelude::*;

fn queue(balance: i128) -> Queue {
    Queue {
        balance,
        ..Queue::default()
    }
}

fn pays(from: u32, to: u32, amount: u64) -> Payment {
    Payment {
        from,
        to,
        amount,
        urgent: false,
        half: Half::Not,
    }
}

fn ask(queues: &[Queue], payments: &[Payment]) -> Question {
    Question {
        queues: queues.to_vec(),
        pairs: Vec::new(),
        payments: payments.to_vec(),
    }
}

fn settled(question: &Question) -> Vec<bool> {
    let answer = release(question).expect("a question that makes sense");
    verify(question, &answer).expect("an answer that proves itself");
    answer.settles
}

#[test]
fn three_who_wait_for_each_other_settle_at_once_with_no_money() {
    let round = [pays(0, 1, 10), pays(1, 2, 10), pays(2, 0, 10)];
    assert_eq!(settled(&ask(&[queue(0); 3], &round)), [true; 3]);
}

#[test]
fn a_queue_goes_only_as_far_as_the_money_does() {
    // What nought has covers its first payment and not its second.
    let line = [pays(0, 1, 10), pays(0, 1, 10), pays(1, 2, 5)];
    let question = ask(&[queue(15), queue(0), queue(0)], &line);
    assert_eq!(settled(&question), [true, false, true]);
}

#[test]
fn a_small_payment_does_not_pass_a_large_one_before_it() {
    let line = [pays(0, 1, 100), pays(0, 1, 1)];
    assert_eq!(settled(&ask(&[queue(50), queue(0)], &line)), [false; 2]);
}

#[test]
fn what_is_kept_back_is_for_urgent_payments() {
    let mine = Queue {
        balance: 10,
        kept: 6,
        room: None,
    };
    let urgent = Payment {
        urgent: true,
        ..pays(0, 1, 7)
    };
    let question = ask(&[mine, queue(0)], &[urgent, pays(0, 1, 1)]);
    assert_eq!(settled(&question), [true, false]);
    let question = ask(&[mine, queue(0)], &[pays(0, 1, 4), pays(0, 1, 1)]);
    assert_eq!(settled(&question), [true, false]);
}

#[test]
fn a_limit_counts_what_comes_back() {
    let mut question = ask(
        &[queue(100), queue(0)],
        &[pays(0, 1, 30), pays(0, 1, 30), pays(1, 0, 20)],
    );
    question.pairs = vec![Pair {
        from: 0,
        to: 1,
        room: 40,
    }];
    assert_eq!(settled(&question), [true; 3]);
    question.pairs[0].room = 39;
    assert_eq!(settled(&question), [true, false, true]);
    question.pairs.clear();
    question.queues[0].room = Some(39);
    assert_eq!(settled(&question), [true, false, true]);
}

#[test]
fn a_limit_already_passed_holds_up_no_payment_it_is_not_about() {
    let mut question = ask(&[queue(9), queue(0), queue(0)], &[pays(0, 2, 5)]);
    question.pairs = vec![Pair {
        from: 0,
        to: 1,
        room: -3,
    }];
    assert_eq!(settled(&question), [true]);
}

#[test]
fn both_halves_of_a_trade_settle_or_neither() {
    let half = |from, to, amount, with| Payment {
        half: with,
        ..pays(from, to, amount)
    };
    // Queues 0 and 1 are in one asset, 2 and 3 are the same two in another.
    let trade = [half(0, 1, 10, Half::With(1)), half(3, 2, 7, Half::With(0))];
    let has = |a, b| ask(&[queue(a), queue(0), queue(0), queue(b)], &trade);
    assert_eq!(settled(&has(10, 7)), [true; 2]);
    assert_eq!(settled(&has(10, 6)), [false; 2]);
    assert_eq!(settled(&has(9, 7)), [false; 2]);
    let one = ask(&[queue(10), queue(0)], &[half(0, 1, 10, Half::Missing)]);
    assert_eq!(settled(&one), [false]);
}

#[test]
fn an_answer_that_could_go_further_or_cannot_be_done_is_seen_for_it() {
    let line = [pays(0, 1, 10), pays(0, 1, 10)];
    let question = ask(&[queue(15), queue(0)], &line);
    let answer = |settles: [bool; 2], taken_out: &[u32]| {
        let settles = settles.to_vec();
        let taken_out = taken_out.to_vec();
        verify(&question, &Release { settles, taken_out })
    };
    assert_eq!(answer([true, false], &[1]), Ok(1));
    assert_eq!(answer([false, false], &[1, 0]), Err(Fault::NotShort(0)));
    assert_eq!(answer([false, true], &[0]), Err(Fault::NotShort(0)));
    assert_eq!(answer([true, true], &[]), Err(Fault::Short(0)));
    assert_eq!(answer([true, false], &[]), Err(Fault::Shape));
    assert_eq!(answer([true, false], &[7]), Err(Fault::Shape));
    assert_eq!(
        verify(&question, &Release::default()),
        Err(Fault::Shape),
        "it is about other payments"
    );
}

/// There is money for it, and still more would go to one party than may.
#[test]
fn an_answer_that_goes_over_a_limit_is_seen_for_it() {
    let mut question = ask(&[queue(50), queue(0)], &[pays(0, 1, 10), pays(1, 0, 4)]);
    question.pairs = vec![Pair {
        from: 0,
        to: 1,
        room: 5,
    }];
    let both = Release {
        settles: vec![true, true],
        taken_out: vec![],
    };
    assert_eq!(verify(&question, &both), Err(Fault::Short(0)));
    // What comes back makes room.
    question.pairs[0].room = 6;
    assert_eq!(verify(&question, &both), Ok(2));
}

#[test]
fn a_question_that_makes_no_sense_is_refused() {
    let refused = |q: &Question| release(q).unwrap_err();
    let two = [queue(1), queue(1)];
    assert_eq!(refused(&ask(&[queue(-1)], &[])), Unfit::Queue(0));
    for bad in [pays(0, 0, 1), pays(0, 1, 0), pays(0, 2, 1), pays(2, 0, 1)] {
        assert_eq!(refused(&ask(&two, &[bad])), Unfit::Payment(0));
    }
    let lone = Payment {
        half: Half::With(1),
        ..pays(0, 1, 1)
    };
    assert_eq!(
        refused(&ask(&two, &[lone, pays(1, 0, 1)])),
        Unfit::Payment(0)
    );
    let late = Payment {
        urgent: true,
        ..pays(0, 1, 1)
    };
    assert_eq!(
        refused(&ask(&two, &[pays(0, 1, 1), late])),
        Unfit::Payment(1)
    );
    let mut question = ask(&two, &[]);
    let limit = Pair {
        from: 0,
        to: 1,
        room: 1,
    };
    question.pairs = vec![limit, limit];
    assert_eq!(refused(&question), Unfit::Pair(1));
}

/// Whether going `far` down each queue works, said as plainly as it can be.
fn works(question: &Question, far: &[usize]) -> bool {
    let mut so_far = vec![0; far.len()];
    let settles: Vec<bool> = question
        .payments
        .iter()
        .map(|p| {
            so_far[p.from as usize] += 1;
            so_far[p.from as usize] <= far[p.from as usize]
        })
        .collect();
    let sum = |of: &dyn Fn(&Payment) -> bool| -> i128 {
        let these = question.payments.iter().zip(&settles);
        these
            .filter(|(p, s)| **s && of(p))
            .map(|(p, _)| i128::from(p.amount))
            .sum()
    };
    let any = |of: &dyn Fn(&Payment) -> bool| {
        let mut these = question.payments.iter().zip(&settles);
        these.any(|(p, s)| *s && of(p))
    };
    let plain = |p: &Payment| p.half == Half::Not;
    let queues = (0..).zip(&question.queues).all(|(q, terms)| {
        let after = terms.balance + sum(&|p| p.to == q) - sum(&|p| p.from == q);
        let out = sum(&|p| p.from == q && plain(p)) - sum(&|p| p.to == q && plain(p));
        after >= 0
            && (!any(&|p| p.from == q && !p.urgent) || after >= terms.kept)
            && (!any(&|p| p.from == q && plain(p)) || terms.room.is_none_or(|r| out <= r))
    });
    let pairs = question.pairs.iter().all(|l| {
        let out = sum(&|p| (p.from, p.to) == (l.from, l.to) && plain(p));
        let back = sum(&|p| (p.from, p.to) == (l.to, l.from) && plain(p));
        out == 0 || out - back <= l.room
    });
    let halves = question.payments.iter().zip(&settles).all(|(p, s)| {
        !s || match p.half {
            Half::Not => true,
            Half::With(other) => settles[other as usize],
            Half::Missing => false,
        }
    });
    queues && pairs && halves
}

/// Every answer there is that works.
fn all_that_work(question: &Question) -> Vec<Vec<usize>> {
    let mut lengths = vec![0; question.queues.len()];
    for p in &question.payments {
        lengths[p.from as usize] += 1;
    }
    let mut all = vec![vec![]];
    for length in lengths {
        all = all
            .into_iter()
            .flat_map(|far: Vec<usize>| (0..=length).map(move |n| [far.clone(), vec![n]].concat()))
            .collect();
    }
    all.retain(|far| works(question, far));
    all
}

/// Four queues, two assets of two parties each or one of four, with limits
/// and halves of trades strewn in.
fn questions() -> impl Strategy<Value = Question> {
    let one = (0i128..12, 0i128..5, prop::option::of(-2i128..8));
    let queues = prop::collection::vec(one, 4);
    let payment = (0u32..4, 0u32..4, 1u64..10, any::<bool>(), 0u8..6);
    let payments = prop::collection::vec(payment, 0..9);
    let limit = (0u32..4, 0u32..4, -3i128..9);
    let limits = prop::collection::vec(limit, 0..4);
    (queues, payments, limits).prop_map(|(queues, payments, limits)| {
        let mut question = Question::default();
        for (balance, kept, room) in queues {
            question.queues.push(Queue {
                balance,
                kept,
                room,
            });
        }
        let mut payments: Vec<_> = payments.into_iter().filter(|p| p.0 != p.1).collect();
        payments.sort_by_key(|p| !p.3);
        let mut waits: Option<u32> = None;
        for (here, (from, to, amount, urgent, kind)) in (0..).zip(payments) {
            let half = match (kind, waits) {
                (0, _) => Half::Missing,
                (1 | 2, None) => {
                    waits = Some(here);
                    Half::Missing
                }
                (1 | 2, Some(other)) => {
                    waits = None;
                    question.payments[other as usize].half = Half::With(here);
                    Half::With(other)
                }
                _ => Half::Not,
            };
            question.payments.push(Payment {
                from,
                to,
                amount,
                urgent,
                half,
            });
        }
        for (from, to, room) in limits {
            let there = question.pairs.iter().any(|p| (p.from, p.to) == (from, to));
            if from != to && !there {
                question.pairs.push(Pair { from, to, room });
            }
        }
        question
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    /// Tried against every answer there is: what is released works, and no
    /// answer that works goes further down any queue.
    #[test]
    fn nothing_that_works_goes_further_down_any_queue(question in questions()) {
        let settles = settled(&question);
        let mut far = vec![0; question.queues.len()];
        for (p, s) in question.payments.iter().zip(&settles) {
            far[p.from as usize] += usize::from(*s);
        }
        prop_assert!(works(&question, &far));
        for other in all_that_work(&question) {
            prop_assert!(other.iter().zip(&far).all(|(o, f)| o <= f), "{other:?} against {far:?}");
        }
    }

    /// Whatever is changed in a proof, the checker lets through nothing but
    /// the one right answer.
    #[test]
    fn a_changed_proof_never_passes_a_wrong_answer(
        question in questions(),
        flips in prop::collection::vec(0usize..9, 1..3),
        cut in 0usize..9,
    ) {
        let right = release(&question).unwrap();
        let mut wrong = right.clone();
        for flip in flips {
            if let Some(settles) = wrong.settles.get_mut(flip) {
                *settles = !*settles;
            }
        }
        wrong.taken_out.truncate(cut);
        for (here, settles) in (0u32..).zip(&wrong.settles) {
            if !settles && !wrong.taken_out.contains(&here) {
                wrong.taken_out.push(here);
            }
        }
        if verify(&question, &wrong).is_ok() {
            prop_assert_eq!(wrong.settles, right.settles);
        }
    }
}
