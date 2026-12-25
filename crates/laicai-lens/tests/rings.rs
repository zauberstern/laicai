//! Funds that hold each other are looked through, exactly, and a corrected
//! filing leaves the graph a fresh build would.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, InstrumentId, IssuerId, Ppb};
use laicai_lens::view::compute_cell;
use laicai_lens::{ChangeSet, CostModel, Exposures, Graph, GraphError, Node, Reaches, Semiring};
use proptest::prelude::*;

const ONE: i64 = Ppb::ONE.0;

fn inst(i: u32) -> InstrumentId {
    InstrumentId(i)
}

fn fund(parts: &[(u32, i64)]) -> Node {
    Node::Fund(parts.iter().map(|(i, w)| (inst(*i), Ppb(*w))).collect())
}

/// Shares 1 to 3 of issuers 100, 200 and 300, and the funds given.
fn world(funds: &[(u32, &[(u32, i64)])]) -> BTreeMap<InstrumentId, Node> {
    let shares = (1..=3).map(|i| (inst(i), Node::Leaf(IssuerId(i * 100))));
    let funds = funds.iter().map(|(id, parts)| (inst(*id), fund(parts)));
    shares.chain(funds).collect()
}

fn lines(graph: &Graph, id: u32) -> Vec<(u32, i64)> {
    let (issuers, weights) = graph.leaves(inst(id));
    let issuers = issuers.iter().map(|i| i.0);
    issuers.zip(weights.iter().copied()).collect()
}

#[test]
fn two_funds_that_hold_each_other_are_looked_through() {
    // a = ½ share 1 + ½ b and b = ½ share 2 + ½ a, so a is two thirds of
    // the first and one third of the second.
    let half = ONE / 2;
    let nodes = world(&[
        (10, &[(1, half), (11, half)]),
        (11, &[(2, half), (10, half)]),
        (12, &[(10, half), (3, half)]),
    ]);
    let graph = Graph::build(nodes).unwrap();
    assert_eq!(lines(&graph, 10), [(100, 666_666_667), (200, 333_333_333)]);
    assert_eq!(lines(&graph, 11), [(100, 333_333_333), (200, 666_666_667)]);
    // A fund that holds one of them goes by its lines as written.
    assert_eq!(
        lines(&graph, 12),
        [(100, 333_333_334), (200, 166_666_666), (300, half)]
    );
    assert_eq!(
        graph.rings().collect::<Vec<_>>(),
        [vec![inst(10), inst(11)]]
    );
}

#[test]
fn a_fund_that_holds_itself_is_what_the_rest_of_it_is() {
    let graph = Graph::build(world(&[(
        10,
        &[(10, 600_000_000), (1, 300_000_000), (2, 60_000_000)],
    )]))
    .unwrap();
    assert_eq!(
        lines(&graph, 10),
        [
            (100, 750_000_000),
            (200, 150_000_000),
            (IssuerId::UNMAPPED.0, 100_000_000)
        ]
    );
    assert_eq!(graph.rings().collect::<Vec<_>>(), [vec![inst(10)]]);
}

#[test]
fn a_ring_that_leaks_a_billionth_is_still_looked_through() {
    // All but a billionth of each goes round, and what does come out is
    // half and half to within what one round more or less changes.
    let graph = Graph::build(world(&[
        (10, &[(11, ONE - 1), (1, 1)]),
        (11, &[(10, ONE - 1), (2, 1)]),
    ]))
    .unwrap();
    assert_eq!(lines(&graph, 10), [(100, 500_000_000), (200, 500_000_000)]);
    // One way out of a long ring, and only every billionth euro takes it
    // each time it comes past every billionth time.
    let tight = Graph::build(world(&[
        (10, &[(11, 1), (10, ONE - 1)]),
        (11, &[(12, 1), (10, ONE - 1)]),
        (12, &[(13, 1), (10, ONE - 1)]),
        (13, &[(3, 1), (10, ONE - 1)]),
    ]))
    .unwrap();
    for id in 10..14 {
        assert_eq!(lines(&tight, id), [(300, ONE)]);
    }
}

#[test]
fn a_ring_that_holds_nothing_else_is_refused_and_only_it() {
    let half = ONE / 2;
    let nodes = world(&[
        // Holds itself and a share: fine.
        (5, &[(5, half), (1, half)]),
        // Three that hold nothing but each other.
        (10, &[(11, half), (12, half)]),
        (11, &[(10, ONE)]),
        (12, &[(11, ONE), (3, 0)]),
        // One that holds nothing but itself.
        (20, &[(20, ONE)]),
        // Two that hold each other and one of the three.
        (30, &[(31, half), (10, half)]),
        (31, &[(30, ONE)]),
        // One that holds one of those.
        (40, &[(30, half)]),
    ]);
    let closed = [10, 11, 12, 20].map(inst).to_vec();
    assert_eq!(Graph::build(nodes).unwrap_err(), GraphError::Cycle(closed));
}

#[test]
fn holding_none_of_a_fund_makes_no_ring() {
    let graph = Graph::build(world(&[(10, &[(11, 0), (1, ONE)]), (11, &[(10, ONE)])])).unwrap();
    assert_eq!(graph.rings().count(), 0);
    assert_eq!(lines(&graph, 11), [(100, ONE)]);
}

#[test]
fn an_answer_can_say_which_rings_it_went_round() {
    let half = ONE / 2;
    let graph = Graph::build(world(&[
        (10, &[(1, half), (11, half)]),
        (11, &[(2, half), (10, half)]),
        (12, &[(11, half)]),
        (13, &[(12, half)]),
        (20, &[(20, half)]),
        (21, &[(1, half)]),
    ]))
    .unwrap();
    let (pair, own) = (vec![inst(10), inst(11)], vec![inst(20)]);
    let behind = |held: &[u32]| {
        let held: Vec<_> = held.iter().map(|i| inst(*i)).collect();
        graph.rings_behind(&held)
    };
    let none: [Vec<InstrumentId>; 0] = [];
    assert_eq!(behind(&[13]), [&pair[..]]);
    assert_eq!(behind(&[10]), [&pair[..]]);
    assert_eq!(behind(&[20, 1]), [&own[..]]);
    assert_eq!(behind(&[11, 13, 20]), [pair, own]);
    assert_eq!(behind(&[21, 1, 99]), none);
}

/// The fewest funds between an instrument and an issuer: (min, +).
struct Steps;

impl Semiring for Steps {
    type T = Option<u32>;
    fn zero() -> Option<u32> {
        None
    }
    fn add(a: Option<u32>, b: Option<u32>) -> Option<u32> {
        a.into_iter().chain(b).min()
    }
    fn mul(edge: Option<u32>, child: Option<u32>) -> Option<u32> {
        Some(edge? + child?)
    }
    fn edge(_: Ppb) -> Option<u32> {
        Some(1)
    }
    fn star(_: Option<u32>) -> Option<u32> {
        Some(0)
    }
}

#[test]
fn any_question_that_goes_down_the_graph_goes_round_a_ring() {
    let half = ONE / 2;
    let graph = Graph::build(world(&[
        (10, &[(11, half)]),
        (11, &[(12, half), (3, 0)]),
        (12, &[(10, half), (2, half)]),
        (13, &[(11, half), (1, half)]),
    ]))
    .unwrap();
    let holds_200 = graph.propagate::<Reaches>(|issuer| issuer == IssuerId(200));
    assert!((10..14).all(|i| holds_200[&inst(i)]));
    let holds_100 = graph.propagate::<Reaches>(|issuer| issuer == IssuerId(100));
    let holding: Vec<u32> = holds_100
        .iter()
        .filter(|(_, yes)| **yes)
        .map(|(i, _)| i.0)
        .collect();
    assert_eq!(holding, [1, 13]);
    let steps = graph.propagate::<Steps>(|issuer| (issuer == IssuerId(200)).then_some(0));
    let steps = [10, 11, 12, 13, 3].map(|i| steps[&inst(i)]);
    assert_eq!(steps, [Some(3), Some(2), Some(1), Some(3), None]);
}

/// Funds 8 to 14 over the shares 0 to 7 of five issuers, holding anything.
fn arb_tangle() -> impl Strategy<Value = BTreeMap<InstrumentId, Node>> {
    let weight = prop_oneof![
        0i64..400_000_000,
        Just(500_000_000),
        Just(250_000_000),
        Just(0),
        Just(ONE - 1),
        Just(1)
    ];
    let one = proptest::collection::vec((0u32..15, weight), 0..5);
    proptest::collection::vec(one, 7).prop_map(|funds| {
        let mut nodes: BTreeMap<_, _> = (0..8)
            .map(|i| (inst(i), Node::Leaf(IssuerId(i % 5))))
            .collect();
        for (id, parts) in (8..).zip(funds) {
            nodes.insert(inst(id), Node::Fund(fitting(&parts)));
        }
        nodes
    })
}

/// As many of `parts` as fit into one fund.
fn fitting(parts: &[(u32, i64)]) -> Vec<(InstrumentId, Ppb)> {
    let mut room = ONE;
    let mut fits = |w: i64| {
        let fits = w <= room;
        room -= if fits { w } else { 0 };
        fits
    };
    let parts = parts.iter().filter(|(_, w)| fits(*w));
    parts.map(|(i, w)| (inst(*i), Ppb(*w))).collect()
}

type Lines = BTreeMap<IssuerId, i128>;

/// `M⁻¹b` for up to three funds by Cramer's rule, which fits: rounded by
/// the largest remainder, one row for each fund.
fn by_cramer(w: &[Vec<i128>], b: &[Lines]) -> Vec<Lines> {
    let n = w.len();
    // Funds that are not there hold nothing of anybody.
    let m = |i: usize, j: usize| {
        let own = i128::from(i == j) * i128::from(ONE);
        if i < n && j < n { own - w[i][j] } else { own }
    };
    let minor = |i: usize, j: usize| {
        let (down, across) = ([(i + 1) % 3, (i + 2) % 3], [(j + 1) % 3, (j + 2) % 3]);
        m(down[0], across[0]) * m(down[1], across[1])
            - m(down[0], across[1]) * m(down[1], across[0])
    };
    let whole: i128 = (0..3).map(|j| m(0, j) * minor(0, j)).sum();
    let issuers: BTreeSet<IssuerId> = b.iter().flat_map(|held| held.keys().copied()).collect();
    (0..n)
        .map(|i| {
            let line = |issuer: &IssuerId| -> i128 {
                (0..n)
                    .map(|j| minor(j, i) * b[j].get(issuer).copied().unwrap_or(0))
                    .sum()
            };
            let exact: Vec<(IssuerId, i128)> = issuers.iter().map(|k| (*k, line(k))).collect();
            let mut lines: Lines = exact.iter().map(|(k, x)| (*k, x / whole)).collect();
            let mut turn: Vec<_> = exact.iter().map(|(k, x)| (-(x % whole), *k)).collect();
            turn.sort_unstable();
            let left = i128::from(ONE) - lines.values().sum::<i128>();
            for (_, issuer) in &turn[..usize::try_from(left).unwrap()] {
                *lines.get_mut(issuer).unwrap() += 1;
            }
            lines.retain(|_, w| *w != 0);
            lines
        })
        .collect()
}

/// Holds every fund to the equation it answers, with what it holds
/// outside its ring taken from the graph itself.
fn check(nodes: &BTreeMap<InstrumentId, Node>, graph: &Graph) -> Result<(), TestCaseError> {
    let rings: Vec<Vec<InstrumentId>> = graph.rings().collect();
    for (id, node) in nodes {
        let total: i64 = graph.leaves(*id).1.iter().sum();
        prop_assert_eq!(total, ONE);
        let own = vec![*id];
        let ring = rings.iter().find(|ring| ring.contains(id)).unwrap_or(&own);
        if matches!(node, Node::Leaf(_)) || ring[0] != *id || ring.len() > 3 {
            continue;
        }
        let mut w = vec![vec![0; ring.len()]; ring.len()];
        let mut b = vec![Lines::new(); ring.len()];
        for (i, fund) in ring.iter().enumerate() {
            let Node::Fund(parts) = &nodes[fund] else {
                unreachable!()
            };
            let mut left_out = i128::from(ONE);
            for (child, weight) in parts {
                let weight = i128::from(weight.0);
                left_out -= weight;
                if let Some(j) = ring.iter().position(|f| f == child) {
                    w[i][j] += weight;
                    continue;
                }
                let (issuers, shares) = graph.leaves(*child);
                for (issuer, share) in issuers.iter().zip(shares) {
                    *b[i].entry(*issuer).or_default() += weight * i128::from(*share);
                }
            }
            *b[i].entry(IssuerId::UNMAPPED).or_default() += left_out * i128::from(ONE);
        }
        for (fund, meant) in ring.iter().zip(by_cramer(&w, &b)) {
            let (issuers, shares) = graph.leaves(*fund);
            let found: Lines = issuers
                .iter()
                .copied()
                .zip(shares.iter().map(|w| i128::from(*w)))
                .collect();
            prop_assert_eq!(found, meant, "{:?} of {:?}", fund, ring);
        }
    }
    Ok(())
}

/// Which funds reach each other, by walking.
fn rings_by_walking(nodes: &BTreeMap<InstrumentId, Node>) -> BTreeSet<Vec<InstrumentId>> {
    let below = |from: InstrumentId| {
        let mut seen = BTreeSet::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            if let Node::Fund(parts) = &nodes[&id] {
                let held = parts.iter().filter(|(_, w)| w.0 > 0).map(|(c, _)| *c);
                stack.extend(held.filter(|c| seen.insert(*c)));
            }
        }
        seen
    };
    let all: BTreeMap<_, _> = nodes.keys().map(|id| (*id, below(*id))).collect();
    let on_a_ring = nodes.keys().filter(|id| all[*id].contains(*id));
    on_a_ring
        .map(|id| {
            let back = |other: &&InstrumentId| all[*other].contains(id);
            all[id].iter().filter(back).copied().collect()
        })
        .collect()
}

/// Whether funds hold nothing but each other.
fn closed(nodes: &BTreeMap<InstrumentId, Node>, ring: &[InstrumentId]) -> bool {
    ring.iter().all(|id| match &nodes[id] {
        Node::Fund(parts) => {
            let within = parts.iter().filter(|(c, _)| ring.contains(c));
            within.map(|(_, w)| w.0).sum::<i64>() == ONE
        }
        Node::Leaf(_) => false,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    /// Whatever funds hold of whatever, the rings are those a walk finds,
    /// the graph is refused exactly if one of them is closed, and every
    /// line solves its equation.
    #[test]
    fn every_line_solves_its_equation(nodes in arb_tangle(), workers in 0usize..4) {
        let rings = rings_by_walking(&nodes);
        let stuck: BTreeSet<InstrumentId> =
            rings.iter().filter(|ring| closed(&nodes, ring)).flatten().copied().collect();
        match Graph::build_on(nodes.clone(), workers) {
            Ok(graph) => {
                prop_assert!(stuck.is_empty());
                prop_assert_eq!(graph.rings().collect::<BTreeSet<_>>(), rings);
                check(&nodes, &graph)?;
            }
            Err(refused) => prop_assert_eq!(refused, GraphError::Cycle(stuck.into_iter().collect())),
        }
    }

    /// After any run of corrections, those refused included, the graph is
    /// the one a build from the corrected funds gives, and says rightly
    /// which funds' lines it worked out again.
    #[test]
    fn a_corrected_graph_is_the_one_built_afresh(
        start in arb_tangle(),
        corrections in proptest::collection::vec((arb_tangle(), proptest::collection::btree_set(8u32..15, 1..3)), 1..8),
    ) {
        let Ok(mut graph) = Graph::build(start.clone()) else { return Ok(()) };
        let mut nodes = start;
        for (from, which) in corrections {
            let mut corrected = BTreeMap::new();
            let mut after = nodes.clone();
            for id in which.into_iter().map(inst) {
                let Node::Fund(parts) = &from[&id] else { unreachable!() };
                corrected.insert(id, parts.clone());
                after.insert(id, from[&id].clone());
            }
            let before = graph.clone();
            let again = graph.amend(corrected.clone());
            let fresh = Graph::build(after.clone());
            let same = |graph: &Graph, as_in: &Graph| -> Result<(), TestCaseError> {
                prop_assert_eq!(graph.digest(), as_in.digest());
                prop_assert_eq!(graph.slots(), as_in.slots());
                prop_assert_eq!(graph.nodes(), as_in.nodes());
                prop_assert_eq!(graph.leaf_count(), as_in.leaf_count());
                prop_assert!(graph.rings().eq(as_in.rings()));
                let all: Vec<InstrumentId> = graph.nodes().keys().copied().collect();
                for id in &all {
                    prop_assert_eq!(graph.leaves(*id), as_in.leaves(*id));
                    prop_assert_eq!(graph.dependents(&[*id]), as_in.dependents(&[*id]));
                }
                prop_assert_eq!(
                    graph.propagate::<Steps>(|i| (i == IssuerId(2)).then_some(0)),
                    as_in.propagate::<Steps>(|i| (i == IssuerId(2)).then_some(0))
                );
                Ok(())
            };
            match (again, fresh) {
                (Ok(again), Ok(fresh)) => {
                    same(&graph, &fresh)?;
                    for id in before.nodes().keys().filter(|id| !again.contains(id)) {
                        prop_assert_eq!(graph.leaves(*id), before.leaves(*id));
                    }
                    let ids: Vec<InstrumentId> = corrected.keys().copied().collect();
                    prop_assert_eq!(again, graph.dependents(&ids));
                    nodes = after;
                }
                (Err(refused), Err(fresh)) => {
                    prop_assert_eq!(refused, fresh);
                    same(&graph, &before)?;
                }
                (again, fresh) => prop_assert!(false, "{:?} and {:?}", again, fresh.map(|_| ())),
            }
        }
    }

    /// Exposures brought forward across a correction are the ones worked
    /// out from nothing, rings or none.
    #[test]
    fn exposures_follow_a_correction_round_a_ring(
        start in arb_tangle(),
        then in arb_tangle(),
        held in proptest::collection::vec((0u32..3, 0u32..15, 1i64..5_000_000), 1..12),
    ) {
        let (Ok(old), Ok(new)) = (Graph::build(start), Graph::build(then)) else { return Ok(()) };
        let mut view = Exposures::new();
        let holdings = held.iter().map(|(c, i, v)| (CellId(*c), inst(*i), i128::from(*v))).collect();
        view.refresh(&old, &ChangeSet { holdings, ..ChangeSet::default() }, CostModel::default());
        view.refresh(&old, &ChangeSet { graph: Some(new.clone()), ..ChangeSet::default() }, CostModel::default());
        for (cell, held) in view.holdings() {
            prop_assert_eq!(view.cell(*cell).cloned().unwrap_or_default(), compute_cell(Some(held), &new));
        }
    }
}

#[test]
fn a_correction_of_what_is_no_fund_is_refused() {
    let mut graph = Graph::build(world(&[(10, &[(1, ONE)])])).unwrap();
    for id in [1, 99] {
        let refused = graph.amend(BTreeMap::from([(inst(id), Vec::new())]));
        assert_eq!(refused, Err(GraphError::NotAFund(inst(id))));
    }
    assert_eq!(graph.amend(BTreeMap::new()), Ok(Vec::new()));
}
