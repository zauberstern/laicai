//! Posts a public dataset of mobile-money transfers, durably.
//!
//! Reads the transfers `scripts/real/paysim.sql` writes from the `PaySim` set,
//! opens an account for every party, and posts every transfer in batches
//! through a journal that is flushed to the disk before each batch is
//! applied.
//!
//!     cargo run --release -p laicai-book --example paysim -- <dir> <runs>
//!
//! Prints the timings as JSON, in nanoseconds, and writes every thousandth
//! account's balance to `<dir>/laicai.tsv` for the other ledgers to be
//! held to.

use std::fmt::Write as _;
use std::time::Instant;
use std::{env, fs, process};

use laicai_book::{Account, Command, DurableBook, Ledger, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};

/// Transfers per flush: TigerBeetle's batch.
const BATCH: usize = 8_190;
/// One account in this many has its balance written out.
const SAMPLE: usize = 1_000;

fn number<T: std::str::FromStr>(text: &str) -> T {
    text.parse().unwrap_or_else(|_| {
        eprintln!("not a number: {text}");
        process::exit(2)
    })
}

fn list(values: &[u128]) -> String {
    let parts: Vec<String> = values.iter().map(u128::to_string).collect();
    format!("[{}]", parts.join(","))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let (Some(dir), Some(runs)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: paysim <dir> <runs>");
        process::exit(2)
    };
    let runs: usize = number(runs);
    let ledger = Ledger::currency(Currency::USD);
    let text = fs::read_to_string(format!("{dir}/transfers.tsv")).unwrap_or_else(|e| {
        eprintln!("{dir}/transfers.tsv: {e}");
        process::exit(2)
    });
    let mut accounts = 0u128;
    let transfers: Vec<Transfer> = text
        .lines()
        .zip(1u128..)
        .map(|(line, id)| {
            let mut fields = line.split('\t');
            let mut next = || fields.next().unwrap_or_default();
            let (debit, credit, cents): (u128, u128, u128) =
                (number(next()), number(next()), number(next()));
            accounts = accounts.max(debit).max(credit);
            Transfer::new(
                TransferId(id),
                AccountId(debit),
                AccountId(credit),
                cents,
                ledger,
                20_250_630,
            )
        })
        .collect();
    drop(text);

    let path = std::path::PathBuf::from(format!("{dir}/laicai.journal"));
    let (mut open, mut post, mut each) = (Vec::new(), Vec::new(), Vec::new());
    let mut sample = String::new();
    for _ in 0..runs.max(1) {
        let _ = fs::remove_file(&path);
        let (mut book, _) = DurableBook::open_file(&path).expect("an empty journal opens");
        let start = Instant::now();
        let ids: Vec<u128> = (1..=accounts).collect();
        for chunk in ids.chunks(BATCH) {
            let accounts = chunk
                .iter()
                .map(|id| Account::new(AccountId(*id), CellId(1), ledger, code::CASH))
                .collect();
            let now = book.book().clock();
            book.submit(&Command::CreateAccounts { now, accounts })
                .expect("the disk takes it");
        }
        open.push(start.elapsed().as_nanos());

        each.clear();
        let start = Instant::now();
        for batch in transfers.chunks(BATCH) {
            let one = Instant::now();
            let now = book.book().clock();
            book.submit(&Command::CreateTransfers {
                now,
                transfers: batch.to_vec(),
            })
            .expect("the disk takes it");
            each.push(one.elapsed().as_nanos());
        }
        post.push(start.elapsed().as_nanos());

        sample.clear();
        for id in (1..=accounts).step_by(SAMPLE) {
            let balance = book
                .book()
                .account(AccountId(id))
                .map_or(0, Account::credit_balance);
            let _ = writeln!(sample, "{id}\t{balance}");
        }
        book.book().check().expect("the book's own invariants hold");
    }
    let _ = fs::remove_file(&path);
    fs::write(format!("{dir}/laicai.tsv"), sample).expect("the balances are written");
    println!(
        "{{\"accounts\":{accounts},\"transfers\":{},\"batch\":{BATCH},\"open_ns\":{},\"post_ns\":{},\"batch_ns\":{}}}",
        transfers.len(),
        list(&open),
        list(&post),
        list(&each),
    );
}
