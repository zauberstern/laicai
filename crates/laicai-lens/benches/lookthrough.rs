//! Look-through over a graph shaped like a real multi-asset book: 20 ETFs of
//! 500 names each, 3 funds of funds over them, and a portfolio holding all
//! of it plus 200 direct lines. About 10,000 leaves reached per refresh.

use std::collections::BTreeMap;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use laicai_core::{CellId, Digest, InstrumentId, IssuerId, Ppb};
use laicai_lens::view::compute_cell;
use laicai_lens::{ChangeSet, CostModel, Exposures, Graph, Node, Sparse};

fn book() -> (Graph, Vec<(InstrumentId, i128)>) {
    scaled(20)
}

/// The same shape with `etfs` funds of 500 names each: 500 leaves per fund,
/// and half as many again through the funds of funds.
fn scaled(etfs: u32) -> (Graph, Vec<(InstrumentId, i128)>) {
    let mut nodes = BTreeMap::new();
    for i in 0..4_000u32 {
        nodes.insert(InstrumentId(i), Node::Leaf(IssuerId(i)));
    }
    for etf in 0..etfs {
        let parts = (0..500u32)
            .map(|k| (InstrumentId((etf * 137 + k * 7) % 4_000), Ppb(2_000_000)))
            .collect();
        nodes.insert(InstrumentId(10_000 + etf), Node::Fund(parts));
    }
    for fof in 0..3u32 {
        let parts = (0..10u32)
            .map(|k| {
                (
                    InstrumentId(10_000 + (fof * 5 + k) % etfs),
                    Ppb(100_000_000),
                )
            })
            .collect();
        nodes.insert(InstrumentId(20_000 + fof), Node::Fund(parts));
    }
    let mut holdings: Vec<(InstrumentId, i128)> = (0..etfs)
        .map(|e| (InstrumentId(10_000 + e), 250_000_000))
        .collect();
    holdings.extend((0..3).map(|f| (InstrumentId(20_000 + f), 500_000_000)));
    holdings.extend((0..200).map(|d| (InstrumentId(d * 13), 12_000_000)));
    (Graph::build(nodes).expect("valid"), holdings)
}

/// Reads every exposure, as whoever asks for them does.
fn reached(graph: &Graph, holdings: &[(InstrumentId, i128)], scratch: &mut Sparse) -> i128 {
    graph.exposure(holdings, scratch).map(|(_, x)| x).sum()
}

fn bench(c: &mut Criterion) {
    let (graph, holdings) = book();
    let leaves: usize = holdings.iter().map(|(i, _)| graph.leaves(*i).0.len()).sum();
    let mut group = c.benchmark_group("lens");
    group.throughput(Throughput::Elements(leaves as u64));

    group.bench_function("kernel", |b| {
        let mut scratch = Sparse::new(&graph);
        b.iter(|| reached(&graph, &holdings, &mut scratch));
    });

    group.bench_function("look_through", |b| {
        let held: BTreeMap<_, _> = holdings.iter().copied().collect();
        b.iter(|| graph.look_through(&held));
    });
    group.bench_function("by_definition", |b| {
        let held: BTreeMap<_, _> = holdings.iter().copied().collect();
        b.iter(|| compute_cell(Some(&held), &graph));
    });
    group.finish();

    // One trade in one ETF touches its 500 issuers; the bench applies the
    // trade and its reversal, so 1,000 issuer updates per iteration.
    let mut group = c.benchmark_group("lens");
    group.throughput(Throughput::Elements(1_000));
    group.bench_function("delta_one_trade", |b| {
        let mut view = Exposures::new();
        let cell = CellId(1);
        let all = ChangeSet {
            holdings: holdings.iter().map(|(i, v)| (cell, *i, *v)).collect(),
            ..ChangeSet::default()
        };
        view.refresh(&graph, &all, CostModel::default());
        let trade = ChangeSet {
            holdings: vec![(cell, InstrumentId(10_003), 100_000)],
            definition: Digest::ZERO,
            graph: None,
        };
        let undo = ChangeSet {
            holdings: vec![(cell, InstrumentId(10_003), -100_000)],
            definition: Digest::ZERO,
            graph: None,
        };
        b.iter(|| {
            view.refresh(&graph, &trade, CostModel::default());
            view.refresh(&graph, &undo, CostModel::default())
        });
    });
    group.finish();

    c.bench_function("lens/build_graph", |b| b.iter(book));

    // One portfolio, larger and larger: the kernel should cost the same per
    // leaf whether there are ten thousand or a million of them.
    let mut group = c.benchmark_group("lens_scale");
    group.sample_size(20);
    for etfs in [2u32, 20, 200, 2_000] {
        let (graph, holdings) = scaled(etfs);
        let leaves: usize = holdings.iter().map(|(i, _)| graph.leaves(*i).0.len()).sum();
        group.throughput(Throughput::Elements(leaves as u64));
        group.bench_function(BenchmarkId::from_parameter(leaves), |b| {
            let mut scratch = Sparse::new(&graph);
            b.iter(|| reached(&graph, &holdings, &mut scratch));
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
