//! Latency of whole agent calls, one sample per call, as percentiles.
//!
//! Criterion reports a mean and its confidence interval, which is the right
//! tool for "did this get slower". It is the wrong tool for "how bad is a
//! bad call", so this records every call and prints the distribution, in
//! windows, so a cost that grows with the length of the log shows up as a
//! slope instead of hiding in an average.
//!
//! ```text
//! cargo run --release -p laicai-sim --example latency -- 200000 > latency.json
//! ```

use std::time::Instant;

use laicai_flow::{Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys};
use serde_json::{Value, json};

const WINDOWS: usize = 8;

fn percentile(sorted: &[u64], per_mille: usize) -> u64 {
    sorted[((sorted.len() - 1) * per_mille).div_ceil(1000)]
}

fn summary(samples: &mut [u64]) -> Value {
    samples.sort_unstable();
    json!({
        "calls": samples.len(),
        "p50_ns": percentile(samples, 500),
        "p90_ns": percentile(samples, 900),
        "p99_ns": percentile(samples, 990),
        "p999_ns": percentile(samples, 999),
        "max_ns": samples.last(),
    })
}

fn main() {
    let calls: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let tools = [
        ("nav", json!({})),
        ("exposure", json!({ "top": 5 })),
        (
            "verify_claims",
            json!({ "text": "Der Wert liegt bei 408.952,96 EUR, davon 4,2 % in Fonds." }),
        ),
    ];
    let mut report = serde_json::Map::new();
    for (tool, args) in tools {
        let (world, _) = fixture::office();
        let keys = Keys {
            notary: [1; 32],
            pseudonyms: [2; 32],
        };
        let mut gateway = Gateway::new(
            world,
            Grant::new("bench", ADLER, &Tool::ALL, u64::MAX, 1),
            Policy::shipped(),
            &keys,
        );
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let mut samples = Vec::with_capacity(calls);
        let started = Instant::now();
        for _ in 0..calls {
            let at = Instant::now();
            let reply = gateway.handle(&request);
            samples.push(u64::try_from(at.elapsed().as_nanos()).unwrap_or(u64::MAX));
            // The host would write these out; here they only need to not pile up.
            drop((reply, gateway.take_archive(), gateway.drain_commands()));
        }
        let nanos = started.elapsed().as_nanos().max(1);
        let windows: Vec<Value> = samples
            .chunks_mut(calls.div_ceil(WINDOWS))
            .enumerate()
            .map(|(i, window)| {
                let mut w = summary(window);
                w["log_entries_before"] = json!(i * calls.div_ceil(WINDOWS));
                w
            })
            .collect();
        let mut all = summary(&mut samples);
        all["calls_per_second"] = json!(calls as u128 * 1_000_000_000 / nanos);
        all["windows"] = json!(windows);
        report.insert(tool.to_owned(), all);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&Value::Object(report)).expect("plain JSON")
    );
}
