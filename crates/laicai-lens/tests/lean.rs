//! What a portfolio leans on, against walking every way down, and who
//! controls whom.

use std::collections::BTreeMap;

use laicai_core::{CellId, InstrumentId, IssuerId, Ppb};
use laicai_lens::estate::Estate;
use laicai_lens::graph::{Graph, Node};
use laicai_lens::lean::through;
use proptest::prelude::*;

fn fund(parts: &[(u32, i64)]) -> Node {
    Node::Fund(
        parts
            .iter()
            .map(|(id, tenths)| (InstrumentId(*id), Ppb::percent(tenths * 10)))
            .collect(),
    )
}

/// How much of one billion that enters `at` comes to `fund`, by every way
/// down until it is there.
fn walked(nodes: &BTreeMap<InstrumentId, Node>, at: InstrumentId, fund: InstrumentId) -> i128 {
    if at == fund {
        return 1_000_000_000;
    }
    match &nodes[&at] {
        Node::Leaf(_) => 0,
        Node::Fund(parts) => {
            let down = parts
                .iter()
                .map(|(id, w)| walked(nodes, *id, fund) * i128::from(w.0));
            down.sum::<i128>() / 1_000_000_000
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn what_goes_through_a_fund_is_what_every_way_down_brings_there(
        parts in prop::collection::vec(prop::collection::vec((0u32..6, 0i64..4), 0..4), 6),
        held in prop::collection::vec((0u32..8, 1i128..1_000), 1..4),
    ) {
        // Six funds, each holding only later ones or one of two shares.
        let mut nodes = BTreeMap::new();
        for (at, parts) in (0u32..).zip(&parts) {
            let below = |step: u32| (at + 1 + step).min(7);
            let parts: Vec<_> = parts.iter().take(3).map(|(step, w)| (below(*step), *w)).collect();
            nodes.insert(InstrumentId(at), fund(&parts));
        }
        for share in 6..8 {
            nodes.insert(InstrumentId(share), Node::Leaf(IssuerId(share)));
        }
        let graph = Graph::build(nodes.clone()).unwrap();
        let held: Vec<_> = held.into_iter().map(|(id, v)| (InstrumentId(id), v)).collect();
        let found = through(&graph, &held);
        prop_assert!(found.windows(2).all(|two| two[0].1 >= two[1].1));
        let found: BTreeMap<_, _> = found.into_iter().collect();
        for id in (0..6).map(InstrumentId) {
            let all = held.iter().map(|(at, v)| v * walked(&nodes, *at, id)).sum::<i128>();
            prop_assert_eq!(found.get(&id).copied().unwrap_or(0), all);
        }
    }

    /// Whoever controls something controls it because more than half of it
    /// is in the hands of themselves and what they control, and nobody else
    /// could say the same.
    #[test]
    fn control_is_the_least_set_that_holds_more_than_half(
        stakes in prop::collection::vec((0u32..5, 1u32..6, 1i64..11), 0..9),
    ) {
        let mut held: BTreeMap<CellId, Vec<(CellId, Ppb)>> = BTreeMap::new();
        for (owner, by, tenths) in stakes {
            if owner + by < 6 {
                let stake = (CellId(owner + by), Ppb::percent(tenths * 10));
                held.entry(CellId(owner)).or_default().push(stake);
            }
        }
        let Ok(estate) = Estate::build(held.clone()) else { return Ok(()) };
        let found = estate.controllers();
        for owner in (0..6).map(CellId) {
            let holds = |theirs: u32, child: CellId| -> i64 {
                let mine = held.iter().filter(|(o, _)| **o == owner || theirs & 1 << o.0 != 0);
                mine.flat_map(|(_, h)| h).filter(|(c, _)| *c == child).map(|(_, s)| s.0).sum()
            };
            // Of all sets that contain everything they hold more than half
            // of, the smallest.
            let closed = |set: &u32| {
                (0..6).all(|c| c == owner.0 || set & 1 << c != 0 || holds(*set, CellId(c)) <= 500_000_000)
            };
            let least = (0u32..64).filter(|s| s & 1 << owner.0 == 0).filter(closed);
            let least = least.min_by_key(|s| s.count_ones()).unwrap();
            for entity in (0..6).map(CellId) {
                let said = found.get(&entity).is_some_and(|who| who.contains(&owner));
                prop_assert_eq!(said, least & 1 << entity.0 != 0);
            }
        }
    }
}

#[test]
fn a_ring_is_passed_once() {
    // Two funds that hold a tenth of each other, and one that holds both.
    let nodes = BTreeMap::from([
        (InstrumentId(1), fund(&[(2, 1), (9, 9)])),
        (InstrumentId(2), fund(&[(1, 1), (9, 9)])),
        (InstrumentId(3), fund(&[(1, 5), (2, 5)])),
        (InstrumentId(9), Node::Leaf(IssuerId(9))),
    ]);
    let graph = Graph::build(nodes).unwrap();
    let found = through(&graph, &[(InstrumentId(3), 100), (InstrumentId(77), 5)]);
    let share = |n: i128| n * 1_000_000_000;
    let both = [(InstrumentId(1), share(55)), (InstrumentId(2), share(55))];
    assert_eq!(
        found,
        [vec![(InstrumentId(3), share(100))], both.to_vec()].concat()
    );
}

#[test]
fn a_small_share_can_be_control_and_a_large_one_none() {
    let stake = |cell, percent| (CellId(cell), Ppb::percent(percent));
    let estate = Estate::build(BTreeMap::from([
        (CellId(1), vec![stake(2, 60), stake(4, 50)]),
        (CellId(2), vec![stake(3, 60)]),
    ]))
    .unwrap();
    let who = estate.controllers();
    assert_eq!(who.get(&CellId(3)), Some(&vec![CellId(1), CellId(2)]));
    assert_eq!(estate.effective(CellId(1), CellId(3)), Ppb::percent(36));
    assert_eq!(who.get(&CellId(4)), None);
}
