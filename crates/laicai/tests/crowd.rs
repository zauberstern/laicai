//! Many agents and reviewers at once against the real server, which is
//! killed again and again. Whatever they were told, there must be one order
//! of one book that explains all of it, also across the deaths.
//!
//! The simulator breaks one thread in every way it can think of. This is the
//! rest: sockets, the queue between connections and the books, syncs shared
//! by many answers, files, replicas, and starting again. That a workload
//! should check itself like this is from Holt (2026,
//! <https://arxiv.org/abs/2612.15270>), which also proves its server. No tool
//! does that for a server in Rust yet, so this only tests.
//!
//! `scripts/crowd.sh <seconds>` runs it for longer.

#[path = "crowd/model.rs"]
mod model;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};
use std::thread::ScopedJoinHandle;
use std::time::{Duration, Instant};

use model::{Ask, Books, Call, PRICE, SECURITIES, Told, Trade, Worth, linearize};
use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const ISINS: [&str; SECURITIES] = ["DE000RHW0017", "DE000ALP0012", "DE000NRD0015"];
/// What each client begins with.
const START: Worth = Worth {
    cash: 10_000,
    units: [5; SECURITIES],
};
/// Clients, and how many agents and reviewers each has.
const CELLS: u64 = 2;
const AGENTS: u64 = 3;
const REVIEWERS: u64 = 2;
/// How long a server may take to be there, or to be gone.
const PATIENCE: Duration = Duration::from_secs(20);

fn office() -> Value {
    let names = ["Rheinwerk AG", "Alpenbank AG", "Nordlicht Energie SE"];
    let instruments = (1..).zip(ISINS).zip(names).map(|((id, isin), name)| {
        json!({ "id": id, "isin": isin, "name": name, "issuer": 1, "price": "10.00",
                "currency": "EUR" })
    });
    let holdings = ISINS.map(|isin| json!({ "isin": isin, "units": "5", "cost": "50.00" }));
    let clients = (1..=CELLS).map(|cell| {
        json!({ "cell": cell, "name": format!("Familie {cell}"), "base": "EUR",
                "cash": { "EUR": "100.00" }, "holdings": holdings })
    });
    json!({ "laicai_office": 1, "as_of": "2026-01-02",
            "issuers": [{ "id": 1, "name": "Rheinwerk AG", "country": "DE",
                          "sector": "Industrials", "currency": "EUR" }],
            "instruments": instruments.collect::<Vec<_>>(),
            "clients": clients.collect::<Vec<_>>() })
}

/// Choices that a seed makes, the same each time.
struct Dice(u64);

impl Dice {
    /// A number below `sides`, by splitmix64.
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % sides
    }
}

/// How the server keeps what it knows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keeps {
    /// In a journal and a log.
    Files,
    /// Also with settled transfers in files of their own.
    History,
    /// On a second machine too, and the first one is lost each time.
    TwoMachines,
    /// Nowhere. It has to be found out.
    Nothing,
}

/// A program that ends with the test. What it says next has somewhere to go.
struct Running {
    child: Child,
    said: BufReader<ChildStderr>,
}

impl Running {
    /// Kills it, as a loss of power would, and waits until it is gone.
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.kill();
    }
}

struct Server {
    program: Running,
    address: String,
    notary: String,
    _replica: Option<Running>,
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// Starts a program and reads what it says until `wanted` finds what it
/// looks for.
fn begin<T>(args: &[String], wanted: impl Fn(&str) -> Option<T>) -> (Running, T) {
    let mut child = Command::new(LAICAI)
        .args(args)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let said = BufReader::new(child.stderr.take().unwrap());
    let mut running = Running { child, said };
    let mut all = String::new();
    loop {
        let from = all.len();
        let read = running.said.read_line(&mut all).unwrap();
        assert_ne!(read, 0, "{args:?} ended: {all}");
        if let Some(found) = wanted(&all[from..]) {
            return (running, found);
        }
    }
}

fn start(dir: &Path, keeps: Keeps, machine: usize) -> Server {
    let path = |file: &str| dir.join(file).to_str().unwrap().to_owned();
    let mut args = [
        "serve",
        "--demo-keys",
        "--listen",
        "127.0.0.1:0",
        "--office",
    ]
    .map(str::to_owned)
    .to_vec();
    args.push(path("office.json"));
    let mut replica = None;
    let own = if keeps == Keeps::TwoMachines {
        // The machine that kept a copy is the server now, and an empty one
        // keeps the next.
        let address = format!("127.0.0.1:{}", free_port());
        let to = path(&format!("machine-{}", machine + 1));
        let listen = ["replica", "--listen", &address, "--to", &to].map(str::to_owned);
        let (running, ()) = begin(&listen, |line| line.contains("replica at").then_some(()));
        replica = Some(running);
        args.extend(["--agree", "all", "--replicas", &address].map(str::to_owned));
        path(&format!("machine-{machine}"))
    } else {
        path("machine-0")
    };
    std::fs::create_dir_all(&own).unwrap();
    if keeps != Keeps::Nothing {
        args.extend(["--archive".into(), format!("{own}/answers.log")]);
        args.extend(["--journal".into(), format!("{own}/books.journal")]);
    }
    if keeps == Keeps::History {
        args.extend(["--history".into(), format!("{own}/history")]);
    }
    let (program, (address, notary)) = begin(&args, |line| {
        let (address, rest) = line.split_once("http://")?.1.split_once("/mcp")?;
        let notary = rest.split_once("notary ")?.1;
        Some((address.to_owned(), notary.trim().to_owned()))
    });
    Server {
        program,
        address,
        notary,
        _replica: replica,
    }
}

/// What all share: where the server is, and what time it is.
struct Office {
    /// Which server is running, from 0, and where.
    serving: Mutex<(usize, String)>,
    /// The moment each server so far was dead.
    died: Mutex<Vec<u64>>,
    /// Counts moments.
    clock: AtomicU64,
    /// The next number for a proposal.
    number: AtomicU64,
    /// How many calls were answered.
    answered: AtomicU64,
    over: AtomicBool,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Office {
    fn moment(&self) -> u64 {
        self.clock.fetch_add(1, SeqCst)
    }

    /// When server number `which` was dead. Somebody whose line broke asks,
    /// so it has to be soon.
    fn death_of(&self, which: usize) -> u64 {
        let until = Instant::now() + PATIENCE;
        loop {
            if let Some(moment) = lock(&self.died).get(which) {
                return *moment;
            }
            assert!(Instant::now() < until, "a line broke and nobody was killed");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// One answer an agent kept: its place in the log, and the moments it was
/// asked for and there.
struct Receipt {
    entry: u64,
    from: u64,
    to: u64,
    answer: Value,
}

/// Somebody with a token, and all they asked and were told.
struct Person<'a> {
    office: &'a Office,
    cell: u64,
    name: String,
    token: String,
    reviews: bool,
    /// What a reviewer saw waiting last.
    waiting: Vec<u64>,
    dice: Dice,
    line: Option<(usize, BufReader<TcpStream>)>,
    calls: Vec<Call>,
    receipts: Vec<Receipt>,
    decided: Vec<Decided>,
}

/// What the log has to have about a decision: the client, the proposal, who
/// decided and how.
type Decided = (u64, u64, String, String);

fn token(cell: u64, more: &[&str]) -> String {
    let mut command = Command::new(LAICAI);
    command.args(["token", "--demo-keys", "--cell", &cell.to_string()]);
    let out = command.args(more).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Sends one request and reads the whole answer, or finds the line broken.
fn exchange(line: &mut BufReader<TcpStream>, request: &str) -> Option<(u16, Value)> {
    line.get_mut().write_all(request.as_bytes()).ok()?;
    let (mut status, mut length) = (None, 0);
    loop {
        let mut head = String::new();
        if line.read_line(&mut head).ok()? == 0 {
            return None;
        }
        if status.is_none() {
            status = Some(head.split(' ').nth(1)?.parse().unwrap());
        } else if head == "\r\n" {
            break;
        } else if let Some((name, value)) = head.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    line.read_exact(&mut body).ok()?;
    Some((status?, serde_json::from_slice(&body).unwrap()))
}

fn cents(figure: &Value) -> u64 {
    figure.as_str().unwrap().replace('.', "").parse().unwrap()
}

/// Whole units of each security, from rows that name it and `field`.
fn units(rows: &Value, field: &str, mut units: [u64; SECURITIES]) -> [u64; SECURITIES] {
    for row in rows.as_array().unwrap() {
        let at = ISINS.iter().position(|isin| row["isin"] == *isin).unwrap();
        let (whole, rest) = row[field].as_str().unwrap().split_once('.').unwrap();
        assert_eq!(rest.trim_matches('0'), "", "{row}");
        units[at] = whole.parse().unwrap();
    }
    units
}

/// `trade` on a day of its own for each proposal `id`. Two of a day that look
/// alike are shown beside each other, and whoever approves one before they saw
/// the other is refused, which no order of the calls explains.
fn reading(id: u64, trade: Trade) -> Value {
    let (year, month, day) = (2026 + id / 336, id / 28 % 12 + 1, id % 28 + 1);
    json!({ "kind": if trade.buys { "purchase" } else { "sale" }, "currency": "EUR",
            "isin": ISINS[trade.security], "units": trade.units.to_string(),
            "amount": format!("{}.00", trade.units * PRICE / 100), "effective": format!("{year}-{month:02}-{day:02}") })
}

impl Person<'_> {
    fn choose(&mut self) -> Ask {
        if self.reviews {
            // Colleagues have the same queue before them, and may be faster.
            let seen = u64::try_from(self.waiting.len()).unwrap();
            if seen == 0 || self.dice.roll(3) == 0 {
                return Ask::Queue;
            }
            let id = self.waiting[usize::try_from(self.dice.roll(seen)).unwrap()];
            return Ask::Decide(id, self.dice.roll(3) > 0);
        }
        let trade = Trade {
            buys: self.dice.roll(2) == 0,
            security: usize::try_from(self.dice.roll(3)).unwrap(),
            units: 1 + self.dice.roll(6),
        };
        match self.dice.roll(8) {
            0 | 1 => Ask::Worth,
            2 => Ask::Try(trade),
            // A number that was used, or that another client's agent used.
            3 => {
                let latest = self.office.number.load(SeqCst);
                Ask::Propose(latest.saturating_sub(self.dice.roll(6)).max(1), trade)
            }
            _ => Ask::Propose(1 + self.office.number.fetch_add(1, SeqCst), trade),
        }
    }

    fn request(&self, ask: Ask) -> String {
        let tool = |name: &str, args: Value| {
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": { "name": name, "arguments": args } })
        };
        let (target, body) = match ask {
            Ask::Worth => ("POST /mcp", tool("nav", json!({}))),
            Ask::Try(trade) => {
                let events = json!({ "events": [{ "reading": reading(0, trade) }] });
                ("POST /mcp", tool("what_if", events))
            }
            Ask::Propose(id, trade) => {
                let args = json!({ "id": id, "reading": reading(id, trade) });
                ("POST /mcp", tool("propose_booking", args))
            }
            Ask::Decide(id, post) => {
                let decision = if post { "approve" } else { "decline" };
                let said = json!({ "reservation": id, "decision": decision, "reviewed": true });
                ("POST /review", said)
            }
            Ask::Queue => ("GET /review", Value::Null),
        };
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        format!(
            "{target} HTTP/1.1\r\nhost: laicai\r\nauthorization: Bearer {}\r\ncontent-length: {}\r\n\r\n{body}",
            self.token,
            body.len()
        )
    }

    /// Asks one thing, and writes down what came of it.
    fn ask(&mut self) {
        let Some((server, mut line)) = self.line.take().or_else(|| self.connect()) else {
            return std::thread::sleep(Duration::from_millis(2));
        };
        let ask = self.choose();
        let request = self.request(ask);
        let from = self.office.moment();
        if let Some((status, answer)) = exchange(&mut line, &request) {
            let to = self.office.moment();
            let told = Some(self.read(ask, status, &answer, (from, to)));
            self.office.answered.fetch_add(1, SeqCst);
            self.calls.push(Call {
                ask,
                from,
                to,
                told,
            });
            self.line = Some((server, line));
        } else {
            let to = self.office.death_of(server);
            // Asked of a dead server, it was not done.
            if from < to {
                self.calls.push(Call {
                    ask,
                    from,
                    to,
                    told: None,
                });
            }
        }
    }

    fn connect(&self) -> Option<(usize, BufReader<TcpStream>)> {
        let (server, address) = lock(&self.office.serving).clone();
        let line = TcpStream::connect(address).ok()?;
        line.set_nodelay(true).unwrap();
        line.set_read_timeout(Some(PATIENCE)).unwrap();
        Some((server, BufReader::new(line)))
    }

    fn read(&mut self, ask: Ask, status: u16, reply: &Value, (from, to): (u64, u64)) -> Told {
        if let Ask::Decide(id, _) = ask {
            return match (status, reply["status"].as_str()) {
                (200, Some(how @ ("posted" | "declined"))) => {
                    let name = self.name.clone();
                    self.decided.push((self.cell, id, name, how.to_owned()));
                    Told::Done
                }
                (409, Some("refused")) => Told::Refused,
                _ => panic!("{ask:?}: {status} {reply}"),
            };
        }
        assert_eq!(status, 200, "{ask:?}: {reply}");
        if ask == Ask::Queue {
            let waiting = reply["waiting"].as_array().unwrap().iter();
            self.waiting = waiting
                .map(|w| w["reservation"].as_u64().unwrap())
                .collect();
            return Told::Queue(self.waiting.iter().copied().collect());
        }
        let result = &reply["result"];
        if result["isError"] == true {
            let said = result["content"][0]["text"].as_str().unwrap();
            assert!(said.contains("already reserved"), "{ask:?}: {said}");
            return Told::Refused;
        }
        let (data, receipt) = (
            &result["structuredContent"]["data"],
            &result["structuredContent"]["receipt"],
        );
        self.receipts.push(Receipt {
            entry: receipt["index"].as_u64().unwrap(),
            from,
            to,
            answer: data.clone(),
        });
        match ask {
            Ask::Worth => Told::Has(Worth {
                cash: cents(&data["cash"]),
                units: units(&data["positions"], "units", [0; SECURITIES]),
            }),
            Ask::Propose(..) => match data["status"].as_str() {
                Some("reserved") => Told::Done,
                Some("refused") => Told::Refused,
                _ => panic!("{ask:?}: {data}"),
            },
            Ask::Try(trade) => {
                if data["events"][0]["status"] == "refused" {
                    return Told::Refused;
                }
                // It names only what changes, so the rest is what it was.
                let change = &data["changes"][0];
                assert_eq!(change["isin"], ISINS[trade.security], "{data}");
                Told::Tried {
                    cash: cents(&data["then"]["cash"]),
                    units: units(&data["changes"], "units_then", [0; SECURITIES])[trade.security],
                }
            }
            Ask::Decide(..) | Ask::Queue => unreachable!("answered above"),
        }
    }
}

/// What a run of `length` came to.
struct Outcome {
    /// For each client, every call there was.
    calls: Vec<Vec<Call>>,
    receipts: Vec<Receipt>,
    decided: Vec<Decided>,
    deaths: usize,
    notary: String,
    /// Where the last server kept its files.
    files: PathBuf,
}

/// Lets everybody ask as fast as they are answered, and kills the server at
/// moments the seed chooses. Where the disk is slow, a server lives until it has
/// given some answers and the run goes on until there were enough: with 60 ms
/// for a sync there were a dozen in three seconds.
fn run(dir: &Path, keeps: Keeps, seed: u64, length: Duration) -> Outcome {
    std::fs::write(dir.join("office.json"), office().to_string()).unwrap();
    let mut server = start(dir, keeps, 0);
    let notary = server.notary.clone();
    let office = Office {
        serving: Mutex::new((0, server.address.clone())),
        died: Mutex::new(Vec::new()),
        clock: AtomicU64::new(0),
        number: AtomicU64::new(0),
        answered: AtomicU64::new(0),
        over: AtomicBool::new(false),
    };
    let mut people = Vec::new();
    for cell in 1..=CELLS {
        for n in 0..AGENTS + REVIEWERS {
            let (reviews, name) = (n >= AGENTS, format!("person-{n}"));
            let token = if reviews {
                token(cell, &["--reviewer", &name])
            } else {
                let tools = "nav,propose_booking,what_if";
                token(cell, &["--agent", &name, "--tools", tools])
            };
            let person = Person {
                office: &office,
                cell,
                name,
                token,
                reviews,
                waiting: Vec::new(),
                dice: Dice(seed ^ (cell << 32) ^ (n << 40)),
                line: None,
                calls: Vec::new(),
                receipts: Vec::new(),
                decided: Vec::new(),
            };
            people.push((cell, person));
        }
    }
    let mut calls = vec![Vec::new(); usize::try_from(CELLS).unwrap()];
    let (mut receipts, mut decided) = (Vec::new(), Vec::new());
    let mut deaths = 0;
    std::thread::scope(|scope| {
        let office = &office;
        let at_work: Vec<_> = people
            .into_iter()
            .map(|(cell, mut person)| {
                scope.spawn(move || {
                    while !office.over.load(SeqCst) {
                        person.ask();
                    }
                    (cell, person.calls, person.receipts, person.decided)
                })
            })
            .collect();
        let (until, mut dice) = (Instant::now() + length, Dice(seed));
        let answered = || office.answered.load(SeqCst);
        let stopped = || at_work.iter().any(ScopedJoinHandle::is_finished);
        loop {
            let (born, before) = (Instant::now(), answered());
            while answered() < before + 20 && born.elapsed() < PATIENCE && !stopped() {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(100 + dice.roll(500)));
            let now = Instant::now();
            let enough = answered() >= 200 || now >= until + Duration::from_secs(60);
            if (now >= until && enough) || stopped() {
                break;
            }
            server.program.kill();
            let moment = office.moment();
            lock(&office.died).push(moment);
            deaths += 1;
            // Before the next one starts: it takes the files over.
            drop(server);
            server = start(dir, keeps, deaths);
            *lock(&office.serving) = (deaths, server.address.clone());
        }
        office.over.store(true, SeqCst);
        for one in at_work {
            let (cell, said, kept, settled) = one.join().expect("nobody was told nonsense");
            calls[usize::try_from(cell - 1).unwrap()].extend(said);
            receipts.extend(kept);
            decided.extend(settled);
        }
        drop(server);
    });
    let machine = if keeps == Keeps::TwoMachines {
        deaths
    } else {
        0
    };
    Outcome {
        calls,
        receipts,
        decided,
        deaths,
        notary,
        files: dir.join(format!("machine-{machine}")),
    }
}

/// Runs laicai and returns what it printed.
fn laicai(args: &[&str]) -> String {
    let done = Command::new(LAICAI).args(args).output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}: {said}");
    String::from_utf8(done.stdout).unwrap()
}

/// The log has every answer anybody got where its receipt says, every decision
/// that a reviewer was told of under their name, and an answer
/// that was there before a question was asked stands before the next one's.
fn the_log_agrees(outcome: &Outcome) {
    let log = outcome.files.join("answers.log");
    let (log, notary) = (log.to_str().unwrap(), outcome.notary.as_str());
    laicai(&["verify-log", log, "--notary", notary]);
    let journal = outcome.files.join("books.journal");
    let journal = journal.to_str().unwrap();
    laicai(&[
        "check-journal",
        journal,
        "--archive",
        log,
        "--notary",
        notary,
    ]);
    let read = laicai(&["read-log", log, "--notary", notary]);
    let read = read.lines();
    let read: Vec<Value> = read.map(|l| serde_json::from_str(l).unwrap()).collect();
    let decisions = read.iter().filter(|line| line["event"] == "decision");
    let decisions: BTreeSet<Decided> = decisions
        .map(|line| {
            let number = |name: &str| line[name].as_u64().unwrap();
            let word = |name: &str| line[name].as_str().unwrap().to_owned();
            let who = (number("cell"), number("reservation"));
            (who.0, who.1, word("by"), word("decision"))
        })
        .collect();
    for decided in &outcome.decided {
        assert!(decisions.contains(decided), "not in the log: {decided:?}");
    }
    let logged: BTreeMap<u64, Value> = read
        .into_iter()
        .map(|mut line| (line["entry"].as_u64().unwrap(), line["answer"].take()))
        .collect();
    let mut moments = BTreeMap::new();
    for receipt in &outcome.receipts {
        let (entry, there) = (receipt.entry, logged.get(&receipt.entry));
        assert_eq!(
            there,
            Some(&receipt.answer),
            "entry {entry} is not what somebody was told"
        );
        moments.insert(receipt.from, (receipt.entry, false));
        moments.insert(receipt.to, (receipt.entry, true));
    }
    let mut highest = None;
    for (moment, (entry, there)) in moments {
        if there {
            highest = highest.max(Some(entry));
        } else {
            assert!(
                highest < Some(entry),
                "at {moment}: entry {entry} is after {highest:?}"
            );
        }
    }
}

/// A run of each seed, for as long as `LAICAI_CROWD_SECONDS` says.
fn stands(name: &str, keeps: Keeps) {
    let from_env = |name: &str| std::env::var(name).ok()?.parse().ok();
    let seconds = from_env("LAICAI_CROWD_SECONDS").unwrap_or(3);
    let first: u64 = from_env("LAICAI_CROWD_SEED").unwrap_or(1);
    let until = Instant::now() + Duration::from_secs(seconds);
    for seed in first.. {
        let dir = Room::new(&format!("{name}-{seed}"));
        let outcome = run(&dir.0, keeps, seed, Duration::from_secs(3));
        let mut done = BTreeMap::<&str, usize>::new();
        for calls in &outcome.calls {
            linearize(&Books::new(START), calls).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            for call in calls {
                *done.entry(called(call)).or_default() += 1;
            }
        }
        the_log_agrees(&outcome);
        println!("{name}, seed {seed}: {} deaths, {done:?}", outcome.deaths);
        // It has to have been a crowd, and something has to have happened.
        assert!(outcome.deaths > 0 && done.len() >= 9, "{done:?}");
        if Instant::now() >= until {
            break;
        }
    }
}

fn called(call: &Call) -> &'static str {
    match (call.ask, &call.told) {
        (_, None) => "never answered",
        (Ask::Worth, _) => "worth",
        (Ask::Queue, _) => "queue",
        (Ask::Try(..), Some(Told::Refused)) => "tried and refused",
        (Ask::Try(..), _) => "tried",
        (Ask::Propose(..), Some(Told::Refused)) => "proposed and refused",
        (Ask::Propose(..), _) => "proposed",
        (Ask::Decide(..), Some(Told::Refused)) => "nothing to decide",
        (Ask::Decide(_, true), _) => "approved",
        (Ask::Decide(_, false), _) => "declined",
    }
}

/// A directory that goes when it is dropped, unless something went wrong.
struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("laicai-crowd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Room(dir)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("its files are in {}", self.0.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[test]
fn one_book_explains_what_a_crowd_was_told_across_every_death() {
    stands("files", Keeps::Files);
}

#[test]
fn it_does_with_settled_transfers_in_files_of_their_own() {
    stands("history", Keeps::History);
}

#[test]
fn it_does_when_each_death_takes_the_machine_with_it() {
    stands("machines", Keeps::TwoMachines);
}

/// The same crowd, and a server that forgets. If this were not noticed the
/// tests above would say nothing.
#[test]
fn a_server_that_forgets_is_found_out() {
    let dir = Room::new("nothing");
    let outcome = run(&dir.0, Keeps::Nothing, 1, Duration::from_secs(2));
    let found = outcome
        .calls
        .iter()
        .map(|calls| linearize(&Books::new(START), calls));
    assert!(outcome.deaths > 0 && found.into_iter().any(|found| found.is_err()));
}

/// Histories of a few calls, by hand: `(from, to, ask, told)`.
fn explained(calls: &[(u64, u64, Ask, Option<Told>)]) -> bool {
    let calls: Vec<_> = calls
        .iter()
        .map(|(from, to, ask, told)| Call {
            ask: *ask,
            from: *from,
            to: *to,
            told: told.clone(),
        })
        .collect();
    linearize(&Books::new(START), &calls).is_ok()
}

#[test]
fn the_search_takes_what_can_be_and_nothing_else() {
    let buy = |security, units| Trade {
        buys: true,
        security,
        units,
    };
    let worth = |cash, first| {
        Some(Told::Has(Worth {
            cash,
            units: [first, 5, 5],
        }))
    };
    let (done, refused) = (Some(Told::Done), Some(Told::Refused));
    let (propose, approve) = (Ask::Propose(1, buy(0, 6)), Ask::Decide(1, true));
    let proposed = (0, 1, propose, done.clone());
    let (old, new) = (worth(10_000, 5), worth(4_000, 11));

    // While an approval is under way a reader may see the old or the new.
    for seen in [&old, &new] {
        assert!(explained(&[
            proposed.clone(),
            (2, 5, approve, done.clone()),
            (3, 4, Ask::Worth, seen.clone()),
        ]));
    }
    // Once somebody has seen the new, nobody sees the old.
    let two = |first: &Option<Told>, second: &Option<Told>| {
        explained(&[
            proposed.clone(),
            (2, 7, approve, done.clone()),
            (3, 4, Ask::Worth, first.clone()),
            (5, 6, Ask::Worth, second.clone()),
        ])
    };
    assert!(two(&old, &new) && !two(&new, &old));
    // An approval that was answered is not lost, and one that was not may be.
    let read = (4, 5, Ask::Worth, old.clone());
    assert!(!explained(&[
        proposed.clone(),
        (2, 3, approve, done.clone()),
        read.clone()
    ]));
    assert!(explained(&[
        proposed.clone(),
        (2, 3, approve, None),
        read.clone()
    ]));
    // What was not done when the server died is not done later.
    let late = (6, 7, Ask::Worth, new.clone());
    assert!(!explained(&[
        proposed.clone(),
        (2, 3, approve, None),
        read,
        late
    ]));
    // Two people cannot both decide, and no money is set aside twice.
    let decline = (3, 5, Ask::Decide(1, false), done.clone());
    assert!(!explained(&[
        proposed.clone(),
        (2, 4, approve, done.clone()),
        decline
    ]));
    let more = |told| (2, 3, Ask::Propose(2, buy(1, 5)), told);
    assert!(!explained(&[proposed.clone(), more(done)]));
    assert!(explained(&[proposed.clone(), more(refused)]));
    let waits = |ids: &[u64]| {
        let ids: BTreeSet<u64> = ids.iter().copied().collect();
        (2, 3, Ask::Queue, Some(Told::Queue(ids)))
    };
    assert!(explained(&[proposed.clone(), waits(&[1])]));
    assert!(!explained(&[proposed, waits(&[])]));
}
