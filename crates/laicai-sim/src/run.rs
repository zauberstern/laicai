//! One simulated run: a seed, a few hundred ticks, and a list of everything
//! that should not have happened.
//!
//! Each tick an agent does something through the real JSON-RPC path.
//! Sometimes a human answers, another client's agent takes a turn, time
//! leaps, the machine dies in the middle of a flush, or a bit on the disk
//! flips. The invariants are checked after every tick, and a violation does
//! not end the run. The method is `FoundationDB`'s (Zhou et al., SIGMOD
//! 2021).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use laicai_book::store::{Sizes, disk::MemFiles};
use laicai_book::{Account, Book, Command, Journal, Ledger, MemStorage, Transfer, code};
use laicai_core::{Currency, TransferId};
use laicai_flow::{Grant, Policy, Tool};
use laicai_gate::chart;
use laicai_seal::archive;
use laicai_wire::restart::{History, restart};
use laicai_wire::trail;
use laicai_wire::world::World;
use laicai_wire::{Annotation, Gateway, Keys, Session, verify_result};
use serde_json::{Value, json};

use crate::camera::Camera;
use crate::fixture::{self, ADLER, BRANDT};
use crate::house::Payday;
use crate::rng::{Rng, Tape};

mod asking;
mod disk;
mod events;
mod files;

use asking::Given;
use disk::Flushed;
use files::Said;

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
    /// Whether history last moved while its flush was on its way.
    meanwhile: bool,
    /// The disk before the last flush and after it.
    flushed: Flushed,
    pending: Flushed,
    next_request: u64,
    next_proposal: u64,
    nav: Option<String>,
    /// What the client was said to have once a proposal is booked, and which.
    promised: Option<(u64, Value)>,
    memo: Option<String>,
    /// Every memo handle seen, and the one found to be the dividend notice.
    memos: BTreeSet<String>,
    /// How a reviewer knows each of them.
    named: BTreeMap<String, String>,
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

/// The most ticks a tape can last. A run gets slower as its log grows.
const TAPED: u64 = 400;

/// Runs `ticks` ticks of seed `seed`.
pub fn run(seed: u64, ticks: u64) -> Outcome {
    let mut sim = Sim::open(seed, None);
    let mut payday = Payday::new(seed);
    for tick in 0..ticks {
        sim.tick(tick);
        for wrong in payday.tick(tick) {
            sim.violation(wrong);
        }
    }
    (sim.out.settled, sim.out.forged, sim.out.crashes) = payday.counts;
    sim.look_back();
    sim.out
}

/// Runs until every choice on `tape` is made. Whoever writes the tape decides
/// what the agent does, what the disk does and when, in one line of bytes: a
/// fuzzer that sees which code a run reached can change all of it together
/// (after Tamias, SOSP 2026).
///
/// The first byte says whose run it is: the office's, or the payment house's,
/// which have nothing to do with each other and take turns in [`run`].
pub fn run_tape(tape: &[u8]) -> Outcome {
    let (&which, choices) = tape.split_first().unwrap_or((&0, &[]));
    let (seed, tape) = (u64::from(which), Tape::new(choices));
    let ticks = (0..TAPED).take_while(|_| !tape.is_spent());
    if which.is_multiple_of(4) {
        let mut out = Outcome {
            seed,
            ..Outcome::default()
        };
        // One house in four has nobody who signs.
        let mut payday = Payday::with(seed / 4, Rng::taped(seed, &tape));
        for tick in ticks {
            let wrong = payday.tick(tick);
            out.violations
                .extend(wrong.into_iter().map(|what| (tick, what)));
        }
        (out.settled, out.forged, out.crashes) = payday.counts;
        return out;
    }
    let mut sim = Sim::open(seed, Some(&tape));
    ticks.for_each(|tick| sim.tick(tick));
    sim.look_back();
    sim.out
}

impl Sim {
    /// The office on its first day.
    fn open(seed: u64, tape: Option<&Tape>) -> Sim {
        let rng = || tape.map_or(Rng::new(seed), |tape| Rng::taped(seed, tape));
        let (world, setup) = office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, seed);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        let history = Camera::new(rng());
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
        Sim {
            rng: rng(),
            fixture: Arc::new(fixture::office().0),
            gateway,
            journal,
            plain,
            past: history.files(),
            older: MemFiles::default(),
            meanwhile: false,
            history,
            flushed: opened.clone(),
            pending: opened,
            next_request: 1,
            next_proposal: 1,
            nav: None,
            promised: None,
            memo: None,
            memos: BTreeSet::new(),
            named: BTreeMap::new(),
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
        }
    }

    fn tick(&mut self, tick: u64) {
        self.tick = tick;
        self.gateway.set_time(tick);
        self.step();
        self.journal_commands();
        self.check();
        // Not at every step, so that changes also pile up between two
        // looks and are taken together.
        if tick % 3 == 2 {
            self.kept_is_afresh();
        }
    }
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

    /// A length from `low` to `high`, both included.
    fn within(&mut self, low: usize, high: usize) -> usize {
        low + usize::try_from(self.rng.below((high - low) as u64 + 1)).unwrap_or(0)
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
            if let Err(e) = trail::entries_agree(self.gateway.archive()) {
                self.violation(format!("the log contradicts itself: {e}"));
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
}
