//! The least-cost flow, against every flow there is in small networks.

use laicai_lens::flow::{Arc, DEAREST, ENDLESS, Fault, send, verify};
use proptest::prelude::*;

fn arc(from: u32, to: u32, room: u64, cost: u64) -> Arc {
    Arc {
        from,
        to,
        room,
        cost,
    }
}

/// The most that can be sent and the least that costs, by trying every
/// whole amount on every arc.
fn tried(places: u32, arcs: &[Arc]) -> (u64, u64) {
    let mut through = vec![0u64; arcs.len()];
    let mut best = (0u64, 0u64);
    loop {
        let mut stays = vec![0i64; places as usize];
        for (a, t) in arcs.iter().zip(&through) {
            stays[a.from as usize] -= i64::try_from(*t).unwrap();
            stays[a.to as usize] += i64::try_from(*t).unwrap();
        }
        if stays[2..].iter().all(|s| *s == 0) && stays[1] >= 0 {
            let amount = u64::try_from(stays[1]).unwrap();
            let cost = arcs.iter().zip(&through).map(|(a, t)| a.cost * t).sum();
            if amount > best.0 || amount == best.0 && cost < best.1 {
                best = (amount, cost);
            }
        }
        let Some(at) = (0..arcs.len()).find(|i| through[*i] < arcs[*i].room) else {
            return best;
        };
        through[at] += 1;
        through[..at].fill(0);
    }
}

fn network() -> impl Strategy<Value = Vec<Arc>> {
    let one = (0u32..5, 0u32..5, 0u64..3, 0u64..4);
    let one = one.prop_filter("no arc to itself", |(from, to, ..)| from != to);
    prop::collection::vec(one.prop_map(|(f, t, r, c)| arc(f, t, r, c)), 0..8)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    #[test]
    fn nothing_sends_more_or_for_less(arcs in network()) {
        let sent = send(5, &arcs, 0, 1).unwrap();
        prop_assert_eq!(verify(5, &arcs, 0, 1, &sent), Ok(()));
        let cost: u64 = arcs.iter().zip(&sent.through).map(|(a, t)| a.cost * t).sum();
        prop_assert_eq!((sent.amount, cost), tried(5, &arcs));
    }

    /// The proof is worth something only if a worse answer cannot carry it:
    /// whatever cut and prices go with a flow, if they pass it is the best.
    #[test]
    fn what_passes_is_the_best(
        arcs in network(),
        through in prop::collection::vec(0u64..3, 8),
        reached in prop::collection::vec(any::<bool>(), 3),
        levels in prop::collection::vec(-4i64..5, 5),
        honest in any::<[bool; 3]>(),
    ) {
        let mut sent = send(5, &arcs, 0, 1).unwrap();
        if honest[0] {
            sent.through = through[..arcs.len()].to_vec();
            let into = |place: u32| -> i64 {
                let one = arcs.iter().zip(&sent.through);
                one.map(|(a, t)| {
                    let t = i64::try_from(*t).unwrap();
                    i64::from(a.to == place) * t - i64::from(a.from == place) * t
                }).sum()
            };
            sent.amount = u64::try_from(into(1)).unwrap_or(0);
        }
        if honest[1] {
            sent.reached[2..].copy_from_slice(&reached);
        }
        if honest[2] {
            sent.levels = levels;
        }
        if verify(5, &arcs, 0, 1, &sent).is_ok() {
            let cost: u64 = arcs.iter().zip(&sent.through).map(|(a, t)| a.cost * t).sum();
            prop_assert_eq!((sent.amount, cost), tried(5, &arcs));
        }
    }
}

#[test]
fn a_question_that_makes_no_sense_is_refused() {
    let one = [arc(0, 1, 1, 0)];
    assert_eq!(send(2, &one, 0, 0), Err(Fault::Ends));
    assert_eq!(send(2, &one, 0, 2), Err(Fault::Ends));
    assert_eq!(send(1, &one, 0, 1), Err(Fault::Ends));
    assert_eq!(send(2, &[arc(0, 2, 1, 0)], 0, 1), Err(Fault::Arc(0)));
    assert_eq!(send(2, &[arc(1, 1, 1, 0)], 0, 1), Err(Fault::Arc(0)));
    let dear = [one[0], arc(0, 1, 1, DEAREST + 1)];
    assert_eq!(send(2, &dear, 0, 1), Err(Fault::Arc(1)));
    // As much as anybody likes is no answer.
    assert_eq!(send(2, &[arc(0, 1, ENDLESS, 0)], 0, 1), Err(Fault::Ends));
    assert_eq!(send(2, &[arc(0, 1, ENDLESS, 3)], 0, 1), Err(Fault::Ends));
    let through = [arc(0, 2, 7, 1), arc(2, 1, ENDLESS, 1)];
    assert_eq!(send(3, &through, 0, 1).unwrap().amount, 7);
}
