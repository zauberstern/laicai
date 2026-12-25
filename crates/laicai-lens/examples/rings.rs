//! Look-through over fund filings as they were filed, rings and all.
//!
//!     cargo run --release -p laicai-lens --example rings -- \
//!         <funds.tsv> <issuers.tsv> <edges.tsv> flatten <runs> [<lines to>]
//!     ... correct <funds to correct> <seed>
//!
//! `flatten` builds the graph `runs` times and prints the nanoseconds each
//! took, how many funds each ring has, and how many lines there are. Given
//! somewhere to write to, it writes every fund's lines: fund, then `i` and
//! an issuer or `u` for what is left out, then parts per billion.
//!
//! `correct` takes that many funds drawn from the seed and every fund in a
//! ring. For each it moves a tenth of the fund's largest line to nowhere,
//! brings the graph forward, and builds it afresh to compare. It prints both
//! times and how many funds were worked out again. `scripts/real/rings.py`
//! drives it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;
use std::{env, fs, process};

use laicai_core::{InstrumentId, IssuerId, Ppb};
use laicai_lens::{Graph, GraphError, Node};

fn lines_of(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        process::exit(2)
    })
}

fn number<T: std::str::FromStr>(text: &str) -> T {
    text.parse().unwrap_or_else(|_| {
        eprintln!("not a number: {text}");
        process::exit(2)
    })
}

/// Issuer `i` is instrument `i`, a leaf; fund `f` is instrument
/// `issuers + f`.
fn nodes(funds: &str, issuers: &str, edges: &str) -> (BTreeMap<InstrumentId, Node>, u32) {
    let count = |path: &str| u32::try_from(lines_of(path).lines().count()).expect("fits");
    let (funds, issuers) = (count(funds), count(issuers));
    let mut parts: Vec<Vec<(InstrumentId, Ppb)>> = vec![Vec::new(); funds as usize];
    for line in lines_of(edges).lines() {
        let row: Vec<&str> = line.split('\t').collect();
        let child = number::<u32>(row[2]) + if row[1] == "f" { issuers } else { 0 };
        parts[number::<usize>(row[0])].push((InstrumentId(child), Ppb(number(row[3]))));
    }
    let leaves = (0..issuers).map(|i| (InstrumentId(i), Node::Leaf(IssuerId(i))));
    let funds = (issuers..)
        .map(InstrumentId)
        .zip(parts.into_iter().map(Node::Fund));
    (leaves.chain(funds).collect(), issuers)
}

fn build(nodes: BTreeMap<InstrumentId, Node>, issuers: u32) -> Graph {
    Graph::build(nodes).unwrap_or_else(|refused| {
        if let GraphError::Cycle(funds) = &refused {
            for fund in funds {
                eprintln!("closed\t{}", fund.0 - issuers);
            }
        }
        eprintln!("the graph was refused");
        process::exit(3)
    })
}

fn flatten(nodes: &BTreeMap<InstrumentId, Node>, issuers: u32, runs: usize, to: Option<&String>) {
    let mut took = Vec::new();
    let mut last = None;
    for _ in 0..runs.max(1) {
        let input = nodes.clone();
        drop(last.take());
        let start = Instant::now();
        let graph = build(input, issuers);
        took.push(start.elapsed().as_nanos());
        last = Some(graph);
    }
    let graph = last.expect("at least one run");
    let rings: Vec<usize> = graph.rings().map(|ring| ring.len()).collect();
    println!(
        "{{\"flatten_ns\":{took:?},\"rings\":{rings:?},\"lines\":{}}}",
        graph.leaf_count() - issuers as usize
    );
    if let Some(to) = to {
        let mut out = String::new();
        for fund in graph.nodes().keys().filter(|id| id.0 >= issuers) {
            let (held, weights) = graph.leaves(*fund);
            for (issuer, w) in held.iter().zip(weights) {
                let fund = fund.0 - issuers;
                let _ = match *issuer {
                    IssuerId::UNMAPPED => writeln!(out, "{fund}\tu\t0\t{w}"),
                    IssuerId(issuer) => writeln!(out, "{fund}\ti\t{issuer}\t{w}"),
                };
            }
        }
        fs::write(to, out).expect("the lines are written");
    }
}

fn correct(nodes: BTreeMap<InstrumentId, Node>, issuers: u32, some: usize, mut draw: u64) {
    let funds: Vec<InstrumentId> = nodes
        .iter()
        .filter(|(_, node)| matches!(node, Node::Fund(parts) if !parts.is_empty()))
        .map(|(id, _)| *id)
        .collect();
    let mut graph = build(nodes, issuers);
    let mut which: Vec<InstrumentId> = graph.rings().flatten().collect();
    for _ in 0..some {
        // SplitMix64.
        draw = draw.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = draw;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let at = usize::try_from((z ^ (z >> 31)) % funds.len() as u64).expect("fits");
        which.push(funds[at]);
    }
    for id in which {
        let Some(Node::Fund(parts)) = graph.node(id) else {
            unreachable!("drawn from the funds")
        };
        let mut parts = parts.clone();
        let largest = parts.iter_mut().max_by_key(|(_, w)| *w).expect("not empty");
        largest.1.0 -= largest.1.0 / 10;
        let start = Instant::now();
        let again = graph
            .amend(BTreeMap::from([(id, parts)]))
            .expect("less is still valid");
        let forward = start.elapsed().as_nanos();
        let input = graph.nodes().clone();
        let start = Instant::now();
        let fresh = build(input, issuers);
        let afresh = start.elapsed().as_nanos();
        let equal = graph.digest() == fresh.digest()
            && graph.slots() == fresh.slots()
            && graph
                .nodes()
                .keys()
                .all(|id| graph.leaves(*id) == fresh.leaves(*id));
        println!(
            "{}\t{forward}\t{afresh}\t{}\t{equal}",
            id.0 - issuers,
            again.len()
        );
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [funds, issuers, edges, what, some, rest @ ..] = &args[..] else {
        eprintln!(
            "usage: rings <funds> <issuers> <edges> flatten <runs> [<to>] | correct <n> <seed>"
        );
        process::exit(2)
    };
    let (nodes, issuers) = nodes(funds, issuers, edges);
    match what.as_str() {
        "flatten" => flatten(&nodes, issuers, number(some), rest.first()),
        "correct" => {
            let seed = rest.first().map_or(1, |seed| number(seed));
            correct(nodes, issuers, number(some), seed);
        }
        other => {
            eprintln!("{other}: flatten or correct");
            process::exit(2)
        }
    }
}
