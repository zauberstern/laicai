//! How fast a payment house is, in memory, on payments from a file.
//!
//!     cargo run --release -p laicai-gate --example releases -- <script> once <runs>
//!     ... <script> day
//!
//! A script is lines of `open <party> <balance>` and then lines of
//! `pay <n> <from> <to> <amount>`, the payments numbered from nought and the
//! parties from one.
//!
//! `once` takes the payments for one queue that waits, says which of them
//! can settle together, and proves it, `runs` times. It prints how many
//! settle, what they come to, and for each run the nanoseconds the answer
//! and the proof took.
//!
//! `day` gives a house the payments one after the other. It prints the
//! nanoseconds for all of them and for the slowest, and then for every
//! payment the number of the one with which it settled, or a dash.
//! `scripts/real/payday.py` drives it.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::Instant;
use std::{env, fs, process};

use laicai_book::{DurableBook, Ledger, MemStorage};
use laicai_core::{CellId, Currency};
use laicai_gate::paying::release::{Half, Payment, Question, Queue, release, verify};
use laicai_gate::paying::{House, Name, Order, Sum};

fn stop(why: &str) -> ! {
    eprintln!("{why}");
    process::exit(2)
}

fn number<T: std::str::FromStr>(text: &str) -> T {
    text.parse()
        .unwrap_or_else(|_| stop(&format!("not a number: {text}")))
}

/// What each party has, the first party's first, and the payments as from,
/// to and amount.
fn read(path: &str) -> (Vec<u64>, Vec<(u32, u32, u64)>) {
    let text = fs::read_to_string(path).unwrap_or_else(|e| stop(&format!("{path}: {e}")));
    let (mut balances, mut payments) = (Vec::new(), Vec::new());
    for line in text.lines() {
        match line.split(' ').collect::<Vec<_>>()[..] {
            ["open", _, balance] => balances.push(number(balance)),
            ["pay", _, from, to, amount] => {
                payments.push((number(from), number(to), number(amount)));
            }
            _ => {}
        }
    }
    (balances, payments)
}

fn once(balances: &[u64], payments: &[(u32, u32, u64)], runs: usize) {
    let mut times = String::new();
    let mut said = None;
    for _ in 0..runs {
        let start = Instant::now();
        let queue = |balance: &u64| Queue {
            balance: i128::from(*balance),
            kept: 0,
            room: None,
        };
        let payment = |(from, to, amount): &(u32, u32, u64)| Payment {
            from: from - 1,
            to: to - 1,
            amount: *amount,
            urgent: false,
            half: Half::Not,
        };
        let question = Question {
            queues: balances.iter().map(queue).collect(),
            pairs: Vec::new(),
            payments: payments.iter().map(payment).collect(),
        };
        let answer = release(&question).expect("the question is fit");
        let answered = start.elapsed();
        let start = Instant::now();
        let count = verify(&question, &answer).expect("the answer is proven");
        let proven = start.elapsed();
        let goes = payments.iter().zip(&answer.settles).filter(|(_, go)| **go);
        said = Some((count, goes.map(|(p, _)| u128::from(p.2)).sum::<u128>()));
        let _ = writeln!(times, "{} {}", answered.as_nanos(), proven.as_nanos());
    }
    let (count, value) = said.unwrap_or_default();
    print!("{count} {value}\n{times}");
}

fn day(balances: &[u64], payments: &[(u32, u32, u64)]) {
    let asset = Ledger::currency(Currency::USD);
    let sum = |amount: u64| Sum { asset, amount };
    let parties: BTreeSet<u32> = (1..).zip(balances).map(|(party, _)| party).collect();
    let mut house = House::new(CellId(1), parties, BTreeSet::from([asset]));
    let (mut books, _) = DurableBook::open(MemStorage::default()).expect("an empty journal opens");
    for command in house.open(books.book()) {
        books.submit(&command).expect("written");
    }
    // Any day will do; all of it happens in one second of it.
    let told = house.time(&mut books, 20_000 * 86_400);
    told.expect("written").expect("the first time told");
    for (party, balance) in (1..).zip(balances).filter(|(_, b)| **b > 0) {
        let brought = house.bring(&mut books, Name { party, key: 0 }, sum(*balance));
        brought.expect("written").expect("taken");
    }
    let mut with: Vec<Option<u64>> = vec![None; payments.len()];
    let start = Instant::now();
    let (mut before, mut slowest) = (start, 0);
    for (n, (from, to, amount)) in (0u64..).zip(payments) {
        let order = Order {
            name: Name {
                party: *from,
                key: n + 1,
            },
            to: *to,
            sum: sum(*amount),
            priority: 5,
            against: None,
            from: 0,
            till: None,
        };
        let done = house.pay(&mut books, &order).expect("written");
        let (_, effects) = done.unwrap_or_else(|why| stop(&format!("payment {n}: {why}")));
        for name in effects.settled {
            let place = usize::try_from(name.key - 1).expect("fits");
            with[place] = Some(n);
        }
        let now = Instant::now();
        slowest = slowest.max((now - before).as_nanos());
        before = now;
    }
    let mut said = format!("{} {slowest}\n", start.elapsed().as_nanos());
    house.check(books.book()).expect("the house adds up");
    for n in with {
        let _ = match n {
            Some(n) => writeln!(said, "{n}"),
            None => writeln!(said, "-"),
        };
    }
    print!("{said}");
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [path, "once", runs] => {
            let (balances, payments) = read(path);
            once(&balances, &payments, number(runs));
        }
        [path, "day"] => {
            let (balances, payments) = read(path);
            day(&balances, &payments);
        }
        _ => stop("releases <script> once <runs>, or releases <script> day"),
    }
}
