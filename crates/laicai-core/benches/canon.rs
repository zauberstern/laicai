//! Canonical JSON and hashing: the two things done to every answer before
//! it is logged.

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use laicai_core::{Domain, canon};
use serde_json::json;

fn bench(c: &mut Criterion) {
    let lines: Vec<_> = (0..40)
        .map(|i| json!({ "issuer": format!("cp:{i:016x}"), "value": "12345.67", "share_ppb": 25_000_000 + i }))
        .collect();
    let answer = json!({ "cell": 1, "as_of": 20_261_220, "currency": "EUR", "lines": lines });
    let text = canon::to_string(&answer).expect("no floats");

    let mut group = c.benchmark_group("core");
    group.throughput(Throughput::Bytes(text.len() as u64));
    group.bench_function("canonical_json", |b| b.iter(|| canon::to_string(&answer)));
    group.bench_function("blake3", |b| {
        b.iter(|| Domain::Receipt.hash(text.as_bytes()));
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
