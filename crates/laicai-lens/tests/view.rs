//! The maintained view: what leaves it, and what counts as a breach.

use std::collections::BTreeMap;

use laicai_core::{CellId, Digest, InstrumentId, IssuerId, Ppb};
use laicai_lens::view::{MAX_HOLDING, compute_cell};
use laicai_lens::{ChangeSet, CostModel, Exposures, Graph, Node};

const A: InstrumentId = InstrumentId(1);
const B: InstrumentId = InstrumentId(2);
const FUND: InstrumentId = InstrumentId(10);
const ONE: CellId = CellId(1);
const TWO: CellId = CellId(2);

fn graph(of_a: i64) -> Graph {
    Graph::build(BTreeMap::from([
        (A, Node::Leaf(IssuerId(100))),
        (B, Node::Leaf(IssuerId(200))),
        (
            FUND,
            Node::Fund(vec![(A, Ppb::percent(of_a)), (B, Ppb::percent(100 - of_a))]),
        ),
    ]))
    .unwrap()
}

fn change(holdings: Vec<(CellId, InstrumentId, i128)>, graph: Option<Graph>) -> ChangeSet {
    ChangeSet {
        holdings,
        graph,
        definition: Digest([0; 32]),
    }
}

/// A view over `graph(50)`: the fund in cell one, shares in cell two.
fn view(holdings: Vec<(CellId, InstrumentId, i128)>) -> Exposures {
    let mut v = Exposures::new();
    v.refresh(&graph(50), &change(holdings, None), CostModel::default());
    v
}

fn costs(delta_overhead: u64, rebuild_overhead: u64) -> CostModel {
    CostModel {
        delta_overhead,
        rebuild_overhead,
    }
}

fn agrees(v: &Exposures, g: &Graph) {
    for (cell, held) in v.holdings() {
        assert_eq!(v.cell(*cell), Some(&compute_cell(Some(held), g)));
    }
    assert_eq!(v.all().len(), v.holdings().len());
}

#[test]
fn a_position_sold_out_leaves_no_trace_and_is_not_rebalanced() {
    for cost in [costs(0, 1000), costs(1000, 0), costs(1000, 1000)] {
        let mut v = view(vec![(ONE, FUND, 100), (TWO, FUND, 5), (TWO, A, 9)]);
        let sold = change(vec![(ONE, FUND, -100), (TWO, FUND, -5)], None);
        v.refresh(&graph(50), &sold, cost);
        assert_eq!(v.cell(ONE), None);
        assert!(!v.holdings().contains_key(&ONE));
        assert_eq!(v.holdings()[&TWO], BTreeMap::from([(A, 9)]));
        agrees(&v, &graph(50));
        v.refresh(&graph(50), &change(vec![], Some(graph(80))), cost);
        agrees(&v, &graph(80));
    }
}

#[test]
fn a_fund_that_disappears_becomes_unknown_exposure() {
    let without = Graph::build(BTreeMap::from([
        (A, Node::Leaf(IssuerId(100))),
        (B, Node::Leaf(IssuerId(200))),
    ]))
    .unwrap();
    for cost in [costs(0, 1000), costs(1000, 0)] {
        let mut v = view(vec![(ONE, FUND, 100), (TWO, A, 1), (TWO, B, 1)]);
        v.refresh(&graph(50), &change(vec![], Some(without.clone())), cost);
        assert_eq!(v.top(ONE, 5), [(IssuerId::UNMAPPED, 100)]);
        agrees(&v, &without);
    }
}

#[test]
fn a_breach_is_more_than_the_limit_of_a_positive_total() {
    let v = view(vec![(ONE, A, 75), (ONE, B, 25)]);
    assert_eq!(
        v.concentration_breaches(ONE, Ppb::percent(25)),
        [(IssuerId(100), Ppb::percent(75))]
    );
    assert_eq!(v.concentration_breaches(ONE, Ppb::percent(75)), []);
    assert_eq!(v.concentration_breaches(TWO, Ppb::percent(1)), []);
    for short in [-75, -25] {
        let v = view(vec![(ONE, A, short), (ONE, B, 25)]);
        assert_eq!(v.concentration_breaches(ONE, Ppb::percent(1)), []);
    }
}

#[test]
fn a_breach_is_found_among_holdings_of_any_size() {
    for size in [4, 1 << 60, MAX_HOLDING] {
        let v = view(vec![(ONE, A, 3 * (size / 4)), (ONE, B, size / 4)]);
        let found = v.concentration_breaches(ONE, Ppb::percent(25));
        assert_eq!(found, [(IssuerId(100), Ppb::percent(75))]);
        // Sums of many holdings are larger than any one of them.
        let many = view(vec![(ONE, A, size); 40]);
        let all = many.concentration_breaches(ONE, Ppb::percent(10));
        assert_eq!(all, [(IssuerId(100), Ppb::ONE)]);
    }
}
