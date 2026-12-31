//! Clearing around loops, held to a search that tries everything.

use laicai_gate::netting::{
    Certificate, Clearing, Debt, Fault, Part, Purse, Total, Unfit, Unsplit, clear, lend, reach,
    split, verify,
};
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

/// Every way of counting up to and including each of `most`.
fn counts(most: &[u64]) -> Vec<Vec<u64>> {
    let mut all = vec![Vec::new()];
    for most in most {
        let longer = |c: &Vec<u64>| (0..=*most).map(|n| [&c[..], &[n]].concat()).collect();
        all = all.iter().flat_map::<Vec<_>, _>(longer).collect();
    }
    all
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Every answer there is to a small question, those that cancel too much
    /// or take too much cash among them, with every proof there is of it on
    /// four levels: only the best answers have one that is believed.
    #[test]
    fn no_proof_at_all_makes_a_worse_answer_believed(
        ends in proptest::collection::vec((0u32..3, 1u32..3, 1u64..3), 1..4),
        payer in 0u32..3,
        cash in 0u64..3,
    ) {
        let debts: Vec<Debt> = ends.iter().map(|(a, on, n)| debt(*a, (a + on) % 3, *n)).collect();
        let purses: Vec<Purse> = [purse(payer, cash)].into_iter().filter(|p| p.cash > 0).collect();
        let best = tried(3, &debts, &purses);
        let proofs: Vec<Certificate> = counts(&[3, 3, 3, 7])
            .into_iter()
            .map(|c| Certificate {
                levels: vec![1, i64::try_from(c[0]).unwrap(), i64::try_from(c[1]).unwrap()],
                outside: i64::try_from(c[2]).unwrap(),
                raised: (0..3).map(|bit| c[3] >> bit & 1 == 1).collect(),
            })
            .collect();
        let most: Vec<u64> = debts.iter().map(|d| d.amount).chain(purses.iter().map(|p| p.cash)).collect();
        let too_many: Vec<u64> = most.iter().map(|m| m + 1).collect();
        for amounts in counts(&too_many) {
            let (cancelled, paid) = amounts.split_at(debts.len());
            // Whoever lets off more than it is let off is paid the rest.
            let mut rest = [0i64; 3];
            for (d, n) in debts.iter().zip(cancelled) {
                rest[d.from as usize] -= i64::try_from(*n).unwrap();
                rest[d.to as usize] += i64::try_from(*n).unwrap();
            }
            for (p, n) in purses.iter().zip(paid) {
                rest[p.party as usize] += i64::try_from(*n).unwrap();
            }
            let Ok(received) = rest.iter().map(|r| u64::try_from(*r)).collect::<Result<Vec<_>, _>>() else {
                continue;
            };
            let total = Total { cleared: cancelled.iter().sum(), cash: paid.iter().sum() };
            if total == best && amounts.iter().zip(&most).all(|(n, most)| n <= most) {
                continue;
            }
            let mut answer = Clearing {
                cleared: cancelled.to_vec(),
                paid: paid.to_vec(),
                received: if purses.is_empty() { Vec::new() } else { received },
                certificate: Certificate::default(),
            };
            for proof in &proofs {
                answer.certificate.clone_from(proof);
                let said = verify(3, &debts, &purses, &answer);
                prop_assert!(said.is_err(), "{:?}", answer);
            }
        }
    }
}

#[test]
fn an_answer_of_another_shape_or_to_no_question_is_refused() {
    let debts = [debt(0, 1, 9), debt(1, 2, 6), debt(2, 0, 8)];
    let purses = [purse(1, 2)];
    let (good, _) = cleared(3, &debts, &purses);
    let spoil: [fn(&mut Clearing); 5] = [
        |c| c.cleared.push(0),
        |c| c.paid.push(0),
        |c| c.received.push(0),
        |c| c.certificate.levels.push(0),
        |c| c.certificate.raised.push(false),
    ];
    for spoil in spoil {
        let mut bad = good.clone();
        spoil(&mut bad);
        assert_eq!(verify(3, &debts, &purses, &bad), Err(Fault::Shape));
    }
    // Cash that is paid out where nobody brings any.
    let (mut bad, _) = cleared(3, &debts, &[]);
    bad.received = vec![0; 3];
    assert_eq!(verify(3, &debts, &[], &bad), Err(Fault::Shape));
    // The checker asks for itself whether the question makes sense.
    let twice = [purse(1, 2), purse(1, 2)];
    let said = verify(3, &debts, &twice, &good);
    assert_eq!(said, Err(Fault::Unfit(Unfit::Purse(1))));
    let to_self = [debts[0], debts[1], debt(2, 2, 8)];
    let said = verify(3, &to_self, &purses, &good);
    assert_eq!(said, Err(Fault::Unfit(Unfit::Debt(2))));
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

/// How many transfers a part takes in a book, counted the long way: one to
/// settle what it cancels of a debt and one more to reserve what is left,
/// one for a party to set its sides off, and one for cash each way. Takes
/// what it cancels off `left`.
fn transfers(part: &Part, debts: &[Debt], purses: &[Purse], left: &mut [u64]) -> usize {
    let mut sides = std::collections::BTreeMap::<u32, [u64; 3]>::new();
    let mut count = 0;
    for (at, cancelled) in &part.cleared {
        let at = *at as usize;
        count += 1 + usize::from(*cancelled < left[at]);
        left[at] -= cancelled;
        sides.entry(debts[at].from).or_default()[0] += cancelled;
    }
    for (at, paid) in &part.paid {
        sides.entry(purses[*at as usize].party).or_default()[1] += paid;
    }
    for (party, received) in &part.received {
        sides.entry(*party).or_default()[2] += received;
    }
    let legs = |[let_off, pays, is_paid]: [u64; 3]| {
        usize::from(let_off > pays) + usize::from(pays > 0) + usize::from(is_paid > 0)
    };
    count + sides.into_values().map(legs).sum::<usize>()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// However small the chains have to be: the parts of a clearing cancel
    /// and pay what it does and nothing else, each of them moves nobody,
    /// and none is longer than was asked. Only a single loop that is too
    /// long is turned down.
    #[test]
    fn a_clearing_in_parts_is_the_clearing_and_every_part_is_fair(
        ends in proptest::collection::vec((0u32..7, 1u32..7, 1u64..30), 1..30),
        cash in proptest::collection::btree_map(0u32..7, 1u64..40, 0..3),
        limit in 2usize..40,
    ) {
        let debts: Vec<Debt> = ends.iter().map(|(a, on, n)| debt(*a, (a + on) % 7, *n)).collect();
        let purses: Vec<Purse> = cash.into_iter().map(|(party, cash)| purse(party, cash)).collect();
        let (clearing, _) = cleared(7, &debts, &purses);
        let parts = match split(7, &debts, &purses, &clearing, limit) {
            Ok(parts) => parts,
            Err(Unsplit::Loop(length)) => {
                prop_assert!(length > limit);
                // Given room, it is split, and then some loop is that long.
                let roomy = split(7, &debts, &purses, &clearing, 1000).unwrap();
                prop_assert_eq!(roomy.len(), 1);
                return Ok(());
            }
            Err(Unsplit::Uneven) => panic!("a proven clearing moves nobody"),
        };
        prop_assert_eq!(&parts, &split(7, &debts, &purses, &clearing, limit).unwrap());
        let mut sum = Clearing {
            cleared: vec![0; debts.len()],
            paid: vec![0; purses.len()],
            received: vec![0; clearing.received.len()],
            ..Clearing::default()
        };
        let mut left: Vec<u64> = debts.iter().map(|d| d.amount).collect();
        for part in &parts {
            let mut moved = [0i128; 7];
            for (at, cancelled) in &part.cleared {
                let d = debts[*at as usize];
                prop_assert!(*cancelled > 0);
                sum.cleared[*at as usize] += cancelled;
                moved[d.from as usize] += i128::from(*cancelled);
                moved[d.to as usize] -= i128::from(*cancelled);
            }
            for (at, paid) in &part.paid {
                sum.paid[*at as usize] += paid;
                moved[purses[*at as usize].party as usize] -= i128::from(*paid);
            }
            for (party, received) in &part.received {
                sum.received[*party as usize] += received;
                moved[*party as usize] += i128::from(*received);
            }
            prop_assert_eq!(moved, [0; 7], "a part moves somebody: {:?}", part);
            let length = transfers(part, &debts, &purses, &mut left);
            prop_assert!(length <= limit, "{} transfers in {:?}", length, part);
            prop_assert!(length > 0);
        }
        prop_assert_eq!(&sum.cleared, &clearing.cleared);
        prop_assert_eq!(&sum.paid, &clearing.paid);
        prop_assert_eq!(&sum.received, &clearing.received);
    }
}

#[test]
fn what_moves_somebody_is_not_split() {
    let debts = [debt(0, 1, 10), debt(1, 2, 10), debt(2, 0, 10)];
    let (mut clearing, _) = cleared(3, &debts, &[]);
    assert_eq!(
        split(3, &debts, &[], &clearing, 100).map(|p| p.len()),
        Ok(1)
    );
    assert_eq!(split(3, &debts, &[], &clearing, 5), Err(Unsplit::Loop(6)));
    clearing.cleared[1] = 9;
    assert_eq!(split(3, &debts, &[], &clearing, 100), Err(Unsplit::Uneven));
    clearing.cleared.pop();
    assert_eq!(split(3, &debts, &[], &clearing, 100), Err(Unsplit::Uneven));
}

#[test]
fn a_part_is_as_full_as_whole_loops_make_it() {
    // Four pairs, four transfers each: two debts settled, two parties set
    // off. Eight transfers hold two pairs.
    let pairs: Vec<Debt> = (0..4)
        .flat_map(|n| [debt(2 * n, 2 * n + 1, 5), debt(2 * n + 1, 2 * n, 5)])
        .collect();
    let (clearing, _) = cleared(8, &pairs, &[]);
    let parts = split(8, &pairs, &[], &clearing, 8).unwrap();
    assert_eq!(
        parts.iter().map(|p| p.cleared.len()).collect::<Vec<_>>(),
        [4, 4]
    );

    // Two loops through one debt. The first leaves half of it, which
    // takes a transfer more; the second cancels that half, so together
    // they are four debts settled and three parties set off.
    let debts = [debt(0, 1, 2), debt(1, 0, 1), debt(1, 2, 1), debt(2, 0, 1)];
    let (clearing, _) = cleared(3, &debts, &[]);
    assert_eq!(clearing.cleared, [2, 1, 1, 1]);
    assert_eq!(split(3, &debts, &[], &clearing, 7).unwrap().len(), 1);
    assert_eq!(split(3, &debts, &[], &clearing, 6).unwrap().len(), 2);
}

proptest! {
    #[test]
    fn the_first_cent_goes_as_far_as_it_is_said_to(
        debts in prop::collection::vec((0..7_u32, 0..7_u32, 1..5_u64), 0..16),
    ) {
        let debts: Vec<Debt> = debts.into_iter().filter(|d| d.0 != d.1)
            .map(|(from, to, amount)| debt(from, to, amount)).collect();
        let (clearing, without) = cleared(7, &debts, &[]);
        let said = reach(7, &debts, &clearing).unwrap();
        for party in 0..7 {
            let (_, with) = cleared(7, &debts, &[purse(party, 1)]);
            prop_assert_eq!(u64::from(said[party as usize]), with.cleared - without.cleared);
        }
        // Not said of a clearing that is not the most.
        let mut worse = clearing;
        if let Some(some) = worse.cleared.iter_mut().find(|c| **c > 0) {
            *some -= 1;
            prop_assert!(reach(7, &debts, &worse).is_err());
        }
    }
}

#[test]
fn a_cent_cancels_every_debt_it_passes() {
    // A line of four, with a loop on the way that is cancelled without.
    let debts = [
        debt(0, 1, 5),
        debt(1, 2, 5),
        debt(2, 3, 5),
        debt(1, 4, 9),
        debt(4, 1, 9),
    ];
    let (clearing, _) = cleared(5, &debts, &[]);
    // The fifth is owed again by the second, who pays the third with it: two
    // debts cancelled and one that comes back.
    assert_eq!(reach(5, &debts, &clearing), Ok(vec![3, 2, 1, 0, 1]));
}

proptest! {
    #[test]
    fn no_other_way_to_lend_a_sum_cancels_more(
        debts in prop::collection::vec((0..4_u32, 0..4_u32, 1..4_u64), 1..9), sum in 1..5_u64,
    ) {
        let debts: Vec<Debt> = debts.into_iter().filter(|d| d.0 != d.1)
            .map(|(from, to, amount)| debt(from, to, amount)).collect();
        let with = |hands: &[u64]| {
            let some = (0..).zip(hands).filter(|(_, cash)| **cash > 0);
            let purses: Vec<Purse> = some.map(|(party, cash)| purse(party, *cash)).collect();
            cleared(4, &debts, &purses).1
        };
        let hands = lend(4, &debts, sum).unwrap();
        let ours = with(&hands);
        prop_assert!(hands.iter().sum::<u64>() <= sum);
        // Nobody is handed what is not used.
        prop_assert_eq!(hands.iter().sum::<u64>(), ours.cash);
        // Every way there is to hand it out.
        for a in 0..=sum { for b in 0..=sum - a { for c in 0..=sum - a - b {
            let other = with(&[a, b, c, sum - a - b - c]);
            prop_assert!(other.cleared <= ours.cleared);
        }}}
    }
}
