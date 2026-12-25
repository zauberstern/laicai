//! The lens must be exact, conservative and incrementally honest.

use std::collections::BTreeMap;

use laicai_core::money::allocate;
use laicai_core::{CellId, Digest, InstrumentId, IssuerId, Ppb};
use laicai_lens::Strategy as Refreshed;
use laicai_lens::batch::{Block, MAX_VALUE, TooLarge};
use laicai_lens::many;
use laicai_lens::view::compute_cell;
use laicai_lens::{
    ChangeSet, CostModel, Exposures, FullReason, Graph, GraphError, Node, Reaches, Sparse,
};
use proptest::prelude::*;

fn inst(i: u32) -> InstrumentId {
    InstrumentId(i)
}

/// Two shares, a bond, a fund holding them, and a fund of funds holding the
/// fund, a share and leaving 10% unexplained.
fn sample() -> BTreeMap<InstrumentId, Node> {
    BTreeMap::from([
        (inst(1), Node::Leaf(IssuerId(100))),
        (inst(2), Node::Leaf(IssuerId(200))),
        (inst(3), Node::Leaf(IssuerId(100))), // same issuer, different instrument
        (
            inst(10),
            Node::Fund(vec![
                (inst(1), Ppb::percent(50)),
                (inst(2), Ppb::percent(30)),
                (inst(3), Ppb::percent(20)),
            ]),
        ),
        (
            inst(20),
            Node::Fund(vec![
                (inst(10), Ppb::percent(60)),
                (inst(2), Ppb::percent(30)),
            ]),
        ),
    ])
}

#[test]
fn flattening_is_exact_and_conserves_weight() {
    let g = Graph::build(sample()).unwrap();
    let (issuers, weights) = g.leaves(inst(20));
    let got: BTreeMap<_, _> = issuers
        .iter()
        .copied()
        .zip(weights.iter().copied())
        .collect();
    assert_eq!(
        got,
        BTreeMap::from([
            (IssuerId(100), 420_000_000), // 60% × (50% + 20%)
            (IssuerId(200), 480_000_000), // 60% × 30% + 30%
            (IssuerId::UNMAPPED, 100_000_000),
        ])
    );
    for id in g.nodes().keys() {
        assert_eq!(g.leaves(*id).1.iter().sum::<i64>(), Ppb::ONE.0, "{id}");
    }
}

#[test]
fn cycles_are_named_not_looped() {
    let mut nodes = sample();
    nodes.insert(inst(10), Node::Fund(vec![(inst(20), Ppb::ONE)]));
    nodes.insert(inst(20), Node::Fund(vec![(inst(10), Ppb::ONE)]));
    // Two funds that hold the ring, one of them through the other, are
    // stuck behind it and are not to blame for it.
    nodes.insert(inst(30), Node::Fund(vec![(inst(10), Ppb::percent(50))]));
    nodes.insert(inst(31), Node::Fund(vec![(inst(30), Ppb::percent(50))]));
    match Graph::build(nodes) {
        Err(GraphError::Cycle(ids)) => assert_eq!(ids, vec![inst(10), inst(20)]),
        other => panic!("expected a cycle, got {other:?}"),
    }
}

#[test]
fn overweight_and_dangling_funds_are_refused() {
    let mut nodes = sample();
    nodes.insert(
        inst(30),
        Node::Fund(vec![
            (inst(1), Ppb::percent(70)),
            (inst(2), Ppb::percent(40)),
        ]),
    );
    assert_eq!(
        Graph::build(nodes).unwrap_err(),
        GraphError::BadWeights(inst(30))
    );
    let mut nodes = sample();
    nodes.insert(inst(30), Node::Fund(vec![(inst(99), Ppb::percent(1))]));
    assert!(matches!(
        Graph::build(nodes),
        Err(GraphError::UnknownConstituent { .. })
    ));
}

#[test]
fn semirings_answer_other_questions_in_one_pass() {
    let g = Graph::build(sample()).unwrap();
    let excluded = IssuerId(200);
    let tainted = g.propagate::<Reaches>(|i| i == excluded);
    assert!(tainted[&inst(20)]);
    assert!(tainted[&inst(10)]);
    assert!(!tainted[&inst(1)]);
}

#[test]
fn the_kernel_agrees_with_the_reference() {
    let g = Graph::build(sample()).unwrap();
    let holdings = BTreeMap::from([(inst(20), 100_000_i128), (inst(1), 25_000), (inst(99), 7)]);
    let reference = compute_cell(Some(&holdings), &g);
    let mut acc = vec![0i128; g.slots().len()];
    let flat: Vec<_> = holdings.iter().map(|(k, v)| (*k, *v)).collect();
    let unknown = g.accumulate(&flat, &mut acc);
    let mut fast: BTreeMap<IssuerId, i128> = g
        .slots()
        .iter()
        .copied()
        .zip(acc)
        .filter(|(_, v)| *v != 0)
        .collect();
    *fast.entry(IssuerId::UNMAPPED).or_default() += unknown * i128::from(Ppb::ONE.0);
    assert_eq!(fast, reference);
}

#[test]
fn concentration_limits_ignore_the_unmapped_bucket() {
    let g = Graph::build(sample()).unwrap();
    let mut v = Exposures::new();
    let cell = CellId(1);
    v.refresh(
        &g,
        &ChangeSet {
            holdings: vec![(cell, inst(20), 1_000)],
            ..ChangeSet::default()
        },
        CostModel::default(),
    );
    let breaches = v.concentration_breaches(cell, Ppb::percent(45));
    assert_eq!(breaches, vec![(IssuerId(200), Ppb::percent(48))]);
}

// --- incremental maintenance ----------------------------------------------

#[test]
fn the_planner_picks_by_correctness_then_cost() {
    let g = Graph::build(sample()).unwrap();
    let mut v = Exposures::new();
    let def = Digest([7; 32]);
    let cell = CellId(1);
    let seed = ChangeSet {
        holdings: vec![(cell, inst(20), 10_000), (cell, inst(1), 5)],
        definition: def,
        graph: None,
    };
    assert_eq!(
        v.refresh(&g, &seed, CostModel::default()).strategy,
        Refreshed::Full(FullReason::Initial)
    );
    let quiet = ChangeSet {
        definition: def,
        ..ChangeSet::default()
    };
    assert_eq!(
        v.refresh(&g, &quiet, CostModel::default()).strategy,
        Refreshed::NoOp
    );
    let trade = ChangeSet {
        holdings: vec![(cell, inst(2), 3)],
        definition: def,
        graph: None,
    };
    // On a book this small, recomputing everything is honestly cheapest.
    assert_eq!(
        laicai_lens::view::plan(&v, &g, &trade, CostModel::default()).0,
        Refreshed::Full(FullReason::Cheapest)
    );
    let cheap_deltas = CostModel {
        delta_overhead: 0,
        rebuild_overhead: 1_000,
    };
    assert_eq!(
        v.refresh(&g, &trade, cheap_deltas).strategy,
        Refreshed::Delta
    );
    let rules = ChangeSet {
        definition: Digest([8; 32]),
        ..ChangeSet::default()
    };
    assert_eq!(
        v.refresh(&g, &rules, CostModel::default()).strategy,
        Refreshed::Full(FullReason::Definition)
    );
    let pricey_deltas = CostModel {
        delta_overhead: 1_000_000,
        rebuild_overhead: 0,
    };
    let trade = ChangeSet {
        holdings: vec![(cell, inst(2), -3)],
        definition: Digest([8; 32]),
        graph: None,
    };
    assert_eq!(
        v.refresh(&g, &trade, pricey_deltas).strategy,
        Refreshed::Rebuild { cells: 1 }
    );
}

fn arb_graph() -> impl Strategy<Value = BTreeMap<InstrumentId, Node>> {
    // Leaves 0..8, funds 8..14; funds only hold lower-numbered instruments,
    // which keeps every generated graph acyclic.
    proptest::collection::vec(
        proptest::collection::vec((0u32..14, 0i64..400_000_000), 0..4),
        6,
    )
    .prop_map(|funds| {
        let mut nodes: BTreeMap<_, _> = (0..8)
            .map(|i| (inst(i), Node::Leaf(IssuerId(i % 5))))
            .collect();
        for (k, parts) in funds.into_iter().enumerate() {
            let id = 8 + u32::try_from(k).unwrap();
            let mut seen = std::collections::BTreeSet::new();
            let mut total = 0;
            let parts = parts
                .into_iter()
                .filter(|(c, _)| *c < id && seen.insert(*c))
                .filter(|(_, w)| {
                    total += w;
                    total <= Ppb::ONE.0
                })
                .map(|(c, w)| (inst(c), Ppb(w)))
                .collect();
            nodes.insert(inst(id), Node::Fund(parts));
        }
        nodes
    })
}

/// Thirty leaves and then funds, each of anything numbered below it, the
/// same thing twice included.
fn layered(funds: Vec<Vec<(u32, i64)>>, apart: u32, issuers: u32) -> BTreeMap<InstrumentId, Node> {
    let leaf = |i| match i % issuers {
        29 => IssuerId::UNMAPPED,
        issuer => IssuerId(issuer * 7),
    };
    let leaves = (0..30).map(|i| (inst(i * apart), Node::Leaf(leaf(i))));
    let funds = (30..).zip(funds).map(|(i, parts)| {
        let parts = parts
            .into_iter()
            .map(|(child, w)| (inst(child % i * apart), Ppb(w)))
            .collect();
        (inst(i * apart), Node::Fund(parts))
    });
    leaves.chain(funds).collect()
}

/// Works every instrument's leaves out again, one after another, and holds
/// the graph to them.
fn check_flattening(
    nodes: &BTreeMap<InstrumentId, Node>,
    workers: usize,
) -> Result<(), TestCaseError> {
    let graph = Graph::build_on(nodes.clone(), workers).unwrap();
    let mut done: BTreeMap<InstrumentId, BTreeMap<IssuerId, i64>> = BTreeMap::new();
    for (id, node) in nodes {
        let leaves = match node {
            Node::Leaf(issuer) => BTreeMap::from([(*issuer, Ppb::ONE.0)]),
            Node::Fund(parts) => {
                let mut exact: BTreeMap<IssuerId, i64> = BTreeMap::new();
                let mut left_out = Ppb::ONE.0;
                for (child, w) in parts {
                    left_out -= w.0;
                    for (issuer, share) in &done[child] {
                        *exact.entry(*issuer).or_default() += w.0 * share;
                    }
                }
                *exact.entry(IssuerId::UNMAPPED).or_default() += left_out * Ppb::ONE.0;
                let weights: Vec<i64> = exact.values().copied().collect();
                let shares = allocate(Ppb::ONE.0.into(), &weights).unwrap();
                let shares = shares.into_iter().map(|s| i64::try_from(s).unwrap());
                let shares = exact.into_keys().zip(shares);
                shares.filter(|(_, share)| *share != 0).collect()
            }
        };
        let (issuers, weights) = graph.leaves(*id);
        let found: Vec<_> = issuers
            .iter()
            .copied()
            .zip(weights.iter().copied())
            .collect();
        let meant: Vec<_> = leaves.iter().map(|(i, w)| (*i, *w)).collect();
        prop_assert_eq!(found, meant, "{:?} with {} workers", id, workers);
        done.insert(*id, leaves);
    }
    let reached: std::collections::BTreeSet<_> = done
        .values()
        .flat_map(|leaves| leaves.keys().copied())
        .collect();
    prop_assert!(
        graph.slots().iter().eq(&reached),
        "a slot for each issuer reached"
    );
    Ok(())
}

#[test]
fn a_graph_large_enough_to_share_out_is_flattened_the_same() {
    let mut n = 1u32;
    let mut next = || {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        n >> 7
    };
    // Three hundred funds of forty lines, so that levels are worth sharing.
    let funds: Vec<Vec<(u32, i64)>> = (0..300)
        .map(|_| {
            (0..40)
                .map(|_| (next() % 34, i64::from(next() % 25_000_000)))
                .collect()
        })
        .collect();
    let nodes = layered(funds, 1, 30);
    for workers in [1, 2, 3, 8] {
        check_flattening(&nodes, workers).unwrap();
    }
}

#[derive(Clone, Debug)]
enum Step {
    Trade(Vec<(u32, u32, i64)>),
    Rebalance(BTreeMap<InstrumentId, Node>),
    Redefine,
}

fn arb_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => proptest::collection::vec((0u32..3, 0u32..16, -5_000i64..5_000), 1..6).prop_map(Step::Trade),
        2 => arb_graph().prop_map(Step::Rebalance),
        1 => Just(Step::Redefine),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Whatever mix of trades, rebalances and rule changes arrives, the
    /// maintained view equals a recomputation from scratch, exactly.
    #[test]
    fn incremental_equals_full_recompute(start in arb_graph(), steps in proptest::collection::vec(arb_step(), 1..40)) {
        let mut graph = Graph::build(start).unwrap();
        let mut view = Exposures::new();
        let mut definition = Digest([1; 32]);
        let first = view.refresh(&graph, &ChangeSet { definition, ..ChangeSet::default() }, CostModel::default());
        prop_assert_eq!(first.strategy, Refreshed::Full(FullReason::Initial));

        for step in steps {
            let mut change = ChangeSet { definition, ..ChangeSet::default() };
            match step {
                Step::Trade(trades) => {
                    change.holdings = trades.into_iter().map(|(c, i, v)| (CellId(c), inst(i), i128::from(v))).collect();
                }
                Step::Rebalance(nodes) => change.graph = Some(Graph::build(nodes).unwrap()),
                Step::Redefine => {
                    definition.0[0] = definition.0[0].wrapping_add(1);
                    change.definition = definition;
                }
            }
            view.refresh(&graph, &change, CostModel::default());
            if let Some(g) = change.graph { graph = g; }

            for (cell, held) in view.holdings() {
                prop_assert_eq!(view.cell(*cell).cloned().unwrap_or_default(), compute_cell(Some(held), &graph));
                // Conservation: exposure adds back up to holdings, to the unit.
                let total: i128 = view.cell(*cell).map_or(0, |m| m.values().sum());
                prop_assert_eq!(total, held.values().sum::<i128>() * i128::from(Ppb::ONE.0));
            }
            for cell in view.all().keys() {
                prop_assert!(view.holdings().contains_key(cell), "no exposure without holdings");
            }
        }
    }

    /// The batch kernel and the scalar kernel are the same function: for any
    /// graph and any holdings, including negative ones, ones at the limb
    /// boundary and enough rows to force several folds, every total agrees.
    #[test]
    fn the_batch_kernel_equals_the_scalar_kernel(
        nodes in arb_graph(),
        width in 1usize..40,
        rows in proptest::collection::vec((0u32..14, proptest::collection::vec(arb_value(), 40)), 1..600),
    ) {
        let graph = Graph::build(nodes).unwrap();
        let slots = graph.slots().len();
        let mut block = Block::new(width);
        for (i, values) in &rows {
            block.push(inst(*i), &values[..width]).unwrap();
        }
        let mut batch = vec![0i128; slots * width];
        let unknown = block.accumulate(&graph, &mut batch);

        for portfolio in 0..width {
            let holdings: Vec<_> = rows.iter().map(|(i, v)| (inst(*i), v[portfolio])).collect();
            let mut scalar = vec![0i128; slots];
            graph.accumulate(&holdings, &mut scalar);
            for slot in 0..slots {
                prop_assert_eq!(batch[slot * width + portfolio], scalar[slot]);
            }
        }
        prop_assert!(unknown.iter().all(|i| graph.node(*i).is_none()));
    }

    /// The sparse kernel is the oracle with fewer reads: for any graph and
    /// any run of portfolios through one scratch space, including holdings
    /// of instruments the graph has never heard of, it yields exactly the
    /// exposures a from-scratch computation does, each issuer once.
    #[test]
    fn reading_only_what_was_touched_reads_everything_that_matters(
        nodes in arb_graph(),
        books in proptest::collection::vec(proptest::collection::vec((0u32..17, any::<i64>()), 0..12), 1..8),
    ) {
        let graph = Graph::build(nodes).unwrap();
        let mut scratch = Sparse::new(&graph);
        for book in books {
            let book: Vec<_> = book.into_iter().map(|(i, v)| (inst(i), i128::from(v))).collect();
            let mut held: BTreeMap<InstrumentId, i128> = BTreeMap::new();
            for (i, v) in &book {
                *held.entry(*i).or_default() += v;
            }
            let rows: Vec<_> = graph.exposure(&book, &mut scratch).collect();
            let sparse: BTreeMap<_, _> = rows.iter().copied().collect();
            prop_assert_eq!(sparse.len(), rows.len(), "an issuer was yielded twice");
            prop_assert_eq!(sparse, compute_cell(Some(&held), &graph));
        }
    }

    /// Flattening is arithmetic anyone can write down in a few lines, and
    /// says what those lines say: whatever the graph, however its
    /// instruments are numbered, and however many threads work on it.
    #[test]
    fn a_flattened_graph_is_what_the_definition_says(
        funds in proptest::collection::vec(proptest::collection::vec((any::<u32>(), 0i64..90_000_000), 0..12), 1..60),
        apart in prop_oneof![Just(1u32), Just(70_000)],
        issuers in 1u32..30,
        workers in 0usize..5,
    ) {
        check_flattening(&layered(funds, apart, issuers), workers)?;
    }

    /// However the work is split across threads, the bytes that come out
    /// are the ones a single thread would have written.
    #[test]
    fn many_workers_write_what_one_would(
        nodes in arb_graph(),
        books in proptest::collection::vec(proptest::collection::vec((0u32..14, any::<i64>()), 0..12), 0..20),
        workers in 0usize..9,
    ) {
        let graph = Graph::build(nodes).unwrap();
        let slots = graph.slots().len();
        let books: Vec<Vec<_>> = books
            .into_iter()
            .map(|b| b.into_iter().map(|(i, v)| (inst(i), i128::from(v))).collect())
            .collect();
        let mut out = vec![7i128; books.len() * slots];
        let unknown = many::exposures(&graph, &books, &mut out, workers);
        for (k, book) in books.iter().enumerate() {
            let mut alone = vec![0i128; slots];
            prop_assert_eq!(graph.accumulate(book, &mut alone), unknown[k]);
            prop_assert_eq!(&out[k * slots..(k + 1) * slots], &alone[..]);
        }
    }
}

fn arb_value() -> impl Strategy<Value = i128> {
    let edge = MAX_VALUE - 1;
    prop_oneof![
        -1_000_000i128..1_000_000,
        -edge..=edge,
        Just(edge),
        Just(-edge),
        Just((1 << 24) - 1),
        Just(1 << 24),
        Just(0),
    ]
}

#[test]
fn a_holding_beyond_the_limbs_is_sent_back_to_the_scalar_kernel() {
    let mut block = Block::new(2);
    assert_eq!(block.push(inst(1), &[1, MAX_VALUE]), Err(TooLarge));
    assert_eq!(block.push(inst(1), &[1, 1 - MAX_VALUE]), Ok(()));
}

#[test]
fn the_edge_of_i128_is_too_large_not_a_broken_block() {
    let mut block = Block::new(2);
    assert_eq!(block.push(inst(1), &[i128::MIN, 5]), Err(TooLarge));
    assert_eq!(block.push(inst(1), &[5, -MAX_VALUE]), Err(TooLarge));
    // The refused rows left nothing behind.
    assert_eq!(block.push(inst(1), &[5, 1 - MAX_VALUE]), Ok(()));
    let graph = Graph::build(sample()).unwrap();
    let mut out = vec![0; graph.slots().len() * 2];
    assert_eq!(
        block.accumulate(&graph, &mut out),
        Vec::<InstrumentId>::new()
    );
}

#[test]
fn a_graph_that_places_nothing_calls_everything_unknown() {
    let empty = Graph::build(BTreeMap::new()).unwrap();
    let books = vec![
        vec![(inst(1), 70), (inst(2), 30)],
        vec![],
        vec![(inst(9), 5)],
    ];
    for workers in [0, 1, 3] {
        assert_eq!(
            many::exposures(&empty, &books, &mut [], workers),
            [100, 0, 5]
        );
    }
}

#[test]
fn a_share_beyond_measure_is_still_a_breach() {
    // Long ten billion and one, short ten billion: a net of one, and an
    // issuer at ten billion times the book.
    let g = Graph::build(sample()).unwrap();
    let mut v = Exposures::new();
    let cell = CellId(1);
    v.refresh(
        &g,
        &ChangeSet {
            holdings: vec![
                (cell, inst(1), 10_000_000_001),
                (cell, inst(2), -10_000_000_000),
            ],
            ..ChangeSet::default()
        },
        CostModel::default(),
    );
    let breaches = v.concentration_breaches(cell, Ppb::percent(10));
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert_eq!(breaches[0].1, Ppb(i64::MAX));
}

#[test]
fn a_hedge_of_any_size_moves_exposure_without_a_crash() {
    use laicai_lens::slice::{Hedge, Slice};
    let slice = Slice {
        parts: [("USD", -1), ("EUR", 0)].into(),
        unclassified: 0,
    };
    let hedged = slice.hedged(&[Hedge {
        from: "EUR",
        to: "USD",
        amount: i128::MIN,
    }]);
    assert_eq!(hedged.parts["USD"], i128::MIN);
    assert_eq!(hedged.parts["EUR"], i128::MAX);
}
