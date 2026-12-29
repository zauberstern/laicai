//! One program, one question, one file of payments.
//!
//!     race-paying <laicai | unjam | gridlock> once <script> <runs>
//!     race-paying <laicai | unjam | gridlock> day <script> <seconds at most>
//!
//! A script is lines of `open <party> <balance>` and then lines of
//! `pay <n> <from> <to> <amount>`, the payments numbered from nought and the
//! parties from one.
//!
//! `once` takes the payments for one queue that waits and asks which of them
//! settle together. It prints for each run the nanoseconds from the payments
//! in memory to the answer, then of these the ones after its own model of
//! them was built; laicai adds what its proof took. `day` gives the payments
//! one after the other and settles whatever can after each. It prints the
//! nanoseconds for all, for the slowest, and how many it got through before
//! its time was up. Then either prints the answer: for each payment, the
//! number of the one with which it settled, or a dash.

use std::collections::BTreeSet;
use std::time::Instant;
use std::{env, fs, process};

use laicai_book::{DurableBook, Ledger, MemStorage};
use laicai_core::{CellId, Currency};
use laicai_gate::paying::release::{Half, Payment, Question, Queue, release, verify};
use laicai_gate::paying::{House, Name, Order, Sum};
use unjam::model::InstanceBuilder;
use unjam::money::Amount;

type Pay = (u32, u32, u64);
/// With which payment each settled.
type Settled = Vec<Option<usize>>;

fn number<T: std::str::FromStr>(text: &str) -> T {
    text.parse()
        .unwrap_or_else(|_| panic!("not a number: {text}"))
}

fn read(path: &str) -> (Vec<u64>, Vec<Pay>) {
    let text = fs::read_to_string(path).expect("the script is there");
    let (mut balances, mut payments) = (Vec::new(), Vec::new());
    for line in text.lines() {
        match line.split(' ').collect::<Vec<_>>()[..] {
            ["open", _, balance] => balances.push(number(balance)),
            ["pay", _, from, to, amount] => {
                payments.push((number(from), number(to), number(amount)));
            }
            _ => panic!("{line}"),
        }
    }
    (balances, payments)
}

/// The answer, and the nanoseconds: all of them, those after the model was
/// built, and those of a proof.
type Once = (Vec<bool>, [u128; 3]);

fn laicai_once(balances: &[u64], payments: &[Pay]) -> Once {
    let start = Instant::now();
    let queue = |balance: &u64| Queue {
        balance: i128::from(*balance),
        kept: 0,
        room: None,
    };
    let payment = |(from, to, amount): &Pay| Payment {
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
    let built = Instant::now();
    let answer = release(&question).expect("the question is fit");
    let answered = Instant::now();
    verify(&question, &answer).expect("the answer is proven");
    let times = [
        (answered - start).as_nanos(),
        (answered - built).as_nanos(),
        answered.elapsed().as_nanos(),
    ];
    (answer.settles, times)
}

/// unjam's model of a queue. It wants a name for every account, and gets it
/// ready made.
fn instance(
    names: &[String],
    balances: &[i128],
    payments: impl Iterator<Item = Pay>,
) -> unjam::model::Instance {
    let mut model = InstanceBuilder::new(0).expect("no decimals");
    let accounts: Vec<_> = names
        .iter()
        .zip(balances)
        .map(|(name, balance)| {
            model
                .account(name, Amount::from_minor(*balance))
                .expect("a new account")
        })
        .collect();
    for (from, to, amount) in payments {
        let (from, to) = (accounts[from as usize - 1], accounts[to as usize - 1]);
        model
            .payment(from, to, Amount::from_minor(amount.into()))
            .expect("a good payment");
    }
    model.build().expect("a good model")
}

fn names(balances: &[u64]) -> Vec<String> {
    (1..=balances.len()).map(|n| format!("P{n}")).collect()
}

fn unjam_once(balances: &[u64], payments: &[Pay]) -> Once {
    let names = names(balances);
    let start = Instant::now();
    let balances: Vec<i128> = balances.iter().map(|b| i128::from(*b)).collect();
    let model = instance(&names, &balances, payments.iter().copied());
    let built = Instant::now();
    let answer = unjam::engine::resolve(&model).expect("it takes such a model");
    let times = [start.elapsed().as_nanos(), built.elapsed().as_nanos(), 0];
    let mut settles = vec![false; payments.len()];
    for payment in &answer.settled {
        settles[*payment as usize] = true;
    }
    (settles, times)
}

fn gridlock(balances: &[u64], names: &[String]) -> gridlock::Clearing {
    let mut house = gridlock::Clearing::new();
    for (name, balance) in names.iter().zip(balances) {
        let balance = i64::try_from(*balance).expect("fits");
        house.open(name, balance, 0).expect("a new bank");
    }
    house
}

fn gridlock_once(balances: &[u64], payments: &[Pay]) -> Once {
    let names = names(balances);
    let ids: Vec<String> = (0..payments.len()).map(|n| n.to_string()).collect();
    let start = Instant::now();
    let mut house = gridlock(balances, &names);
    for ((from, to, amount), id) in payments.iter().zip(&ids) {
        let (from, to) = (&names[*from as usize - 1], &names[*to as usize - 1]);
        house
            .submit(id, from, to, *amount, 0)
            .expect("a good payment");
    }
    let built = Instant::now();
    let report = house.resolve();
    let times = [start.elapsed().as_nanos(), built.elapsed().as_nanos(), 0];
    if !report.complete {
        println!("gave up after {} steps and {} ns", report.nodes, times[1]);
        process::exit(0);
    }
    let mut settles = vec![false; payments.len()];
    for id in &report.settled {
        settles[number::<usize>(id)] = true;
    }
    (settles, times)
}

fn once(ask: fn(&[u64], &[Pay]) -> Once, balances: &[u64], payments: &[Pay], runs: u32) {
    let mut settles = Vec::new();
    for _ in 0..runs {
        let (answer, [all, solved, proof]) = ask(balances, payments);
        println!("{all} {solved} {proof}");
        settles = answer;
    }
    let last = payments.len() - 1;
    let settled: Settled = settles.iter().map(|yes| yes.then_some(last)).collect();
    print(&settled);
}

fn print(settled: &Settled) {
    let mut text = String::new();
    for with in settled {
        text += &with.map_or("-".into(), |with| with.to_string());
        text.push('\n');
    }
    print!("{text}");
}

/// Gives a program the payments one by one until its time is up. `pay` says
/// which settled.
fn day(payments: &[Pay], seconds: u64, mut pay: impl FnMut(usize, Pay, &mut Vec<usize>)) {
    let mut with: Settled = vec![None; payments.len()];
    let mut settled = Vec::new();
    let start = Instant::now();
    let (mut before, mut slowest, mut done) = (start, 0, 0);
    for (n, payment) in payments.iter().enumerate() {
        pay(n, *payment, &mut settled);
        for m in settled.drain(..) {
            with[m] = Some(n);
        }
        let now = Instant::now();
        slowest = slowest.max((now - before).as_nanos());
        (before, done) = (now, n + 1);
        if (now - start).as_secs() >= seconds {
            break;
        }
    }
    println!("{} {slowest} {done}", (before - start).as_nanos());
    print(&with);
}

fn laicai_day(balances: &[u64], payments: &[Pay], seconds: u64) {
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
    day(payments, seconds, |n, (party, to, amount), settled| {
        let key = n as u64 + 1;
        let order = Order {
            name: Name { party, key },
            to,
            sum: sum(amount),
            priority: 5,
            against: None,
            from: 0,
            till: None,
        };
        let done = house.pay(&mut books, &order).expect("written");
        let (standing, effects) = done.expect("a good payment");
        if standing == laicai_gate::paying::Standing::Settled {
            settled.push(n);
        }
        settled.extend(effects.settled.iter().map(|name| name.key as usize - 1));
    });
}

/// unjam answers a question and keeps nothing, so somebody has to keep the
/// balances and the queue for it and ask again after every payment.
fn unjam_day(balances: &[u64], payments: &[Pay], seconds: u64) {
    let names = names(balances);
    let mut balances: Vec<i128> = balances.iter().map(|b| i128::from(*b)).collect();
    let mut waiting: Vec<(usize, Pay)> = Vec::new();
    // How many payments of each party wait.
    let mut has: Vec<usize> = vec![0; balances.len()];
    day(payments, seconds, |n, pay, settled| {
        let (from, to, amount) = (pay.0 as usize - 1, pay.1 as usize - 1, i128::from(pay.2));
        // What a careful keeper would not ask about. If nothing of the payer
        // waits and there is the money, it goes. It can set something free
        // only if the payee has something waiting.
        if has[from] == 0 && balances[from] >= amount {
            balances[from] -= amount;
            balances[to] += amount;
            settled.push(n);
            if has[to] == 0 {
                return;
            }
        } else {
            waiting.push((n, pay));
            has[from] += 1;
        }
        let model = instance(&names, &balances, waiting.iter().map(|(_, pay)| *pay));
        let answer = unjam::engine::resolve(&model).expect("it takes such a model");
        if answer.settled.is_empty() {
            return;
        }
        let mut goes = vec![false; waiting.len()];
        for payment in &answer.settled {
            goes[*payment as usize] = true;
        }
        let mut goes = goes.into_iter();
        waiting.retain(|(m, (from, to, amount))| {
            let goes = goes.next() == Some(true);
            if goes {
                balances[*from as usize - 1] -= i128::from(*amount);
                balances[*to as usize - 1] += i128::from(*amount);
                has[*from as usize - 1] -= 1;
                settled.push(*m);
            }
            !goes
        });
    });
}

fn gridlock_day(balances: &[u64], payments: &[Pay], seconds: u64) {
    let names = names(balances);
    let ids: Vec<String> = (0..payments.len()).map(|n| n.to_string()).collect();
    let mut house = gridlock(balances, &names);
    day(payments, seconds, |n, (from, to, amount), settled| {
        let (from, to) = (&names[from as usize - 1], &names[to as usize - 1]);
        house
            .submit(&ids[n], from, to, amount, 0)
            .expect("a good payment");
        // It settles nothing if it runs out of steps, and is asked again
        // with the next payment.
        settled.extend(house.resolve().settled.iter().map(|id| number::<usize>(id)));
    });
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [engine, what, path, much] = &args[..] else {
        panic!("race-paying <engine> <once | day> <script> <runs | seconds>");
    };
    let (balances, payments) = read(path);
    match (engine.as_str(), what.as_str()) {
        ("laicai", "once") => once(laicai_once, &balances, &payments, number(much)),
        ("unjam", "once") => once(unjam_once, &balances, &payments, number(much)),
        ("gridlock", "once") => once(gridlock_once, &balances, &payments, number(much)),
        ("laicai", "day") => laicai_day(&balances, &payments, number(much)),
        ("unjam", "day") => unjam_day(&balances, &payments, number(much)),
        ("gridlock", "day") => gridlock_day(&balances, &payments, number(much)),
        _ => panic!("{engine} {what}?"),
    }
}
