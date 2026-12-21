//! What one agent call costs, end to end: JSON-RPC in, policy, tool, guards,
//! log append, signed head, receipt, JSON-RPC out.

use criterion::{Criterion, criterion_group, criterion_main};
use laicai_flow::{Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys};
use serde_json::json;

fn calls(c: &mut Criterion) {
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let mut g = Gateway::new(
        world,
        Grant::new("bench", ADLER, &Tool::ALL, u64::MAX, 1),
        Policy::shipped(),
        &keys,
    );
    let mut group = c.benchmark_group("call");
    for (tool, args) in [
        ("nav", json!({})),
        ("exposure", json!({ "top": 5 })),
        (
            "verify_claims",
            json!({ "text": "Der Wert liegt bei 408.952,96 EUR, davon 4,2 % in Fonds." }),
        ),
    ] {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        group.bench_function(tool, |b| b.iter(|| g.handle(&request)));
    }
    group.finish();
}

criterion_group!(benches, calls);
criterion_main!(benches);
