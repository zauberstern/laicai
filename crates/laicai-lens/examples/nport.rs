//! Look-through over a quarter of real fund filings.
//!
//! Reads the files `scripts/real/prepare.sql` writes from the SEC's Form
//! N-PORT data and the client portfolios `scripts/real/run.py` draws over
//! them, builds the graph, and answers for every client: which ten
//! issuers do you hold most of, through however many funds?
//!
//!     cargo run --release -p laicai-lens --example nport -- <dir> <runs>
//!
//! Prints the timings as JSON, in nanoseconds, and writes the answers to
//! `<dir>/laicai.tsv` so that the other engines can be held to them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;
use std::{env, fs, process};

use laicai_core::{InstrumentId, IssuerId, Ppb};
use laicai_lens::view::to_minor;
use laicai_lens::{Graph, GraphError, Node, Sparse};

/// Issuers shown per client.
const TOP: usize = 10;

fn fields(path: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        process::exit(2)
    });
    text.lines()
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn number<T: std::str::FromStr>(text: &str) -> T {
    text.parse().unwrap_or_else(|_| {
        eprintln!("not a number: {text}");
        process::exit(2)
    })
}

/// Issuer `i` is instrument `i`, a leaf; fund `f` is instrument
/// `issuers + f`.
fn nodes(dir: &str) -> (BTreeMap<InstrumentId, Node>, u32) {
    let issuers = u32::try_from(fields(&format!("{dir}/issuers.tsv")).len()).expect("issuers fit");
    let mut nodes: BTreeMap<InstrumentId, Node> = (0..issuers)
        .map(|i| (InstrumentId(i), Node::Leaf(IssuerId(i))))
        .collect();
    // A fund that reported nothing this engine can place is still a fund
    // others may hold; it looks through to nothing.
    for fund in 0..fields(&format!("{dir}/funds.tsv")).len() {
        let fund = u32::try_from(fund).expect("funds fit");
        nodes.insert(InstrumentId(issuers + fund), Node::Fund(Vec::new()));
    }
    for row in fields(&format!("{dir}/edges.tsv")) {
        let fund = InstrumentId(issuers + number::<u32>(&row[0]));
        let child = number::<u32>(&row[2]) + if row[1] == "f" { issuers } else { 0 };
        let Node::Fund(parts) = nodes.entry(fund).or_insert_with(|| Node::Fund(Vec::new())) else {
            unreachable!("funds are numbered after issuers")
        };
        parts.push((InstrumentId(child), Ppb(number(&row[3]))));
    }
    (nodes, issuers)
}

fn clients(dir: &str, issuers: u32) -> Vec<Vec<(InstrumentId, i128)>> {
    let mut books: Vec<Vec<(InstrumentId, i128)>> = Vec::new();
    for row in fields(&format!("{dir}/clients.tsv")) {
        let client: usize = number(&row[0]);
        if books.len() <= client {
            books.resize(client + 1, Vec::new());
        }
        books[client].push((
            InstrumentId(issuers + number::<u32>(&row[1])),
            number(&row[2]),
        ));
    }
    books
}

/// The ten largest exposures in cents, largest first, ties by issuer.
fn top(
    graph: &Graph,
    scratch: &mut Sparse,
    book: &[(InstrumentId, i128)],
) -> Vec<(IssuerId, i128)> {
    let mut rows: Vec<(IssuerId, i128)> = graph
        .exposure(book, scratch)
        .filter(|(issuer, _)| *issuer != IssuerId::UNMAPPED)
        .map(|(issuer, scaled)| (issuer, to_minor(scaled)))
        .collect();
    rows.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    rows.truncate(TOP);
    rows
}

fn nanos(since: Instant) -> u128 {
    since.elapsed().as_nanos()
}

fn list(values: &[u128]) -> String {
    let parts: Vec<String> = values.iter().map(u128::to_string).collect();
    format!("[{}]", parts.join(","))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let (Some(dir), Some(runs)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: nport <dir> <runs>");
        process::exit(2)
    };
    let runs: usize = number(runs);
    let (nodes, issuers) = nodes(dir);
    let books = clients(dir, issuers);

    let mut flatten = Vec::with_capacity(runs);
    let mut graph = None;
    for _ in 0..runs.max(1) {
        let input = nodes.clone();
        let start = Instant::now();
        let built = Graph::build(input);
        flatten.push(nanos(start));
        graph = Some(built.unwrap_or_else(|refused| {
            if let GraphError::Cycle(funds) = &refused {
                for fund in funds {
                    eprintln!("cycle\t{}", fund.0 - issuers);
                }
            }
            eprintln!("the graph was refused: {refused:?}");
            process::exit(3)
        }));
    }
    let graph = graph.expect("at least one run");

    let mut scratch = Sparse::new(&graph);
    let mut all = Vec::with_capacity(runs);
    let mut each = Vec::with_capacity(runs * books.len());
    let mut answers = Vec::new();
    for _ in 0..runs.max(1) {
        answers.clear();
        let start = Instant::now();
        for book in &books {
            let one = Instant::now();
            answers.push(top(&graph, &mut scratch, book));
            each.push(nanos(one));
        }
        all.push(nanos(start));
    }

    let mut out = String::new();
    for (client, rows) in answers.iter().enumerate() {
        for (issuer, cents) in rows {
            let _ = writeln!(out, "{client}\t{}\t{cents}", issuer.0);
        }
    }
    fs::write(format!("{dir}/laicai.tsv"), out).expect("the answers are written");
    println!(
        "{{\"instruments\":{},\"leaves\":{},\"clients\":{},\"flatten_ns\":{},\"all_clients_ns\":{},\"client_ns\":{}}}",
        graph.len(),
        graph.leaf_count(),
        books.len(),
        list(&flatten),
        list(&all),
        list(&each),
    );
}
