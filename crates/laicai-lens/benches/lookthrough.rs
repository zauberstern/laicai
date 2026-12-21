//! Look-through over a graph shaped like a real multi-asset book: 20 ETFs of
//! 500 names each, 3 funds of funds over them, and a portfolio holding all
//! of it plus 200 direct lines. About 10,000 leaves reached per refresh.

use std::collections::BTreeMap;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use laicai_core::{CellId, Digest, InstrumentId, IssuerId, Ppb};
use laicai_lens::batch::Block;
use laicai_lens::{ChangeSet, CostModel, Exposures, Graph, Node, many};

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

fn bench(c: &mut Criterion) {
    let (graph, holdings) = book();
    let leaves: usize = holdings.iter().map(|(i, _)| graph.leaves(*i).0.len()).sum();
    let mut group = c.benchmark_group("lens");
    group.throughput(Throughput::Elements(leaves as u64));

    group.bench_function("kernel", |b| {
        let mut acc = vec![0i128; graph.slots().len()];
        b.iter(|| {
            acc.fill(0);
            graph.accumulate(&holdings, &mut acc)
        });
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
            let mut acc = vec![0i128; graph.slots().len()];
            b.iter(|| {
                acc.fill(0);
                graph.accumulate(&holdings, &mut acc)
            });
        });
    }
    group.finish();
}

fn portfolios(c: &mut Criterion) {
    let (graph, holdings) = book();
    let leaves: usize = holdings.iter().map(|(i, _)| graph.leaves(*i).0.len()).sum();

    // Many portfolios of the same shape, by number of worker threads.
    let mut group = c.benchmark_group("lens_many");
    let portfolios = 4_096usize;
    let books: Vec<Vec<(InstrumentId, i128)>> = (0..portfolios)
        .map(|k| {
            let scale = 1 + (k % 7) as i128;
            holdings.iter().map(|(i, v)| (*i, v * scale)).collect()
        })
        .collect();
    let mut out = vec![0i128; portfolios * graph.slots().len()];
    group.throughput(Throughput::Elements((leaves * portfolios) as u64));
    group.sample_size(20);
    for workers in [1usize, 2, 4, 8] {
        group.bench_function(BenchmarkId::new("workers", workers), |b| {
            b.iter(|| many::exposures(&graph, &books, &mut out, workers));
        });
    }
    group.finish();

    // The vector kernel against the scalar one, same portfolios, one thread.
    let mut group = c.benchmark_group("lens_batch");
    group.sample_size(20);
    for width in [8usize, 64, 512] {
        let mut block = Block::new(width);
        for (inst, _) in &holdings {
            let row: Vec<i128> = books[..width]
                .iter()
                .map(|b| b.iter().find(|(i, _)| i == inst).map_or(0, |(_, v)| *v))
                .collect();
            block.push(*inst, &row).expect("fits two limbs");
        }
        group.throughput(Throughput::Elements((leaves * width) as u64));
        group.bench_function(BenchmarkId::new("scalar", width), |b| {
            b.iter(|| {
                many::exposures(
                    &graph,
                    &books[..width],
                    &mut out[..width * graph.slots().len()],
                    1,
                )
            });
        });
        group.bench_function(BenchmarkId::new("vector", width), |b| {
            let mut totals = vec![0i128; graph.slots().len() * width];
            b.iter(|| {
                totals.fill(0);
                block.accumulate(&graph, &mut totals)
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench, portfolios);
criterion_main!(benches);
