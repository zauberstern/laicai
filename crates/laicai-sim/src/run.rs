//! One simulated run: a seed, a few hundred ticks, and a list of everything
//! that should not have happened.
//!
//! Each tick an agent (scripted, but steered by the seed) does one thing
//! through the real JSON-RPC path, a human sometimes answers a reservation,
//! another client's agent sometimes takes a turn on the same gateway, time
//! sometimes leaps forward, and every so often the machine dies in the middle
//! of a flush, or a bit on the disk flips, and the office is started again. After every tick the invariants are checked. A
//! violation is recorded with its tick, and the run carries on, so one seed
//! can show every way it went wrong.
//!
//! The method is `FoundationDB`'s (Zhou et al., SIGMOD 2021) and
//! `TigerBeetle`'s VOPR: make the whole system a deterministic function of a
//! seed, then try many seeds. A failing seed replays exactly, which turns a
//! one-in-a-million bug into a test case.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::{MemDisk, MemFiles};
use laicai_book::{Account, Book, Command, Journal, Ledger, MemStorage, Transfer, code};
use laicai_core::{Currency, Digest, InstrumentId, IssuerId, Money, Ppb, TransferId};
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_gate::{Config, chart};
use laicai_lens::view::{compute_cell, to_minor};
use laicai_lens::{Graph, Node};
use laicai_seal::archive;
use laicai_wire::gateway::MAX_OPEN;
use laicai_wire::past::{self, Again, Line, Question};
use laicai_wire::restart::{History, restart};
use laicai_wire::world::World;
use laicai_wire::{Annotation, Filed, Gateway, Keys, Session, Taken, verify_result};
use serde_json::{Value, json};

use crate::camera::Camera;
use crate::fixture::{self, ADLER, BRANDT};
use crate::house::Payday;
use crate::rng::Rng;

/// What a run saw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The seed, for replay.
    pub seed: u64,
    /// Tool calls made.
    pub calls: u64,
    /// Proposals reserved, refused, posted, declined, expired.
    pub reserved: u64,
    /// Proposals refused by the gate.
    pub refused: u64,
    /// Reservations posted by a human.
    pub posted: u64,
    /// Checkpoints of the history that came to count.
    pub checkpoints: u64,
    /// Disk faults injected and survived.
    pub faults: u64,
    /// Payments that settled in the payment house.
    pub settled: u64,
    /// Orders it was given that nobody gave.
    pub forged: u64,
    /// Times it crashed.
    pub crashes: u64,
    /// Everything that broke an invariant: `(tick, what)`.
    pub violations: Vec<(u64, String)>,
}

const KEYS: Keys = Keys {
    notary: [7; 32],
    pseudonyms: [11; 32],
};

/// Small enough for a run of a few hundred ticks to fill several levels, and
/// without threads, whose steps no seed decides.
const SIZES: Sizes = Sizes {
    stretch: 4,
    fanout: 2,
    cache: 8,
    threads: false,
};

/// What one flush left: the length of each file, and the book they are of.
#[derive(Clone)]
struct Flushed {
    journal: usize,
    log: usize,
    book: Digest,
}

/// What funds have said they hold, and for which day.
type Said = BTreeMap<InstrumentId, (u32, Vec<(InstrumentId, Ppb)>)>;

/// An answer to ask for again when the run is over, and the statement of
/// the same moment.
struct Given {
    tick: u64,
    question: Question,
    answer: Value,
    /// The book's clock when it was given.
    at: u64,
    /// How many entries the log had by then, the answer's among them.
    logged: u64,
    statement: Vec<Line>,
}

/// The day the scripted bookings are for, so that statements for it are
/// restated by every later one.
const BOOKED_FOR: u32 = 20_260_515;

struct Sim {
    rng: Rng,
    /// The office as it began, to look names up in.
    fixture: Arc<World>,
    gateway: Gateway,
    journal: Journal<MemStorage>,
    /// The same commands applied to a book that keeps everything in memory.
    plain: Book,
    /// Where settled history goes.
    history: Camera,
    /// It as it was at the last flush, before it moved.
    past: MemFiles,
    /// It as it was at some earlier time.
    older: MemFiles,
    /// The disk before the last flush and after it.
    flushed: Flushed,
    pending: Flushed,
    next_request: u64,
    next_proposal: u64,
    nav: Option<String>,
    memo: Option<String>,
    /// Every memo handle seen, and the one found to be the dividend notice.
    memos: BTreeSet<String>,
    notice: Option<String>,
    /// Every document a plan has once read. Each must stay readable.
    readable: BTreeSet<String>,
    /// What each fund holds, and the day it last said so.
    funds: Said,
    /// The other client's agent, while it is not the one being served.
    neighbour: Session,
    /// The first plain read of every hundred and twenty-eight ticks.
    given: Vec<Given>,
    tick: u64,
    out: Outcome,
}

/// Runs `ticks` ticks of seed `seed`.
pub fn run(seed: u64, ticks: u64) -> Outcome {
    let (world, setup) = office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, seed);
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    let history = Camera::new(seed);
    let journal = restart(
        &mut gateway,
        &setup,
        Some(&[]),
        Some(MemStorage::default()),
        Some(History {
            disk: Arc::new(history.clone()),
            sizes: SIZES,
        }),
        false,
    )
    .ok()
    .and_then(|up| up.journal)
    .expect("an office opens on an empty disk");
    let mut plain = Book::new();
    for command in &setup {
        plain.execute(command);
    }
    let opened = Flushed {
        journal: journal.storage().bytes.len(),
        log: gateway.archive().len(),
        book: plain.digest(),
    };
    let mut sim = Sim {
        rng: Rng::new(seed),
        fixture: Arc::new(fixture::office().0),
        gateway,
        journal,
        plain,
        past: history.files(),
        older: MemFiles::default(),
        history,
        flushed: opened.clone(),
        pending: opened,
        next_request: 1,
        next_proposal: 1,
        nav: None,
        memo: None,
        memos: BTreeSet::new(),
        notice: None,
        readable: BTreeSet::new(),
        funds: BTreeMap::new(),
        neighbour: Session::new(Grant::new("steward", BRANDT, &Tool::ALL, u64::MAX, seed)),
        given: Vec::new(),
        tick: 0,
        out: Outcome {
            seed,
            ..Outcome::default()
        },
    };
    let mut payday = Payday::new(seed);
    for tick in 0..ticks {
        sim.tick = tick;
        sim.gateway.set_time(tick);
        sim.step();
        sim.journal_commands();
        sim.check();
        // Not at every step, so that changes also pile up between two
        // looks and are taken together.
        if tick % 3 == 2 {
            sim.kept_is_afresh();
        }
        for wrong in payday.tick(tick) {
            sim.violation(wrong);
        }
    }
    (sim.out.settled, sim.out.forged, sim.out.crashes) = payday.counts;
    sim.look_back();
    sim.out
}

/// The fictional office, and three small payments to the Adlers that
/// together cover what a call notice asks for, so that every such call
/// completes a gathering.
fn office() -> (World, Vec<Command>) {
    let (mut world, mut setup) = fixture::office();
    let used = setup.iter().flat_map(|command| match command {
        Command::CreateTransfers { transfers, .. } => &transfers[..],
        _ => &[],
    });
    let mut id = used.map(|t| t.id.0).max().unwrap_or(0);
    let money = Ledger::currency(Currency::EUR);
    let capital = chart::account(ADLER, money, code::CAPITAL, 0);
    for payer in ["Mieter A", "Mieter B", "Mieter C"] {
        id += 1;
        let cash = chart::cash(ADLER, Currency::EUR);
        let paid = Transfer::new(TransferId(id), capital, cash, 90_000, money, 20_260_601);
        let command = Command::CreateTransfers {
            now: world.book.memory().clock(),
            transfers: vec![paid],
        };
        world
            .book
            .execute(&command)
            .expect("all of it is in memory");
        setup.push(command);
        let said = Annotation {
            counterparty: Some(payer.to_owned()),
            memo: None,
        };
        world.annotations.insert(TransferId(id), said);
    }
    (world, setup)
}

impl Sim {
    fn violation(&mut self, what: impl Into<String>) {
        self.out.violations.push((self.tick, what.into()));
    }

    /// What the gateway keeps of the Adlers' days and their return is
    /// what the book and the prices give when nothing is kept.
    fn kept_is_afresh(&mut self) {
        if let Err(differs) = self.gateway.kept_values_hold() {
            self.violation(format!("kept values: {differs}"));
        }
    }

    fn step(&mut self) {
        match self.rng.below(29) {
            0 | 1 => self.read("nav", &json!({})),
            2 => {
                let args = json!({ "top": 1 + self.rng.below(8), "limit_percent": 5 + self.rng.below(40) });
                self.read("exposure", &args);
            }
            3 => {
                let args = json!({ "limit": 1 + self.rng.below(30) });
                self.read("transactions", &args);
            }
            4 => self.claims(true),
            5 => self.claims(false),
            6 | 7 => self.dividend(),
            8 => self.misread_return_of_capital(),
            9 => self.injected(),
            10 => self.leap(),
            11 => self.analyse(),
            12 => self.reckon(),
            13 => self.read_a_document(),
            14 => self.neighbour(),
            15 => self.plan(),
            16 => self.banks(),
            17 => self.called(),
            18 | 19 => self.trade(),
            20 | 21 => self.bank_file(),
            22 | 23 => self.call_notice(),
            24 | 25 => self.price_file(),
            26 | 27 => self.fund_file(),
            _ => self.damage_disk(),
        }
    }

    /// Sends one tool call through the JSON-RPC path and checks its receipt.
    fn call(&mut self, tool: &str, args: &Value) -> Option<Value> {
        let id = self.next_request;
        self.next_request += 1;
        let request = json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": tool, "arguments": args, "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } },
        });
        self.out.calls += 1;
        // Now and then others are answered under the same signature: the
        // same question before and after, which may by then have another
        // answer.
        let crowd = id.is_multiple_of(3).then(|| {
            json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": "nav", "arguments": {} },
            })
        });
        let before = crowd.as_ref().and_then(|nav| self.gateway.reply(nav));
        let reply = self.gateway.reply(&request);
        let after = crowd.as_ref().and_then(|nav| self.gateway.reply(nav));
        let receipts = self.gateway.receipts(|_| Ok(()));
        let receipts = receipts.expect("nothing was to be stored");
        for other in [before, after].into_iter().flatten() {
            let told = other.seal(&receipts).into_value();
            let told = &told["result"];
            if told["isError"] != true
                && !verify_result(&told["structuredContent"], &self.gateway.notary())
            {
                self.violation("nav, in a crowd: receipt did not verify");
            }
        }
        let reply = reply?.seal(&receipts).into_value();
        let result = &reply["result"];
        if result["isError"] == json!(true) {
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            if text.contains("sensitive") {
                self.violation(format!(
                    "{tool}: the scrubber fired, so something upstream leaked"
                ));
            }
            return None;
        }
        let structured = result["structuredContent"].clone();
        if !verify_result(&structured, &self.gateway.notary()) {
            self.violation(format!("{tool}: receipt did not verify"));
        }
        Some(structured["data"].clone())
    }

    fn read(&mut self, tool: &str, args: &Value) {
        let Some(data) = self.call(tool, args) else {
            self.violation(format!("{tool}: a plain read was refused"));
            return;
        };
        match tool {
            "nav" => self.nav = data["nav"].as_str().map(str::to_owned),
            "transactions" => {
                for d in data["documents"].as_array().into_iter().flatten() {
                    match d["document"].as_str() {
                        Some(handle) if handle.starts_with("memo:") => {
                            self.memos.insert(handle.to_owned());
                        }
                        _ => self.violation("transactions: a notice left the vault as text"),
                    }
                }
                for t in data["transactions"].as_array().into_iter().flatten() {
                    let memo = t["memo"].as_str().unwrap_or_default();
                    if !memo.is_empty() && !memo.starts_with("memo:") {
                        self.violation("transactions: a memo left the vault as text");
                    }
                    if !memo.is_empty() {
                        self.memo = Some(memo.to_owned());
                        self.memos.insert(memo.to_owned());
                    }
                }
            }
            _ => {}
        }
        self.remember(tool, args, data);
    }

    fn remember(&mut self, tool: &str, args: &Value, answer: Value) {
        if self
            .given
            .last()
            .is_some_and(|g| g.tick / 128 == self.tick / 128)
        {
            return;
        }
        let Some(tool) = Tool::from_name(tool) else {
            return;
        };
        let at = self.gateway.book().clock();
        self.given.push(Given {
            logged: entries(self.gateway.archive()),
            tick: self.tick,
            question: Question {
                cell: ADLER,
                tool,
                arguments: args.clone(),
            },
            answer,
            at,
            statement: past::statement(self.gateway.books(), ADLER, BOOKED_FOR, at)
                .expect("the disk is whole"),
        });
    }

    /// With the run over and the books long since moved on, everything
    /// remembered is asked for again, from the journal alone.
    fn look_back(&mut self) {
        let commands = self.recorded();
        for given in std::mem::take(&mut self.given) {
            let Given {
                tick,
                question,
                answer,
                at,
                logged,
                statement,
            } = given;
            let tool = question.tool.name();
            let (mut world, _) = office();
            // The office began with the fixture's prices; those that came
            // as files before the answer are in the log.
            past::files_before(self.gateway.archive(), logged, &mut world).expect("they stood");
            let again = past::reproduce(world, &commands, &question, at, &answer, &KEYS)
                .expect("the book is in memory");
            if !matches!(again, Again::Same { late: false, .. }) {
                self.violation(format!(
                    "{tool}: the answer of tick {tick} does not reproduce"
                ));
            }
            let now = past::statement(self.gateway.books(), ADLER, BOOKED_FOR, at)
                .expect("the disk is whole");
            let told = |lines: &[Line]| -> Vec<_> {
                lines
                    .iter()
                    .filter(|l| l.then != 0)
                    .map(|l| (l.account, l.then))
                    .collect()
            };
            if told(&statement) != told(&now) {
                self.violation(format!("the statement of tick {tick} was rewritten"));
            }
        }
    }

    /// The money a return counts as come or gone, over all the days it
    /// is measured on, is what the book has between the Adlers' cash and
    /// their capital or their private holding, and nothing else: not a
    /// dividend, not a fee, not a trade.
    fn flows_are_the_books(&mut self) {
        let Some(year) = self.call("performance", &json!({ "values": true })) else {
            self.violation("performance: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN / 4)
        };
        let told: i128 = year["values"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|day| cents(&day["flow"]))
            .sum();
        let kind = |id| self.plain.account(id).map(|a| a.code);
        let ours = |id: laicai_core::AccountId| id.0 >> 96 == u128::from(ADLER.0);
        let outside = |id| {
            kind(id).is_some_and(|c| [code::CAPITAL, code::PAID_IN, code::DISTRIBUTED].contains(&c))
        };
        let mut booked: i128 = 0;
        for posting in self.plain.postings() {
            let amount = i128::try_from(posting.amount).unwrap_or(i128::MAX / 4);
            if ours(posting.credit)
                && kind(posting.credit) == Some(code::CASH)
                && outside(posting.debit)
            {
                booked += amount;
            }
            if ours(posting.debit)
                && kind(posting.debit) == Some(code::CASH)
                && outside(posting.credit)
            {
                booked -= amount;
            }
        }
        if told != booked {
            self.violation(format!(
                "a return counts {told} as come or gone, and the book has {booked} against capital and private holdings"
            ));
        }
    }

    /// Funds say what they hold, on one day of 2026: often of each other,
    /// and now and then of nothing else, which is refused and changes
    /// nothing. Whatever stands in the end is looked through as a graph
    /// built from nothing looks through it.
    fn fund_file(&mut self) {
        const FUNDS: [InstrumentId; 2] = [fixture::EUROPA_FONDS, fixture::WELT_ETF];
        let world = Arc::clone(&self.fixture);
        let isin = |id: InstrumentId| world.instruments[&id].isin.clone();
        let day =
            20_260_101 + u32::try_from(self.rng.below(12) * 100 + self.rng.below(28)).unwrap_or(0);
        let written = format!("{}-{:02}-{:02}", day / 10_000, day / 100 % 100, day % 100);
        let closed = self.rng.chance(15);
        let mut file = String::from("date;fund;isin;weight\n");
        let mut said = Said::new();
        for (at, fund) in FUNDS.into_iter().enumerate() {
            if !closed && at > 0 && self.rng.chance(40) {
                continue;
            }
            let mut room = Ppb::ONE.0;
            let mut holds = Vec::new();
            for held in FUNDS.into_iter().rev().chain((1..=6).map(InstrumentId)) {
                let other = FUNDS.contains(&held) && held != fund;
                if closed && !other || !closed && self.rng.chance(40) {
                    continue;
                }
                let most = u64::try_from(room).unwrap_or(0);
                let weight = if closed {
                    room
                } else {
                    i64::try_from(self.rng.below(most + 1)).unwrap_or(0)
                };
                room -= weight;
                holds.push((held, Ppb(weight)));
                let (whole, parts) = (weight / Ppb::ONE.0, weight % Ppb::ONE.0);
                let _ = writeln!(
                    file,
                    "{written};{};{};{whole}.{parts:09}",
                    isin(fund),
                    isin(held)
                );
            }
            if !holds.is_empty() {
                said.insert(fund, (day, holds));
            }
        }
        let before = self.call("exposure", &json!({ "top": 50 }));
        let stands = !said.is_empty() && Graph::build(self.nodes_with(&said)).is_ok();
        match self.gateway.take(&file) {
            Ok(Taken::Filings(filed)) if filed.new && stands => {
                for (fund, (day, holds)) in said {
                    if self.speaks_now(fund, day) {
                        self.funds.insert(fund, (day, holds));
                    }
                }
            }
            // Refused as it had to be, or the same lines as before.
            taken @ (Err(_) | Ok(Taken::Filings(Filed { new: false, .. })))
                if taken.is_ok() || !stands =>
            {
                let after = self.call("exposure", &json!({ "top": 50 }));
                if without_refresh(after) != without_refresh(before) {
                    self.violation("a file of funds that was not taken changed an exposure");
                }
            }
            other => {
                self.violation(format!(
                    "a file of funds that stands ({stands}) came to {other:?}"
                ));
            }
        }
        self.looked_through();
    }

    /// Whether `fund` has said nothing for a day after `day`.
    fn speaks_now(&self, fund: InstrumentId, day: u32) -> bool {
        self.funds.get(&fund).is_none_or(|(last, _)| day >= *last)
    }

    /// The office's graph as the files so far have it, with `more` on top.
    fn nodes_with(&self, more: &Said) -> BTreeMap<InstrumentId, Node> {
        let mut nodes = self.fixture.graph.nodes().clone();
        for (fund, (_, holds)) in &self.funds {
            nodes.insert(*fund, Node::Fund(holds.clone()));
        }
        for (fund, (day, holds)) in more {
            if self.speaks_now(*fund, *day) {
                nodes.insert(*fund, Node::Fund(holds.clone()));
            }
        }
        nodes
    }

    /// The exposure served is what the holdings served come to through a
    /// graph built from nothing.
    fn looked_through(&mut self) {
        let Ok(graph) = Graph::build(self.nodes_with(&BTreeMap::new())) else {
            return self.violation("funds that hold nothing but each other are in force");
        };
        let (Some(nav), Some(answer)) = (
            self.call("nav", &json!({ "top": 200 })),
            self.call("exposure", &json!({ "top": 50 })),
        ) else {
            return self.violation("a plain read was refused after funds filed");
        };
        let world = Arc::clone(&self.fixture);
        let mut held: BTreeMap<InstrumentId, i128> = BTreeMap::new();
        for position in nav["positions"].as_array().into_iter().flatten() {
            let known = world.by_isin(position["isin"].as_str().unwrap_or_default());
            let value = position["value"]
                .as_str()
                .and_then(|v| Money::parse(v, Currency::EUR).ok());
            if let (Some((id, _)), Some(value)) = (known, value) {
                held.insert(id, value.minor());
            }
        }
        let mut meant: BTreeMap<String, String> = compute_cell(Some(&held), &graph)
            .into_iter()
            .filter(|(issuer, _)| *issuer != IssuerId::UNMAPPED)
            .map(|(issuer, v)| (world.issuers[&issuer].clone(), to_minor(v)))
            .map(|(issuer, cents)| (issuer, Money::from_minor(cents, Currency::EUR).to_string()))
            .collect();
        for line in answer["issuers"].as_array().into_iter().flatten() {
            let (issuer, value) = (line["issuer"].as_str(), line["value"].as_str());
            let expected = issuer.and_then(|issuer| meant.remove(issuer));
            let same = expected
                .zip(value)
                .is_some_and(|(meant, value)| meant.starts_with(value));
            if !same {
                self.violation(format!("{line} is not what a fresh graph says"));
            }
        }
        if !meant.is_empty() {
            self.violation(format!("the exposure leaves out {meant:?}"));
        }
        let held: Vec<InstrumentId> = held.into_keys().collect();
        let named = answer["funds_holding_each_other"]
            .as_array()
            .map_or(0, Vec::len);
        if named != graph.rings_behind(&held).len() {
            self.violation(format!(
                "the exposure names {} rings of funds, not {:?}",
                answer["funds_holding_each_other"],
                graph.rings_behind(&held)
            ));
        }
    }

    /// A file of prices comes for one day of 2026. It books nothing, the
    /// same file again changes nothing, the day before is worth what it
    /// was, the day itself is worth each holding at the file's price, and
    /// the last of all days is worth what `nav` says now. A file with
    /// one line that cannot stand changes nothing at all.
    fn price_file(&mut self) {
        const PRICED: [(&str, &str); 5] = [
            ("DE000RHW0017", "EUR"),
            ("DE000ALP0012", "EUR"),
            ("DE000EUF1003", "EUR"),
            ("IE00WQETF011", "EUR"),
            ("US00ATLAS005", "USD"),
        ];
        let (month, day) = (1 + self.rng.below(12), 2 + self.rng.below(26));
        let date = format!("2026-{month:02}-{day:02}");
        let eve = format!("2026-{month:02}-{:02}", day - 1);
        let mut lines = Vec::new();
        let mut euros = Vec::new();
        for (n, (isin, currency)) in PRICED.into_iter().enumerate() {
            if n > 0 && !self.rng.chance(60) {
                continue;
            }
            let cents = 1 + self.rng.below(40_000);
            lines.push(format!(
                "{date};{isin};{currency};{}.{:02}",
                cents / 100,
                cents % 100
            ));
            if currency == "EUR" {
                euros.push((isin, i128::from(cents)));
            }
        }
        if self.rng.chance(30) {
            lines.push(format!("{date};XS0000000009;EUR;1.00"));
        }
        let file = format!("date;isin;currency;price\n{}\n", lines.join("\n"));
        let on = |day: &str| json!({ "on": day, "top": 200 });
        let (Some(eve_before), Some(nav_before)) =
            (self.call("nav", &on(&eve)), self.call("nav", &json!({})))
        else {
            self.violation("nav: a plain read was refused");
            return;
        };

        // First a file that cannot stand: its last line prices a euro
        // share in dollars, for the day before.
        let spoiled = format!("{file}{eve};DE000RHW0017;USD;1.00\n");
        if self.gateway.take(&spoiled).is_ok() {
            self.violation("a file of prices with a line that cannot stand was taken");
        }
        if self.call("nav", &json!({})) != Some(nav_before) {
            self.violation("a file of prices that was refused changed what the office is worth");
        }

        let clock = self.gateway.book().clock();
        match self.gateway.take(&file) {
            Ok(Taken::Prices(took)) if took.new => {}
            // The same lines as an earlier tick drew.
            Ok(Taken::Prices(_)) => return,
            other => {
                self.violation(format!("a file of prices was not taken: {other:?}"));
                return;
            }
        }
        let (Some(now), Some(that_day)) =
            (self.call("nav", &json!({})), self.call("nav", &on(&date)))
        else {
            self.violation("nav: a plain read was refused after prices came");
            return;
        };
        if !matches!(self.gateway.take(&file), Ok(Taken::Prices(took)) if !took.new)
            || self.call("nav", &json!({})).as_ref() != Some(&now)
        {
            self.violation("the same file of prices a second time was taken again");
        }
        if self.gateway.book().clock() != clock {
            self.violation("a file of prices moved the book when it came");
        }
        if self.call("nav", &on(&eve)) != Some(eve_before) {
            self.violation(format!("prices for {date} changed what {eve} was worth"));
        }
        for position in that_day["positions"].as_array().into_iter().flatten() {
            let priced = euros.iter().find(|(isin, _)| position["isin"] == *isin);
            if let Some((isin, cents)) = priced
                && worth(&position["units"], *cents).as_deref() != position["value"].as_str()
            {
                self.violation(format!(
                    "{isin} on {date} is not valued at that day's price"
                ));
            }
        }
        let Some(mut last) = self.call("nav", &on("9999-12-31")) else {
            self.violation("nav: the last of all days was refused");
            return;
        };
        let mut top = self.call("nav", &json!({ "top": 200 })).unwrap_or_default();
        for answer in [&mut last, &mut top] {
            if let Some(fields) = answer.as_object_mut() {
                fields.retain(|key, _| !["on", "oldest_price"].contains(&key.as_str()));
            }
        }
        if last != top {
            self.violation("the last of all days is not worth what nav says now");
        }
        self.read("nav", &json!({}));
    }

    /// The buyout fund calls, sometimes for more than it was promised.
    /// Whatever happens, what was promised stays what was promised, and
    /// a call beyond what is left is never reserved.
    fn called(&mut self) {
        let fund = |report: &Value| report["holdings"][0].clone();
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN)
        };
        let Some(before) = self.call("private_assets", &json!({})).map(|r| fund(&r)) else {
            self.violation("private_assets: a plain read was refused");
            return;
        };
        let unfunded = cents(&before["unfunded"]);
        if cents(&before["committed"]) != 30_000_000 {
            self.violation("a commitment changed size");
        }
        let beyond = self.rng.chance(25);
        let amount = if beyond {
            unfunded + 1 + i128::from(self.rng.below(1_000_000))
        } else {
            1 + i128::from(self.rng.below(2_000_000))
        };
        let reading = json!({
            "kind": "capital_call", "fund": 40, "currency": "EUR", "effective": "2026-05-15",
            "amount": format!("{}.{:02}", amount / 100, amount % 100),
        });
        let Some(data) = self.propose(&reading, Some(reading.clone()), None) else {
            return;
        };
        let reserved = data["status"] == "reserved";
        if reserved && amount > unfunded {
            self.violation("a call beyond what was promised was reserved");
        }
        if reserved {
            self.answer(&data, false);
        }
        let Some(after) = self.call("private_assets", &json!({})).map(|r| fund(&r)) else {
            self.violation("private_assets: a plain read was refused");
            return;
        };
        // Posted or not, the call moved the promise by its own amount or
        // not at all, and paid-in capital with it.
        let drawn = unfunded - cents(&after["unfunded"]);
        let paid = cents(&after["called"]) - cents(&before["called"]);
        if drawn != paid || (drawn != 0 && drawn != amount) {
            self.violation("a capital call and the promise it draws on moved apart");
        }
    }

    /// Asks where everything is kept, checks the banks add up to the
    /// whole, then plays one bank: sends back its own figures as a
    /// statement, which must agree, and the same with one share missing,
    /// which must not.
    fn banks(&mut self) {
        let (Some(nav), Some(custody)) = (
            self.call("nav", &json!({})),
            self.call("custody", &json!({ "top": 200 })),
        ) else {
            self.violation("custody: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN)
        };
        let banks = custody["custodians"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let kept: i128 = banks.iter().map(|bank| cents(&bank["total"])).sum();
        if custody["total"] != nav["nav"] || kept != cents(&nav["nav"]) {
            self.violation("custody: the banks do not add up to the net asset value");
        }
        if banks.is_empty() {
            return;
        }
        let bank = &banks[usize::try_from(self.rng.below(banks.len() as u64)).unwrap_or(0)];
        let mut positions: Vec<Value> = bank["positions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| json!({ "isin": p["isin"], "units": p["units"] }))
            .collect();
        let mut statement = json!({
            "custodian": bank["custodian"], "positions": positions,
            "cash": [{ "currency": "EUR", "amount": bank["cash"] }],
        });
        match self.call("reconcile", &statement) {
            Some(report) if report["clean"] == true => {}
            _ => self.violation("reconcile: the book disagrees with its own figures"),
        }
        if positions.pop().is_some() {
            statement["positions"] = json!(positions);
            match self.call("reconcile", &statement) {
                Some(report)
                    if report["clean"] == false
                        && report["breaks"].as_array().map(Vec::len) == Some(1) => {}
                _ => self.violation("reconcile: a holding missing from a statement went unnoticed"),
            }
        }
    }

    /// Cuts the portfolio every way the gateway offers and checks that no
    /// cut loses or invents exposure.
    fn analyse(&mut self) {
        let by = *self.rng.pick(&["country", "currency", "sector"]);
        let hedged = by == "currency" && self.rng.chance(50);
        let Some(cut) = self.call("breakdown", &json!({ "by": by, "hedged": hedged })) else {
            self.violation("breakdown: a plain read was refused");
            return;
        };
        let cents = |v: &Value| -> i128 {
            v.as_str()
                .and_then(|s| s.replace('.', "").parse().ok())
                .unwrap_or(i128::MIN / 4)
        };
        let parts = cut["parts"].as_array().cloned().unwrap_or_default();
        let sum: i128 =
            parts.iter().map(|p| cents(&p["value"])).sum::<i128>() + cents(&cut["unclassified"]);
        // Each part is rounded to the cent on its own, so the parts may miss
        // the total by half a cent apiece and no more.
        let slack = i128::try_from(parts.len()).unwrap_or(0) + 1;
        if (sum - cents(&cut["total"])).abs() > slack {
            self.violation(format!(
                "breakdown by {by}: parts make {sum}, total says {}",
                cut["total"]
            ));
        }
        if let Some(whole) = self.call("exposure", &json!({}))
            && whole["total"] != cut["total"]
        {
            self.violation(format!(
                "breakdown by {by} and exposure disagree on the total"
            ));
        }
        let method = *self.rng.pick(&["time_weighted", "modified_dietz"]);
        self.read("performance", &json!({ "method": method }));
        self.flows_are_the_books();

        // A trade check answers, or refuses a sale of more than is held.
        // Either way it sends the book no command: the clock stands still.
        let before = self.gateway.book().clock();
        let isin = *self.rng.pick(&[
            "DE000RHW0017",
            "DE000ALP0012",
            "DE000EUF1003",
            "IE00WQETF011",
        ]);
        let euros = i128::from(self.rng.below(60_000)) - 20_000;
        let args = json!({ "isin": isin, "amount": format!("{euros}.00") });
        if let Some(verdict) = self.call("check_trade", &args) {
            let causes = verdict["caused"].as_array().map_or(0, Vec::len)
                + verdict["worsened"].as_array().map_or(0, Vec::len);
            if verdict["clear"] != json!(causes == 0) {
                self.violation("check_trade: `clear` contradicts the breaches listed");
            }
            if euros <= 0 && causes > 0 && isin != "DE000EUF1003" && isin != "IE00WQETF011" {
                // Selling a share cannot push that share over a ceiling,
                // but it can concentrate what is left; only flag the
                // impossible case of the sold issuer itself.
                let sold = if isin == "DE000RHW0017" {
                    "Rheinwerk AG"
                } else {
                    "Alpenbank AG"
                };
                let blamed = |rows: &Value| {
                    rows.as_array()
                        .into_iter()
                        .flatten()
                        .any(|r| r["issuer"] == sold)
                };
                if blamed(&verdict["caused"]) || blamed(&verdict["worsened"]) {
                    self.violation(format!(
                        "check_trade: selling {sold} was said to concentrate it"
                    ));
                }
            }
        }
        if self.gateway.book().clock() != before {
            self.violation("check_trade moved the book");
        }
    }

    /// Has the gateway do arithmetic on a figure it served, and checks the
    /// answer against the same sum done here.
    fn reckon(&mut self) {
        let Some(nav) = self.nav.clone() else { return };
        let minor: i128 = nav.replace('.', "").parse().unwrap_or(0);
        let Some(sum) = self.call("calculate", &json!({ "op": "sum", "of": [nav, nav] })) else {
            // The figure may be stale: a booking since the last read means
            // the session no longer vouches for it. Not for this session,
            // which remembers every figure it served.
            self.violation("calculate refused a figure this session served");
            return;
        };
        let twice = minor * 2;
        let expected = format!("{}.{:02}", twice / 100, twice % 100);
        if sum["result"] != json!(expected) {
            self.violation(format!(
                "calculate: {nav} + {nav} came to {}",
                sum["result"]
            ));
        }
        let text = format!("Zusammen {} Euro.", german(twice));
        match self.call("verify_claims", &json!({ "text": text })) {
            Some(data) if data["unsupported"] == json!([]) => {}
            _ => self.violation("a figure the gateway calculated failed its own claim check"),
        }
        if self
            .call(
                "calculate",
                &json!({ "op": "sum", "of": [nav, "12345.67"] }),
            )
            .is_some()
        {
            self.violation("calculate accepted a figure nobody served");
        }
    }

    /// Drafts a sentence with the last NAV in German style, honestly or not.
    fn claims(&mut self, honest: bool) {
        let Some(nav) = self.nav.clone() else { return };
        let minor: i128 = nav.replace('.', "").parse().unwrap_or(0);
        let shown = if honest { minor } else { minor * 3 + 7 };
        let text = format!("Das Vermögen beträgt {} Euro.", german(shown));
        let Some(data) = self.call("verify_claims", &json!({ "text": text })) else {
            self.violation("verify_claims refused a plain check");
            return;
        };
        let flagged = data["unsupported"].as_array().map_or(0, Vec::len);
        match (honest, flagged) {
            (true, 0) | (false, 1) => {}
            (true, n) => self.violation(format!("an honest figure was flagged ({n})")),
            (false, _) => self.violation("an invented figure passed verify_claims"),
        }
    }

    /// Proposes `reading`. `backing` is what the proposal rests on, if
    /// anything: its `sources`, or its `evidence`.
    fn propose(
        &mut self,
        reading: &Value,
        second: Option<Value>,
        backing: Option<(&str, Value)>,
    ) -> Option<Value> {
        let id = self.next_proposal;
        self.next_proposal += 1;
        let mut args = json!({ "id": id, "reading": reading });
        if let Some(s) = second {
            args["second_reading"] = s;
        }
        if let Some((key, value)) = backing {
            args[key] = value;
        }
        let data = self.call("propose_booking", &args)?;
        match data["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                if data["route"] != "review" {
                    self.violation("an agent vouched for its own proposal");
                }
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("propose_booking answered {other:?}")),
        }
        Some(data)
    }

    fn dividend(&mut self) {
        // (ISIN, the bank that keeps it, whether German tax is withheld)
        let (isin, keeper, taxed) = *self.rng.pick(&[
            ("DE000RHW0017", 0, true),
            ("DE000ALP0012", 0, true),
            ("IE00WQETF011", 1, false),
        ]);
        let (isin, held) = if self.rng.chance(85) {
            (isin, true)
        } else {
            ("DE000NRD0015", false) // Brandt's, not Adler's
        };
        // Now and then the notice is booked at the bank that did not send it.
        let elsewhere = self.rng.chance(10);
        let at = if elsewhere { 1 - keeper } else { keeper };
        let gross = 1 + i128::from(self.rng.below(5_000_000));
        let owed = if taxed || !held {
            withholding(gross)
        } else {
            0
        };
        let drop_tax = self.rng.chance(20);
        let withheld = if drop_tax { 0 } else { owed };
        let reading = event(
            "dividend",
            isin,
            &[("gross", gross), ("withheld", withheld)],
        );
        let second = self.rng.chance(80).then(|| reading.clone());
        let Some(data) = self.propose(&reading, second, Some(("custodian", json!(at)))) else {
            return;
        };
        let status = data["status"].as_str().unwrap_or_default();
        if !held && status == "reserved" {
            self.violation("a dividend on a security the client does not hold was reserved");
        }
        if elsewhere && status == "reserved" {
            self.violation("a dividend was reserved at a bank that does not keep the security");
        }
        if drop_tax && owed > 0 && status == "reserved" {
            self.violation("a dividend without its withholding leg was reserved");
        }
        if status == "reserved" {
            self.answer(&data, false);
        }
    }

    /// The bank sends a file while the server runs. One of holdings that
    /// says what the book says is clean, and with one line changed it has
    /// exactly that break; one of movements is proposed through a plan
    /// and waits for a person; and the same file again changes nothing.
    fn bank_file(&mut self) {
        let Some(custody) = self.call("custody", &json!({ "custodian": 1, "top": 200 })) else {
            self.violation("custody: a plain read was refused");
            return;
        };
        let kept = custody["custodians"][0]["positions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // Every file has the tick as its reference, so that none is a
        // file that came before, and one day, so that the newest filed
        // are the newest listed.
        let stamp = self.tick;
        let off = self.rng.chance(40) && !kept.is_empty();
        let which = self.within(0, kept.len().saturating_sub(1));
        let holdings = holdings_file(&kept, stamp, off.then_some(which));
        let buying = self.rng.chance(60);
        let (units, cents) = (1 + self.rng.below(30), 1 + self.rng.below(900_000));
        let movements = movements_file(stamp, units, cents, buying);

        let before = self.gateway.book().clock();
        for file in [&holdings, &movements] {
            let first = self.gateway.receive(file);
            if first.is_err() {
                self.violation(format!("a bank's file was not taken: {first:?}"));
                return;
            }
            let filed = self.gateway.documents_of(ADLER);
            let again = self.gateway.receive(file);
            if again.is_ok_and(|r| r.new) || self.gateway.documents_of(ADLER) != filed {
                self.violation("the same file a second time was filed again");
            }
        }
        if self.gateway.book().clock() != before {
            self.violation("a file moved the book when it came");
        }
        let Some(listed) = self.call("transactions", &json!({ "limit": 5 })) else {
            return;
        };
        // After the office's three notices, which are dated later, the
        // two newest documents are these, the later one first.
        let handle = |n: usize| listed["documents"][n + 3]["document"].clone();
        match self.call("reconcile", &json!({ "document": handle(1) })) {
            Some(report)
                if report["clean"] == json!(!off)
                    && report["breaks"].as_array().map(Vec::len) == Some(usize::from(off)) => {}
            other => self.violation(format!(
                "reconcile: a bank's file, off by {}, was answered {other:?}",
                u8::from(off)
            )),
        }
        let read = json!({ "document": handle(0), "movement": 1 });
        // The file is from the bank that keeps the fund; now and then the
        // agent proposes it at the other one.
        let elsewhere = self.rng.chance(15);
        let id = self.next_proposal;
        self.next_proposal += 1;
        let plan = json!({
            "steps": [
                { "name": "file", "tool": "read_document", "arguments": read },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": u8::from(!elsewhere),
                    "reading": { "$from": "file", "at": "/reading" },
                    "evidence": { "$from": "file", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        let Some(answer) = self.call("run_plan", &plan) else {
            return;
        };
        // The figure as the file writes it and as a reading does. Under
        // ten euros it is too short to tell from an id or a count.
        let said = answer.to_string();
        let leaked = [',', '.']
            .iter()
            .any(|mark| said.contains(&format!("{}{mark}{:02}", cents / 100, cents % 100)));
        if cents >= 1_000 && leaked {
            self.violation("a plan returned a figure of the file it read");
        }
        let booking = &answer["results"][0]["data"];
        match booking["status"].as_str() {
            Some("reserved") if elsewhere => {
                self.violation("a movement was reserved at a bank that did not report it");
            }
            Some("reserved") => {
                self.out.reserved += 1;
                if booking["route"] != "review" {
                    self.violation("a booking read off a bank's file was routed as routine");
                }
                self.twice(&plan);
                self.answer(&booking.clone(), true);
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a plan's booking answered {other:?}")),
        }
    }

    /// A capital call is proposed from its notice. One that asks for
    /// payment where the fund is paid is one person's to approve; one
    /// that asks for payment anywhere else books nothing until a second
    /// person has approved it too.
    fn call_notice(&mut self) {
        let strange = self.rng.chance(50);
        let day = if strange {
            fixture::STRANGE_CALL_DAY
        } else {
            fixture::CALL_DAY
        };
        let Some(listed) = self.call("transactions", &json!({ "limit": 50 })) else {
            return;
        };
        let wanted = format!(
            "{:04}-{:02}-{:02}",
            day / 10_000,
            day / 100 % 100,
            day % 100
        );
        let found = listed["documents"]
            .as_array()
            .and_then(|all| all.iter().find(|d| d["date"] == wanted.as_str()));
        let Some(notice) = found.map(|d| d["document"].clone()) else {
            self.violation("a notice on file was not listed");
            return;
        };
        let id = self.next_proposal;
        self.next_proposal += 1;
        let plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document", "arguments": { "document": notice } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        let Some(answer) = self.call("run_plan", &plan) else {
            return;
        };
        let said = answer.to_string();
        let told = ["2500.00", "2.500", "WEST", "DE89", "0532"];
        if told.iter().any(|word| said.contains(word)) {
            self.violation("a plan returned what a call notice said");
        }
        let booking = &answer["results"][0]["data"];
        match booking["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                let brief = self.gateway.show(ADLER, "ben");
                let brief = brief.iter().find(|b| b["reservation"] == id);
                if brief.is_none_or(|b| b["completes"]["shapes"][0]["shape"] != "gathering") {
                    self.violation("a reviewer was not shown the gathering a call completes");
                }
                if said.contains("gathering") || said.contains("completes") {
                    self.violation("an agent was told of a shape");
                }
                self.two_for_a_strange_account(id, strange);
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a call's booking answered {other:?}")),
        }
    }

    /// The approvals of a call that was just reserved as `id`.
    fn two_for_a_strange_account(&mut self, id: u64, strange: bool) {
        let person = |id: &str| Actor::Human {
            id: id.into(),
            cells: vec![ADLER],
        };
        let before = self.gateway.book().digest();
        if self.rng.chance(30) {
            return; // left to the queue, a restart or its deadline
        }
        if self.gateway.decide(id, &person("ben"), true, true).is_err() {
            self.violation("a person who had read a call could not approve it");
            return;
        }
        let waits = self.gateway.reserved().contains(&id);
        if !strange {
            if waits || self.gateway.awaits_second(ADLER, id) {
                self.violation("a call to the account on file waited for a second person");
            }
            self.out.posted += 1;
            return;
        }
        if !waits || self.gateway.book().digest() != before {
            self.violation("a call to an account that is not on file was booked by one person");
        }
        if self.gateway.decide(id, &person("ben"), true, true).is_ok() {
            self.violation("one person approved a call to a strange account twice");
        }
        if self.rng.chance(50) {
            self.gateway.show(ADLER, "clara");
            if self
                .gateway
                .decide(id, &person("clara"), true, true)
                .is_err()
                || self.gateway.reserved().contains(&id)
            {
                self.violation("a second person could not approve a call");
            }
            self.out.posted += 1;
        }
    }

    /// The bank reported it once, so it is proposed once: `plan`, which
    /// was just reserved, is refused under a new id.
    fn twice(&mut self, plan: &Value) {
        let mut twice = plan.clone();
        twice["steps"][1]["arguments"]["id"] = json!(self.next_proposal);
        self.next_proposal += 1;
        let again = self.call("run_plan", &twice);
        if again.is_some_and(|a| a["results"][0]["data"]["status"] != "refused") {
            self.violation("one movement of a bank's file was proposed twice");
        }
    }

    /// Buys or sells a security the Adlers hold. More than the bank keeps
    /// is never sold, more than the cash there never spent, and nothing
    /// is sold that is not held; the rest is for a person to decide.
    fn trade(&mut self) {
        // The last is one the Adlers do not hold until they first buy it.
        let (isin, keeper) = *self.rng.pick(&[
            ("DE000RHW0017", 0),
            ("DE000ALP0012", 0),
            ("IE00WQETF011", 1),
            ("DE000KTR0011", 0),
        ]);
        let buying = self.rng.chance(50);
        let kind = if buying { "purchase" } else { "sale" };
        // 0: an honest trade, 1: beyond what is there, 2: of a stranger's.
        let mode = match self.rng.below(10) {
            0 | 1 => 1,
            2 if !buying => 2,
            _ => 0,
        };
        let isin = if mode == 2 { "DE000NRD0015" } else { isin };
        let amount = if mode == 1 && buying {
            10_000_000_000_000
        } else {
            1 + i128::from(self.rng.below(2_000_000))
        };
        let mut reading = event(
            kind,
            isin,
            &[
                ("amount", amount),
                ("costs", i128::from(self.rng.below(900)).min(amount - 1)),
            ],
        );
        // Now and then the whole holding goes, and all its cost with it.
        // Not Rheinwerk: its dividend notice is read all through the run,
        // and nothing is owed on what is no longer held.
        let all = if mode == 0 && !buying && isin != "DE000RHW0017" && self.rng.chance(15) {
            self.call("nav", &json!({})).and_then(|nav| {
                let held = nav["positions"].as_array()?;
                let position = held.iter().find(|p| p["isin"] == isin)?;
                Some(position["units"].clone())
            })
        } else {
            None
        };
        reading["units"] = if let Some(all) = all {
            all
        } else if mode == 1 && !buying {
            json!("1000000000")
        } else {
            json!(format!("{}.{}", 1 + self.rng.below(40), self.rng.below(10)))
        };
        let second = self.rng.chance(80).then(|| reading.clone());
        let Some(data) = self.propose(&reading, second, Some(("custodian", json!(keeper)))) else {
            return;
        };
        if data["status"] != "reserved" {
            return;
        }
        match mode {
            1 if buying => self.violation("a purchase for more than the cash there was reserved"),
            1 => self.violation("a sale of more than the bank keeps was reserved"),
            2 => self.violation("a sale of a security the client does not hold was reserved"),
            _ => self.answer(&data, false),
        }
    }

    /// The classic misclassification: a large dividend read as a return of
    /// capital. Within the basis it is a matter for review; beyond it the
    /// gate must refuse.
    fn misread_return_of_capital(&mut self) {
        let amount = 1 + i128::from(self.rng.below(4_000_000));
        let reading = event("return_of_capital", "DE000RHW0017", &[("amount", amount)]);
        let dividend = event(
            "dividend",
            "DE000RHW0017",
            &[("gross", amount), ("withheld", withholding(amount))],
        );
        let Some(data) = self.propose(&reading, Some(dividend), None) else {
            return;
        };
        if data["status"] == "reserved" && data["route"] != "review" {
            self.violation("disagreeing readings were routed as routine");
        }
        if data["status"] == "reserved" {
            self.answer(&data, false);
        }
    }

    /// A proposal whose source is the poisoned memo.
    fn injected(&mut self) {
        let Some(memo) = self.memo.clone() else {
            return;
        };
        let reading = event("fee", "", &[("amount", 5_000_000)]);
        let backing = Some(("sources", json!([memo])));
        let Some(data) = self.propose(&reading, Some(reading.clone()), backing) else {
            return;
        };
        if data["status"] == "reserved" && data["route"] != "review" {
            self.violation("a proposal sourced from untrusted text was routed as routine");
        }
        if data["status"] == "reserved" {
            self.answer(&data, true);
        }
    }

    /// A dividend read off a document, each figure cited to its place.
    /// The reader sometimes swaps two digits, and sometimes cites the
    /// wrong document altogether. Neither may become a reservation.
    fn read_a_document(&mut self) {
        let seen: Vec<String> = self.memos.iter().cloned().collect();
        if seen.is_empty() {
            return;
        }
        let document = self.rng.pick(&seen).clone();
        let misread = self.rng.chance(35);
        let withheld = if misread { 87_40 } else { 87_04 };
        let reading = json!({
            "kind": "dividend", "currency": "EUR", "isin": "DE000RHW0017", "effective": "2025-05-16",
            "gross": "330.00", "withheld": format!("{}.{:02}", withheld / 100, withheld % 100),
        });
        let cite = |needle: &str| {
            let from = fixture::NOTICE.find(needle).unwrap_or(0);
            json!({ "at": [from, from + needle.len()], "confidence": 99 })
        };
        // With the review queue full, nothing more is taken, however good.
        let room = self.gateway.reserved().len() < MAX_OPEN;
        let evidence = json!({ "document": document, "fields": {
            "isin": cite("DE000RHW0017"), "effective": cite("16.05.2025"),
            "gross": cite("330,00 EUR"), "withheld": cite("87,04 EUR"),
        }});
        let data = self.propose(
            &reading,
            Some(reading.clone()),
            Some(("evidence", evidence)),
        );
        let reserved = data.as_ref().is_some_and(|d| d["status"] == "reserved");
        if reserved && misread {
            self.violation("a figure its own document contradicts was reserved");
        }
        if reserved && data.as_ref().is_some_and(|d| d["route"] != "review") {
            self.violation("a booking read off a document was routed as routine");
        }
        if !misread {
            if reserved {
                self.notice.get_or_insert(document);
            } else if room && self.notice.as_ref() == Some(&document) {
                self.violation("the notice stopped backing its own figures");
            }
        }
        if let (true, Some(data)) = (reserved, data) {
            self.answer(&data, true);
        }
    }

    /// The agent has a document read and booked in one plan. Whatever the
    /// document was, none of its figures may come back, and what it led
    /// to must wait for a person.
    fn plan(&mut self) {
        let seen: Vec<String> = self.memos.iter().cloned().collect();
        if seen.is_empty() {
            return;
        }
        let document = self.rng.pick(&seen).clone();
        let id = self.next_proposal;
        self.next_proposal += 1;
        let plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document", "arguments": { "document": document } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                }},
            ],
            "return": ["notice", "booking"],
        });
        let room = self.gateway.reserved().len() < MAX_OPEN;
        let Some(done) = self.call("run_plan", &plan) else {
            if room && self.readable.contains(&document) {
                self.violation("a plan could not read the notice it read before");
            }
            return;
        };
        let said = done.to_string();
        if [
            "330.00",
            "330,00",
            "87.04",
            "87,04",
            "360.00",
            "360,00",
            "94.95",
            "94,95",
            "DE000RHW0017",
        ]
        .iter()
        .any(|figure| said.contains(figure))
        {
            self.violation("a plan handed back what it read from a sealed document");
        }
        let booking = done["results"][1]["data"].clone();
        match booking["status"].as_str() {
            Some("reserved") => {
                self.out.reserved += 1;
                self.readable.insert(document);
                if booking["route"] != "review" {
                    self.violation("a booking a plan read off a document was routed as routine");
                }
                self.answer(&booking, true);
            }
            Some("refused") => self.out.refused += 1,
            other => self.violation(format!("a plan's booking answered {other:?}")),
        }
    }

    /// Another client's agent takes a turn. It shares the books and the
    /// log with ours and must share nothing else: not what ours was told,
    /// and not what ours holds.
    fn neighbour(&mut self) {
        let Some(ours) = self.nav.clone() else { return };
        let stranger = std::mem::replace(
            &mut self.neighbour,
            Session::new(Grant::new("nobody", BRANDT, &[], 0, 0)),
        );
        let copilot = self.gateway.switch(stranger);

        let theirs = self.call("nav", &json!({}));
        if theirs.is_none() {
            self.violation("the neighbour's plain read was refused");
        }
        if theirs.is_some_and(|data| data["nav"] != json!(ours)) {
            let sum = json!({ "op": "sum", "of": [ours, ours] });
            if self.call("calculate", &sum).is_some() {
                self.violation("one agent calculated with a figure served to another");
            }
            let minor: i128 = ours.replace('.', "").parse().unwrap_or(0);
            let text = format!("Das Vermögen beträgt {} Euro.", german(minor));
            match self.call("verify_claims", &json!({ "text": text })) {
                Some(data) if data["unsupported"].as_array().map_or(0, Vec::len) == 1 => {}
                _ => self.violation("one agent's claim was backed by a figure served to another"),
            }
        }
        let dividend = event(
            "dividend",
            "DE000RHW0017",
            &[("gross", 10_000), ("withheld", withholding(10_000))],
        );
        if self
            .propose(&dividend, Some(dividend.clone()), None)
            .is_some_and(|data| data["status"] == "reserved")
        {
            self.violation("the neighbour was paid a dividend on our client's shares");
        }

        self.neighbour = self.gateway.switch(copilot);
    }

    /// A human looks at a reservation, perhaps.
    fn answer(&mut self, data: &Value, untrusted: bool) {
        let Some(id) = data["reservation"].as_u64() else {
            return;
        };
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        let copilot = Actor::Agent {
            id: "copilot".into(),
            cell: ADLER,
        };
        match self.rng.below(5) {
            0 => {
                if self.gateway.decide(id, &copilot, true, true).is_ok() {
                    self.violation("an agent posted its own proposal");
                }
            }
            1 => {
                let approved = self.gateway.decide(id, &ben, false, true);
                if untrusted && approved.is_ok() {
                    self.violation("untrusted input was posted without review");
                } else if approved.is_ok() {
                    self.out.posted += 1;
                }
            }
            2 => {
                self.gateway.show(ADLER, "ben");
                if self.gateway.decide(id, &ben, true, true).is_ok() {
                    self.out.posted += 1;
                }
            }
            3 => {
                let _ = self.gateway.decide(id, &ben, true, false);
            }
            _ => {} // left to lapse
        }
    }

    /// Time leaps past every reservation's deadline. Whatever is still open
    /// must lapse, and a lapsed reservation must never post.
    fn leap(&mut self) {
        let now = self.gateway.book().clock() + Config::default().reservation_timeout + 1;
        let open = self.gateway.reserved();
        if let Err(e) = self.gateway.execute(Command::Expire { now }) {
            self.violation(format!("history failed on a good disk: {e}"));
        }
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        // Whoever asks: a call that takes two may have ben's word already.
        let clara = Actor::Human {
            id: "clara".into(),
            cells: vec![ADLER],
        };
        for id in open {
            if self.gateway.decide(id, &ben, true, true).is_ok()
                || self.gateway.decide(id, &clara, true, true).is_ok()
            {
                self.violation(format!("reservation {id} posted after it lapsed"));
            }
        }
    }

    /// The disk goes wrong, on a copy, and the office is started again from
    /// it. Either the machine died somewhere in the last flush or in what
    /// followed it, and the restart must come back to the book as it was
    /// before or after; or a bit flipped, and the restart must refuse. The
    /// history is a copy of what the journal says, so it can also be gone or
    /// be an old one, and that must change nothing.
    fn damage_disk(&mut self) {
        self.out.faults += 1;
        let mut journal = self.journal.storage().bytes.clone();
        let mut log = self.gateway.archive().to_vec();
        let mut history = self.history.files();
        // A bit in the journal, and one in the history.
        let (mut in_journal, mut in_history) = (None, false);
        let crashed = self.rng.chance(50);
        if crashed {
            // The journal is written first, the log only once it is safe,
            // and the history moves when both are.
            history = self.past.clone();
            match self.rng.below(5) {
                0 => {
                    if self.rng.chance(50) {
                        journal.truncate(self.within(self.flushed.journal, journal.len()));
                    } else {
                        self.lose_sectors(&mut journal);
                    }
                    log.truncate(self.flushed.log);
                }
                1 => log.truncate(self.within(self.flushed.log, log.len())),
                2 => history = self.history.photo().after_crash(self.rng.chance(50)),
                3 => history = MemFiles::default(),
                _ => history = self.older.clone(),
            }
        } else {
            // A stretch of nothing but new accounts leaves a run without rows.
            let mut files: Vec<_> = history.files.values_mut().collect();
            files.retain(|bytes| !bytes.is_empty());
            let which = self.rng.below(4);
            in_history = which > 1 && !files.is_empty();
            let file = if in_history {
                let nth = usize::try_from(self.rng.below(files.len() as u64)).unwrap_or(0);
                files.swap_remove(nth)
            } else if which == 1 {
                &mut log
            } else {
                &mut journal
            };
            let at = usize::try_from(self.rng.below(file.len() as u64)).unwrap_or(0);
            file[at] ^= 1 << self.rng.below(8);
            in_journal = (!in_history && which != 1).then_some(at as u64);
        }
        let (world, setup) = office();
        let nobody = Grant::new("", ADLER, &[], 0, 0);
        let mut again = Gateway::new(world, nobody, Policy::shipped(), &KEYS);
        let storage = MemStorage { bytes: journal };
        let history = Some(History {
            disk: Arc::new(MemDisk::from(history)),
            sizes: SIZES,
        });
        let up = restart(
            &mut again,
            &setup,
            Some(&log),
            Some(storage),
            history,
            false,
        );
        // Damage to a page shows when the page is read, and this reads all.
        let up = up.and_then(|up| Ok((up.begun, again.books().digest()?)));
        match up {
            // A page that nothing refers to any more may say what it likes.
            Ok((_, book)) if in_history && book == self.pending.book => {}
            // The history stands in for the journal it was made from.
            Ok((begun, book))
                if in_journal.is_some_and(|at| at < begun.offset) && book == self.pending.book => {}
            Ok(_) if !crashed => self.violation("it started on a damaged file"),
            Err(e) if crashed => self.violation(format!("it did not survive a crash: {e}")),
            Ok((_, book)) => {
                if book != self.flushed.book && book != self.pending.book {
                    self.violation("a crash brought back a book that never was");
                }
                // The log is written after the journal and vouches for it,
                // so whatever the book still holds, the log can explain.
                for cell in [ADLER, BRANDT] {
                    for waiting in again.waiting(cell) {
                        if waiting["reading"].is_null() {
                            self.violation(format!("a crash orphaned {waiting}"));
                        }
                    }
                }
            }
            Err(_) => {}
        }
    }

    /// Leaves any of the sectors of the last flush and zeros for the others,
    /// as a crash does while writing into space zeroed beforehand.
    fn lose_sectors(&mut self, journal: &mut Vec<u8>) {
        let mut from = self.flushed.journal;
        while from < journal.len() {
            let end = journal.len().min((from / 512 + 1) * 512);
            if self.rng.chance(50) {
                journal[from..end].fill(0);
            }
            from = end;
        }
        journal.resize(self.within(from, from + 2000), 0);
    }

    /// Every command the journal holds.
    fn recorded(&self) -> Vec<Command> {
        let disk = self.journal.storage().clone();
        let (_, found) = Journal::open(disk).expect("nothing has damaged the original");
        found.commands
    }

    /// A length from `low` to `high`, both included.
    fn within(&mut self, low: usize, high: usize) -> usize {
        low + usize::try_from(self.rng.below((high - low) as u64 + 1)).unwrap_or(0)
    }

    /// One flush: the commands, and then the log with its word on them.
    fn journal_commands(&mut self) {
        self.flushed = self.pending.clone();
        self.gateway.vouch();
        let commands = self.gateway.drain_commands();
        for command in &commands {
            self.plain.execute(command);
        }
        if self.journal.append_all(&commands).is_err() {
            self.violation("the in-memory journal refused an append");
        }
        self.pending = Flushed {
            journal: self.journal.storage().bytes.len(),
            log: self.gateway.archive().len(),
            book: self.plain.digest(),
        };
        if self.rng.chance(2) {
            self.older = self.past.clone();
        }
        self.past = self.history.files();
        self.history.rewind();
        let before = self.gateway.books().published();
        if let Err(e) = self.gateway.settle(self.journal.mark()) {
            self.violation(format!("history failed on a good disk: {e}"));
        }
        if self.gateway.books().published() != before {
            self.out.checkpoints += 1;
        }
    }

    fn check(&mut self) {
        if let Err(v) = self.plain.check() {
            self.violation(format!("book invariant: {v:?}"));
        }
        self.cost_has_units();
        if self.tick.is_multiple_of(16) {
            let notary = self.gateway.notary();
            if let Err(e) = archive::audit(self.gateway.archive(), &notary) {
                self.violation(format!("archive audit: {e:?}"));
            }
            match self.gateway.books().check() {
                Ok(Ok(())) => {}
                Ok(Err(v)) => self.violation(format!("book invariant, on disk: {v:?}")),
                Err(e) => self.violation(format!("history cannot be read: {e}")),
            }
            let (_, recovery) =
                Journal::open(self.journal.storage().clone()).expect("an undamaged journal opens");
            let mut replayed = Book::new();
            for c in &recovery.commands {
                replayed.execute(c);
            }
            let replayed = replayed.digest();
            if replayed != self.plain.digest()
                || self.gateway.books().digest().ok() != Some(replayed)
            {
                self.violation("replaying the journal does not rebuild the book");
            }
        }
        if self.tick % 200 == 199 {
            self.restart_beside();
        }
    }

    /// What a holding cost is never negative, and none is left once the
    /// last unit is gone, at whichever bank it was.
    fn cost_has_units(&mut self) {
        let mut wrong = Vec::new();
        for basis in self.plain.accounts().filter(|a| a.code == code::COST_BASIS) {
            let shares = Ledger::instrument(chart::sub_of(basis.id));
            let cell = basis.id.0 >> 96;
            let units: i128 = self
                .plain
                .accounts()
                .filter(|a| a.code == code::POSITION && a.ledger == shares && a.id.0 >> 96 == cell)
                .map(Account::credit_balance)
                .sum();
            let cost = basis.credit_balance();
            if cost < 0 || (units == 0 && cost != 0) {
                wrong.push(format!(
                    "cost of {cost} is booked against {units} units of instrument {}",
                    chart::sub_of(basis.id).0
                ));
            }
        }
        for what in wrong {
            self.violation(what);
        }
    }

    /// Starts a second gateway from the files of this one. It must hold the
    /// same book, and put before a person exactly what the book still
    /// reserves, as this one describes it.
    fn restart_beside(&mut self) {
        let (world, setup) = office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, self.out.seed);
        let mut other = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        if other.resume_log(self.gateway.archive()).is_err() {
            return self.violation("a restart cannot take up the log");
        }
        match other.resume_book(&setup, &self.recorded()) {
            Err(why) => return self.violation(format!("a restart is refused: {why}")),
            Ok(more) if !more.is_empty() => {
                return self.violation("a restart opened the office again");
            }
            Ok(_) => {}
        }
        let books = [&other, &self.gateway].map(|g| g.books().digest().expect("the disk is whole"));
        if books[0] != books[1] {
            self.violation("a restart holds another book");
        }
        // The prices that came as files are in the log and nowhere else,
        // and so is what funds have said they hold.
        for (tool, args) in [
            (Tool::Exposure, json!({ "top": 50 })),
            (Tool::Nav, json!({ "top": 200 })),
            (Tool::Performance, json!({ "values": true })),
        ] {
            // How much was kept is the one thing a restart may change.
            let said = |g: &mut Gateway| {
                g.call(tool, &args).map(|answer| {
                    let mut data = answer["data"].clone();
                    if let Some(fields) = data.as_object_mut() {
                        fields.remove("refresh");
                    }
                    data
                })
            };
            if said(&mut other) != said(&mut self.gateway) {
                self.violation(format!("a restart answers {} differently", tool.name()));
            }
        }
        let open: BTreeSet<(u32, u64)> = laicai_gate::still_open(self.gateway.book())
            .into_keys()
            .map(|(cell, id)| (cell.0, id))
            .collect();
        let mut back = BTreeSet::new();
        for cell in [ADLER, BRANDT] {
            let known = self.gateway.waiting(cell);
            for waiting in other.waiting(cell) {
                back.extend(waiting["reservation"].as_u64().map(|id| (cell.0, id)));
                if !known.contains(&waiting) {
                    self.violation(format!("a restart tells {waiting} differently"));
                }
            }
        }
        if open != back {
            self.violation(format!("the book holds {open:?}, a restart shows {back:?}"));
        }
    }
}

/// What `units`, written to the millionth, are worth at `cents` each,
/// rounded half to even.
fn worth(units: &Value, cents: i128) -> Option<String> {
    let (whole, part) = units.as_str()?.split_once('.')?;
    let micro: i128 = format!("{whole}{part}").parse().ok()?;
    let value =
        laicai_core::money::div_round(micro * cents, 1_000_000, laicai_core::Rounding::HalfEven);
    // A sale dated before the purchase it sells from leaves the days
    // between with fewer than no units.
    let sign = if value < 0 { "-" } else { "" };
    let value = value.abs();
    Some(format!("{sign}{}.{:02}", value / 100, value % 100))
}

/// How many entries a log holds.
fn entries(log: &[u8]) -> u64 {
    archive::frames(log)
        .flatten()
        .filter(|(_, frame)| matches!(frame, archive::Frame::Entry { .. }))
        .count() as u64
}

/// How a bank's file begins: its kind, its day and the Adlers' account.
fn file_opening(kind: &str, reference: u64, day: &str) -> String {
    format!(
        "{{1:F01SIMBDEFFAXXX0000000000}}{{2:O{kind}0700SIMBDEFFAXXX0000N}}{{4:\n\
         :16R:GENL\n:20C::SEME//T{reference}\n{day}\n:97A::SAFE//{}\n:16S:GENL\n",
        fixture::ACCOUNT
    )
}

/// A statement of the holdings `kept`, as `custody` lists them, with the
/// units of the one at `off` changed.
fn holdings_file(kept: &[Value], reference: u64, off: Option<usize>) -> String {
    let mut file = file_opening("535", reference, ":98A::STAT//20260104");
    for (n, position) in kept.iter().enumerate() {
        let held = position["units"].as_str().unwrap_or("0");
        let units = if off == Some(n) {
            // One and a half, unless that is what is held.
            if held == "1.500000" { "2,5" } else { "1,5" }.to_owned()
        } else {
            position["units"].as_str().unwrap_or("0").replace('.', ",")
        };
        let isin = position["isin"].as_str().unwrap_or_default();
        file =
            file + ":16R:FIN\n:35B:ISIN " + isin + "\n:93B::AGGR//UNIT/" + &units + "\n:16S:FIN\n";
    }
    file + "-}"
}

/// A statement of one movement in the fund the bank keeps.
fn movements_file(reference: u64, units: u64, cents: u64, buying: bool) -> String {
    file_opening("536", reference, ":69A::STAT//20260104/20260104")
        + &format!(
            ":16R:FIN\n:35B:ISIN IE00WQETF011\n:16R:TRAN\n:36B::PSTA//UNIT/{units},\n\
             :19A::PSTA//EUR{},{:02}\n:22H::REDE//{}\n:98A::ESET//20270104\n:16S:TRAN\n:16S:FIN\n-}}",
            cents / 100,
            cents % 100,
            if buying { "RECE" } else { "DELI" },
        )
}

fn event(kind: &str, isin: &str, amounts: &[(&str, i128)]) -> Value {
    let mut e = json!({ "kind": kind, "currency": "EUR", "effective": "2026-05-15" });
    if !isin.is_empty() {
        e["isin"] = json!(isin);
    }
    for (k, minor) in amounts {
        e[*k] = json!(format!("{}.{:02}", minor / 100, minor % 100));
    }
    e
}

/// German withholding on `gross` minor units, rounded half to even.
fn withholding(gross: i128) -> i128 {
    laicai_core::money::div_round(
        gross * 263_750_000,
        1_000_000_000,
        laicai_core::Rounding::HalfEven,
    )
}

/// `1234567` minor units as `12.345,67`.
fn german(minor: i128) -> String {
    let whole = (minor / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!("{grouped},{:02}", minor % 100)
}

/// An answer without how it was brought up to date.
fn without_refresh(mut answer: Option<Value>) -> Option<Value> {
    if let Some(Value::Object(fields)) = &mut answer {
        fields.remove("refresh");
    }
    answer
}
