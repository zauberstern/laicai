//! One round of the ledger race, for one engine, through that engine's own
//! native client. `scripts/race/run.py` starts the servers, calls this once
//! per engine and round, and does the statistics.
//!
//! ```text
//! race post   <engine> <where> <workload> <accounts> <transfers> <batch> <clients>
//! race reopen <engine> <where> <accounts>
//! race serve  <where> <port>
//! ```
//!
//! `post` opens the accounts, then posts the transfers a batch at a time,
//! no client starting a batch before its last is acknowledged as durable, and
//! prints each batch's time. `reopen` connects to what `post` left, after
//! the engine was killed, and prints how long until it answered for one
//! account, with every thousandth balance after that, and then the last ten
//! movements of each of a thousand accounts, one after another, from the
//! engines that can say. `serve` is laicai's book in a process of its own.

use std::fmt::Write as _;
use std::io::Read as _;
use std::time::Instant;

mod engines;
mod served;

use engines::Engine;

/// One transfer, in cents.
#[derive(Clone, Copy)]
pub struct Move {
    pub id: u64,
    pub debit: u64,
    pub credit: u64,
    pub cents: u64,
}

/// SplitMix64: the same transfers for every engine, on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// `spread`: both sides anywhere. `hot`: half the transfers have one side
/// among eight accounts, as an office's own cash and fee accounts would be.
/// A file called `.moves` is what stablecoins.py writes, of which the first
/// `count` are taken; any other is `debit \t credit \t cents` lines.
fn moves(workload: &str, accounts: u64, count: u64) -> Vec<Move> {
    if workload.ends_with(".moves") {
        let file = std::fs::File::open(workload).expect("a file of transfers");
        let mut file = std::io::BufReader::with_capacity(1 << 20, file);
        let mut row = [0; 16];
        return (1..=count)
            .map(|id| {
                file.read_exact(&mut row).expect("that many transfers");
                let number = |from: usize, to: usize| {
                    let mut wide = [0; 8];
                    wide[..to - from].copy_from_slice(&row[from..to]);
                    u64::from_le_bytes(wide)
                };
                Move {
                    id,
                    debit: number(0, 4),
                    credit: number(4, 8),
                    cents: number(8, 16),
                }
            })
            .collect();
    }
    if workload != "spread" && workload != "hot" {
        let text = std::fs::read_to_string(workload).expect("a file of transfers");
        return (1..)
            .zip(text.lines())
            .map(|(id, line)| {
                let mut fields = line.split('\t').map(|f| f.parse().expect("a number"));
                let mut next = || fields.next().expect("three fields");
                Move {
                    id,
                    debit: next(),
                    credit: next(),
                    cents: next(),
                }
            })
            .collect();
    }
    let mut rng = Rng(20_261_223);
    (1..=count)
        .map(|id| {
            let mut debit = 1 + rng.below(accounts);
            let mut credit = 1 + rng.below(accounts);
            if workload == "hot" {
                match rng.below(4) {
                    0 => debit = 1 + rng.below(8),
                    1 => credit = 1 + rng.below(8),
                    _ => {}
                }
            }
            if debit == credit {
                credit = credit % accounts + 1;
            }
            Move {
                id,
                debit,
                credit,
                cents: 1 + rng.below(1_000_000),
            }
        })
        .collect()
}

/// Memory this process holds now. Zero where there is no /proc to ask.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"));
    line.and_then(|l| l.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok())
        .map_or(0, |kb| kb * 1024)
}

fn main() {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |s: &str| s.parse::<u64>().expect("a number");
    match args[..] {
        [
            "post",
            engine,
            place,
            workload,
            accounts,
            transfers,
            batch,
            clients,
        ] => {
            let clients = usize::try_from(number(clients)).expect("a small number");
            let accounts = number(accounts);
            let moves = moves(workload, accounts, number(transfers));
            let before = resident();
            let mut others: Vec<Engine> = (1..clients)
                .map(|_| Engine::connect(engine, place))
                .collect();
            let mut engine = Engine::connect(engine, place);
            let start = Instant::now();
            engine.open_accounts(accounts);
            let open = start.elapsed().as_nanos();
            let batch = usize::try_from(number(batch)).expect("a small number");
            others.push(engine);
            let batches: Vec<&[Move]> = moves.chunks(batch).collect();
            let start = Instant::now();
            // Each client takes every so-many-th batch, one at a time.
            let times: Vec<u128> = std::thread::scope(|scope| {
                let running: Vec<_> = (0..)
                    .zip(&mut others)
                    .map(|(first, engine)| {
                        let mine = batches.iter().skip(first).step_by(clients);
                        scope.spawn(move || {
                            let timed = |some: &&[Move]| {
                                let one = Instant::now();
                                engine.post(some);
                                one.elapsed().as_nanos()
                            };
                            mine.map(timed).collect::<Vec<_>>()
                        })
                    })
                    .collect();
                running
                    .into_iter()
                    .flat_map(|client| client.join().expect("every batch is taken"))
                    .collect()
            });
            let post = start.elapsed().as_nanos();
            // Less the transfers themselves, which are the harness's.
            let grew = resident().saturating_sub(before);
            let mut each = String::new();
            for time in times {
                let _ = write!(each, "{time},");
            }
            println!(
                r#"{{"open_ns":{open},"post_ns":{post},"memory":{grew},"transfers":{},"batch_ns":[{}]}}"#,
                moves.len(),
                each.trim_end_matches(',')
            );
            // Killed, not closed: what was acknowledged has to be there.
            std::process::exit(0);
        }
        ["reopen", engine, place, accounts] => {
            let mut engine = Engine::connect(engine, place);
            engine.balances(&[1]);
            let first = started.elapsed().as_nanos();
            let sample: Vec<u64> = (1..=number(accounts)).step_by(1_000).collect();
            let balances: Vec<String> = engine
                .balances(&sample)
                .iter()
                .map(i128::to_string)
                .collect();
            // Whoever answered the first from a part of the book now has
            // all of it.
            let back = started.elapsed().as_nanos();
            let memory = resident();
            // The first asks for whatever has to be prepared.
            engine.statement(1);
            let mut statements = String::new();
            let mut seen = 0_u64;
            let every = usize::try_from(number(accounts) / 1_000)
                .expect("few")
                .max(1);
            for id in (1..=number(accounts)).step_by(every).take(1_000) {
                let one = Instant::now();
                let lines = engine.statement(id);
                let took = one.elapsed().as_nanos();
                let Some(lines) = lines else { break };
                let _ = write!(statements, "{took},");
                for (id, cents) in lines {
                    seen = seen.wrapping_mul(31).wrapping_add(id).wrapping_mul(31) ^ cents;
                }
            }
            println!(
                r#"{{"first_answer_ns":{first},"back_ns":{back},"memory":{memory},"balances":[{}],"statement_ns":[{}],"statements":{seen}}}"#,
                balances.join(","),
                statements.trim_end_matches(',')
            );
            std::process::exit(0);
        }
        ["serve", place, socket] => served::serve(place, socket),
        _ => {
            eprintln!("see the top of scripts/race/src/main.rs");
            std::process::exit(2);
        }
    }
}
