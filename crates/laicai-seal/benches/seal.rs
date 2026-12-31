//! How fast the log takes entries and hands out proofs.

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use laicai_core::Domain;
use laicai_seal::tree::{verify_consistency, verify_inclusion};
use laicai_seal::{Log, Notary, Tree};

fn append(c: &mut Criterion) {
    let payload = [7u8; 256];
    let mut group = c.benchmark_group("seal");
    group.throughput(Throughput::Elements(10_000));
    group.bench_function("append_and_sign_10k_entries", |b| {
        b.iter(|| {
            let mut log = Log::new(Notary::from_seed(&[1; 32]));
            for i in 0u64..10_000 {
                log.append(Domain::Receipt.hash(&(i % 512).to_le_bytes()), &payload);
            }
            log.sign(1)
        });
    });
    // A log that has been asked a million different things, and a flush of
    // as many answers as share a signature under load.
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    for i in 0u64..1_000_000 {
        log.append(Domain::Receipt.hash(&i.to_le_bytes()), &payload);
    }
    log.sign(1);
    for flush in [1u64, 16, 256] {
        group.throughput(Throughput::Elements(flush));
        let mut i = 0u64;
        group.bench_with_input(
            BenchmarkId::new("sign_a_flush_of", flush),
            &flush,
            |b, &n| {
                b.iter(|| {
                    for _ in 0..n {
                        i += 1;
                        let known = i.wrapping_mul(0x9e37_79b9_7f4a_7c15) % 1_000_000;
                        log.append(Domain::Receipt.hash(&known.to_le_bytes()), &payload);
                    }
                    log.sign(i)
                });
            },
        );
    }
    group.finish();
}

fn proofs(c: &mut Criterion) {
    let mut tree = Tree::new();
    for i in 0u64..1_000_000 {
        tree.push(Domain::SealLeaf.hash(&i.to_le_bytes()));
    }
    let mut group = c.benchmark_group("seal_proofs");
    for size in [1_000u64, 10_000, 100_000, 1_000_000] {
        group.bench_with_input(BenchmarkId::new("inclusion", size), &size, |b, &n| {
            b.iter(|| tree.inclusion(n / 3, n).unwrap());
        });
        group.bench_with_input(BenchmarkId::new("consistency", size), &size, |b, &n| {
            b.iter(|| tree.consistency(n / 3, n).unwrap());
        });
    }
    group.finish();

    // What a client pays to check a proof it was handed.
    let mut group = c.benchmark_group("seal_verify");
    for size in [1_000u64, 10_000, 100_000, 1_000_000] {
        let root = tree.root_at(size).unwrap();
        let old = tree.root_at(size / 3).unwrap();
        let leaf = tree.leaf(size / 3).unwrap();
        let inclusion = tree.inclusion(size / 3, size).unwrap();
        let consistency = tree.consistency(size / 3, size).unwrap();
        group.bench_function(BenchmarkId::new("inclusion", size), |b| {
            b.iter(|| verify_inclusion(&leaf, size / 3, size, &inclusion, &root));
        });
        group.bench_function(BenchmarkId::new("consistency", size), |b| {
            b.iter(|| verify_consistency(size / 3, &old, size, &root, &consistency));
        });
    }
    group.finish();
}

fn heads(c: &mut Criterion) {
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    log.append(Domain::Receipt.hash(b"one"), &[7u8; 256]);
    let key = log.public();
    let mut group = c.benchmark_group("seal_head");
    let mut at = 0;
    group.bench_function("sign", |b| {
        b.iter(|| {
            at += 1;
            log.sign(at)
        });
    });
    let head = log.sign(1);
    group.bench_function("verify", |b| b.iter(|| head.verify(&key)));
    group.finish();
}

criterion_group!(benches, append, proofs, heads);
criterion_main!(benches);
