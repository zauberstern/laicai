//! One agent's session with the books of one client.
//!
//! Every tool call takes the same road, in this order: the capability names
//! the tool, the policy allows it, the tool runs against the book, and its
//! answer is minimised, scrubbed, logged and handed back with a receipt. A
//! refused call never touches the book, and an answer the scrubber refuses
//! never reaches log or agent.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::store::StoreError;
use laicai_book::{Book, Command, PagedBook, Position};
use laicai_core::{CellId, Digest, InstrumentId, TransferId, canon};
use laicai_flow::{Actor, Grant, Handle, Influence, Policy, Tool, Vault};
use laicai_gate as gate;
use laicai_lens::Exposures;
use laicai_seal::archive::Written;
use laicai_seal::claims;
use laicai_seal::{Log, Notary, Receipt};
use serde_json::{Value, json};

use crate::guard::{self, Scrubber};
use crate::rpc::{Standing, object};
use crate::tools;
use crate::world::World;

mod analysis;
mod before;
mod custody;
mod daily;
mod evidence;
mod inbox;
pub use inbox::{Filed, Priced, Received, Taken};
pub(crate) use inbox::{Filings, file_logged};
mod outside;
mod overview;
mod plan;
mod private;
mod reader;
mod restart;
mod shape;

pub use restart::Opened;

mod log;
mod movements;
mod proposing;
mod receipt;
mod review;
mod say;
mod served;
mod what_if;
mod worth;

use log::Owed;
pub use log::{NotResumed, last_position};
pub(crate) use log::{books_key, event_key, question_key};
pub(crate) use outside::outside_key;
pub(crate) use overview::parts;
use proposing::action;
pub(crate) use receipt::receipt_json;
pub use receipt::{receipt_from, verify_result};
use review::{First, Waiting};
use say::names_in;
use served::Served;
pub(crate) use worth::holdings_in;

/// The secrets a gateway runs with. Both are 32 bytes of seed material that
/// the operator provides; neither is ever derived from anything an agent sees.
#[derive(Clone)]
pub struct Keys {
    /// Seeds the notary's ed25519 key.
    pub notary: [u8; 32],
    /// Keys the pseudonyms.
    pub pseudonyms: [u8; 32],
}

/// A tool call that did not produce an answer, in words the agent can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

/// A tool's answer in its parts.
pub(crate) struct Told {
    pub(crate) data: Value,
    /// `data` as it was logged, letter for letter.
    pub(crate) text: String,
    /// Its place in the log.
    pub(crate) place: u64,
    key: Digest,
    said: Digest,
}

/// What belongs to one agent rather than to the books: its grant, and
/// the figures and dates it has been served.
#[derive(Debug)]
pub struct Session {
    grant: Grant,
    agent: Actor,
    /// Every figure served this session; `verify_claims` checks against these.
    facts: Served,
    /// Every date served this session, as `yyyymmdd`.
    dates: BTreeSet<u32>,
    /// Every name served this session that has a digit in it: the digits
    /// of `Fund 0193` are no figure.
    names: BTreeSet<String>,
    /// What the host said of the grant, last it was asked.
    standing: Standing,
}

impl Session {
    /// A session for a verified grant. Verify the token first, with
    /// [`laicai_flow::capability::verify`]; this constructor trusts its input.
    pub fn new(grant: Grant) -> Session {
        Session {
            agent: Actor::Agent {
                id: grant.agent.clone(),
                cell: grant.cell,
            },
            grant,
            facts: Served::default(),
            dates: BTreeSet::new(),
            names: BTreeSet::new(),
            standing: Standing::Good,
        }
    }

    /// The grant this session runs on.
    pub fn grant(&self) -> &Grant {
        &self.grant
    }
}

/// The books, the log and the rules, and the one session being served.
pub struct Gateway {
    world: World,
    session: Session,
    policy: Policy,
    config: gate::Config,
    log: Log,
    archive: Vec<u8>,
    /// The digest of the archive from its beginning, up to `hashed` bytes
    /// into what is in `archive`.
    written: Written,
    hashed: usize,
    /// Entries in the log when it last recorded that digest.
    summed: u64,
    /// The first entry that what is being done now makes, if it is known:
    /// what every later entry of it names as its `flow`.
    flow: Option<u64>,
    vault: Vault,
    memos: BTreeMap<TransferId, Handle>,
    /// Handles of notices, by client and place in the client's file.
    filed: BTreeMap<(CellId, usize), Handle>,
    /// What a reviewer knows the text behind each handle by.
    named: BTreeMap<Handle, String>,
    scrubber: Scrubber,
    /// Whether the log has entries that no signed head covers.
    unsigned: bool,
    /// What answers are owed receipts for, since the last head: by what they
    /// are about, what was said and where it was logged.
    owed: BTreeMap<Digest, Owed>,
    /// Receipts that were made and not yet collected, by the same places.
    made: BTreeMap<u64, Receipt>,
    pseudonyms: [u8; 32],
    exposures: Exposures,
    /// Each client's days and the return linked from them, as far as
    /// anyone has asked.
    values: laicai_lens::chain::Chain,
    /// What those days were made from, to tell what has changed since.
    seen: BTreeMap<CellId, daily::Seen>,
    /// The holdings the exposure view has been told of, per cell.
    applied: BTreeMap<CellId, BTreeMap<InstrumentId, i128>>,
    /// Reservations waiting for a person, per cell.
    reserved: BTreeMap<CellId, BTreeMap<u64, Waiting>>,
    /// Proposals an earlier run logged, until the book is resumed and says
    /// which of them are still open.
    recalled: BTreeMap<(CellId, u64), Value>,
    /// Who the log says approved a proposal first, where it takes two.
    firsts: BTreeMap<(CellId, u64), First>,
    /// What each proposal was of, to know another of the same.
    proposed: BTreeMap<(CellId, u64), before::Proposed>,
    /// Which accounts the documents of a call asked to be paid.
    asked: BTreeMap<(CellId, u64), Vec<String>>,
    /// The banks' files this run has filed, and those the log says came,
    /// by digest.
    received: BTreeSet<Digest>,
    /// The banks' movements that were proposed, each with the proposal
    /// that is of it.
    proposed_from: BTreeMap<Digest, u64>,
    logged_files: BTreeSet<Digest>,
    /// Why the filings in the log do not fit the office file.
    unfit: Option<String>,
    /// Every agent another vendor's server has ever told something, and
    /// which servers did: neither a new token, another client nor a restart makes it
    /// forget.
    told_outside: BTreeMap<String, BTreeSet<Influence>>,
    /// What went to other vendors' servers in the last day.
    sent: outside::Sent,
    now: u64,
    pin: Digest,
    journal: Vec<Command>,
    /// Where the journal stands with every command applied, if the log is
    /// to vouch for it, and where the log last said it stood.
    position: Option<Position>,
    vouched: Option<Position>,
    /// Whether the log carried on has settled proposals after that, which
    /// the books then know nothing of.
    unvouched: bool,
    /// The checkpoints of the books' history that the log named last,
    /// newest first.
    histories: [Option<Digest>; 2],
}

/// What an exposure means does not change while a server runs. What funds
/// hold does, and is handed to the view as the change it is.
const LOOK_THROUGH: Digest = Digest::ZERO;

/// What a caller is told when the disk has let the books down. Which file
/// it was is for the operator, who finds out at the next restart.
fn unreadable(_: StoreError) -> Refusal {
    Refusal("the books could not be read".into())
}

/// Whether two logins name one person: a name is a name whatever its
/// capitals and the blanks around it.
fn same_person(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

impl core::fmt::Debug for Gateway {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Gateway")
            .field("cell", &self.session.grant.cell)
            .field("agent", &self.session.grant.agent)
            .finish_non_exhaustive()
    }
}

impl Gateway {
    /// A gateway for a verified grant. Verify the token first, with
    /// [`laicai_flow::capability::verify`]; this constructor trusts its input.
    pub fn new(world: World, grant: Grant, policy: Policy, keys: &Keys) -> Gateway {
        // No client's name or account number leaves in anyone's answer.
        // Counterparties are not on the list, since a payer called `EUR`
        // would have every answer withheld; they leave as pseudonyms.
        let sensitive: Vec<&str> = world
            .clients
            .values()
            .flat_map(|c| std::iter::once(&c.name).chain(&c.sensitive))
            .map(String::as_str)
            .collect();
        let scrubber = Scrubber::new(sensitive);
        let pin = tools::pin(&tools::listing(Tool::ALL));
        Gateway {
            session: Session::new(grant),
            world,
            policy,
            config: gate::Config::default(),
            log: Log::new(Notary::from_seed(&keys.notary)),
            archive: Vec::new(),
            written: Written::default(),
            hashed: 0,
            summed: 0,
            flow: None,
            vault: Vault::default(),
            memos: BTreeMap::new(),
            filed: BTreeMap::new(),
            named: BTreeMap::new(),
            scrubber,
            unsigned: false,
            owed: BTreeMap::new(),
            made: BTreeMap::new(),
            pseudonyms: keys.pseudonyms,
            exposures: Exposures::new(),
            values: laicai_lens::chain::Chain::new(),
            seen: BTreeMap::new(),
            applied: BTreeMap::new(),
            reserved: BTreeMap::new(),
            recalled: BTreeMap::new(),
            received: BTreeSet::new(),
            firsts: BTreeMap::new(),
            proposed: BTreeMap::new(),
            asked: BTreeMap::new(),
            proposed_from: BTreeMap::new(),
            logged_files: BTreeSet::new(),
            unfit: None,
            told_outside: BTreeMap::new(),
            sent: outside::Sent::default(),
            now: 0,
            pin,
            journal: Vec::new(),
            position: None,
            vouched: None,
            unvouched: false,
            histories: [None; 2],
        }
    }

    /// Serves `session` from now on and hands back the one served until
    /// now. The books, the log and the vault stay; only whose questions
    /// are being answered changes.
    pub fn switch(&mut self, session: Session) -> Session {
        std::mem::replace(&mut self.session, session)
    }

    /// Advances the gateway's clock (milliseconds, or any monotone unit the
    /// capability's `not_after` is written in).
    pub fn set_time(&mut self, now: u64) {
        self.now = self.now.max(now);
    }

    /// The cell this session serves.
    pub fn cell(&self) -> CellId {
        self.session.grant.cell
    }

    /// The ledger, for the human side of the house, with as much of the past
    /// as is in memory. All of it is in [`Gateway::books`].
    pub fn book(&self) -> &Book {
        self.world.book.memory()
    }

    /// The ledger with all of its past.
    pub fn books(&self) -> &PagedBook {
        &self.world.book
    }

    /// Puts books read from the disk in the place of the office's own.
    pub(crate) fn take_books(&mut self, books: PagedBook) {
        self.world.book = books;
    }

    /// The same, to move their history along.
    pub(crate) fn books_mut(&mut self) -> &mut PagedBook {
        &mut self.world.book
    }

    /// Moves the clock and lets the book lapse whatever has passed its
    /// deadline. A host calls this with wall time before every request, so
    /// an abandoned reservation cannot hold a client's cash for ever.
    pub fn advance(&mut self, now: u64) {
        self.set_time(now);
        if now > self.book().clock() {
            self.execute(Command::Expire { now })
                .expect("what lapses was open, and what is open is in memory");
            let book = self.world.book.memory();
            for open in self.reserved.values_mut() {
                open.retain(|_, w| w.held.is_open(book));
            }
        }
    }

    /// The pin over the tool definitions.
    pub fn pin(&self) -> Digest {
        self.pin
    }

    /// The tools this session's capability unlocks.
    pub fn tools(&self) -> Vec<Tool> {
        Tool::ALL
            .into_iter()
            .filter(|t| self.session.grant.allows(*t))
            .collect()
    }

    /// Every command the gateway applied to the book since the last call, in
    /// order. A durable deployment writes these to its journal; the simulator
    /// replays them to check that the journal would rebuild the same book.
    pub fn drain_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.journal)
    }

    /// Applies and records a command of the human side of the house:
    /// expiries, opening balances, statements arriving.
    ///
    /// # Errors
    ///
    /// If the command needs a part of history that cannot be read. Nothing
    /// has then changed.
    pub fn execute(&mut self, command: Command) -> Result<laicai_book::Reply, StoreError> {
        let reply = self.world.book.execute(&command)?;
        self.position = self.position.map(|at| at.then(&command));
        self.journal.push(command);
        Ok(reply)
    }

    /// Runs one tool call end to end and returns the result with its receipt,
    /// or a refusal, which is logged as well.
    pub fn call(&mut self, tool: Tool, args: &Value) -> Result<Value, Refusal> {
        let told = self.tell(tool, args)?;
        let mut receipts = self.unstored();
        let receipt = receipts.by_place.remove(&told.place);
        let receipt = receipt.expect("the notary signed for every answer that was logged");
        Ok(object([
            ("data", told.data),
            ("receipt", receipt_json(&receipt, &receipts.notary)),
        ]))
    }

    /// [`Self::call`], with the receipt still owed.
    pub(crate) fn tell(&mut self, tool: Tool, args: &Value) -> Result<Told, Refusal> {
        self.flow = Some(self.log.len());
        let outcome = self.answer(tool, args);
        match &outcome {
            Ok(told) => self.owe(told.key, told.said, told.place),
            Err(refusal) => self.record_refusal(tool, args, &refusal.0),
        }
        self.flow = None;
        outcome
    }

    /// The session being served.
    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    /// The grant of the session being served.
    pub(crate) fn grant(&self) -> &Grant {
        &self.session.grant
    }

    /// Takes the host's word on the grant being served.
    pub(crate) fn judge(&mut self, standing: Standing) {
        self.session.standing = standing;
    }

    /// Whether the session being served may ask for anything at all.
    pub(crate) fn stands(&self) -> bool {
        self.session.standing == Standing::Good && self.now <= self.session.grant.not_after
    }

    /// Puts on the record that a person came with a grant that no longer
    /// opens the review queue.
    pub(crate) fn turn_away(&mut self, grant: &Grant, reason: &str) {
        let event = json!({
            "event": "refused", "agent": grant.agent, "cell": grant.cell.0,
            "tool": "review", "question": "", "reason": reason, "at": self.now,
        });
        self.record(grant.cell, b"refused", event);
    }

    /// Answers one call, and logs that.
    fn answer(&mut self, tool: Tool, args: &Value) -> Result<Told, Refusal> {
        if self.now > self.session.grant.not_after {
            return Err(Refusal("this session's capability has expired".into()));
        }
        match self.session.standing {
            Standing::Good => {}
            Standing::Revoked => {
                return Err(Refusal("this session's capability was revoked".into()));
            }
            Standing::Unknown => {
                return Err(Refusal(
                    "whether this session's capability was revoked cannot be read".into(),
                ));
            }
        }
        if !self.session.grant.allows(tool) {
            return Err(Refusal(format!(
                "this session is not granted `{}`",
                tool.name()
            )));
        }
        // A plan is not an action, and neither is an overview. Their parts
        // are, and each comes back through here to be asked about.
        if let Some(action) = action(tool) {
            let verdict = self.policy.decide(
                &self.session.agent,
                action,
                self.session.grant.cell,
                &laicai_flow::Circumstances::default(),
            );
            if !verdict.allowed {
                return Err(Refusal(format!("policy: {}", verdict.because.join("; "))));
            }
        }
        // The question is part of the receipt's key, so it must have exactly
        // one spelling.
        let question = canon::to_string(args)
            .map_err(|_| Refusal("arguments must be canonical JSON: no floats".into()))?;
        let mut data = match tool {
            Tool::Nav => self.nav(args)?,
            Tool::Exposure => self.exposure(args)?,
            Tool::Transactions => self.transactions(args)?,
            Tool::ProposeBooking => self.propose(args)?,
            Tool::VerifyClaims => self.verify_claims(args)?,
            Tool::Breakdown => self.breakdown(args)?,
            Tool::Performance => self.performance(args)?,
            Tool::CheckTrade => self.check_trade(args)?,
            Tool::Calculate => self.calculate(args)?,
            Tool::ReadDocument => self.read_document(args)?,
            Tool::RunPlan => self.run_plan(args)?,
            Tool::Custody => self.custody(args)?,
            Tool::Reconcile => self.reconcile(args)?,
            Tool::PrivateAssets => self.private_assets()?,
            Tool::Overview => self.overview()?,
            Tool::WhatIf => self.what_if(args)?,
        };
        guard::minimise(&mut data, tools::allowed_fields(tool));
        let payload = canon::to_string(&data)
            .map_err(|_| Refusal("internal: non-canonical answer".into()))?;
        if !self.scrubber.clean(&payload) {
            return Err(Refusal(
                "answer withheld: it contained a value marked sensitive".into(),
            ));
        }
        names_in(&data, false, &mut self.session.names);
        let (place, key, said) = self.enter(tool, &question, payload.as_bytes());
        Ok(Told {
            data,
            text: payload,
            place,
            key,
            said,
        })
    }

    fn verify_claims(&mut self, args: &Value) -> Result<Value, Refusal> {
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| Refusal("`text` is required".into()))?;
        if text.len() > MAX_CLAIM_TEXT {
            return Err(Refusal(format!(
                "`text` is limited to {MAX_CLAIM_TEXT} bytes; check a long document in parts"
            )));
        }
        let served = &self.session.facts;
        let facts = served.all();
        let names: Vec<&str> = self.session.names.iter().map(String::as_str).collect();
        let findings = claims::check_draft(text, &facts, &names);
        let unsupported: Vec<Value> = findings
            .iter()
            .filter(|f| f.backed_by.is_none())
            .map(|f| json!({ "text": &text[f.span.clone()], "at": f.span.start }))
            .collect();
        // A date nobody served is not a wrong date: letters carry their
        // own. It is listed apart, for a person to glance at.
        let dates: Vec<Value> = claims::letter_dates(text)
            .into_iter()
            .filter(|(_, date)| !self.session.dates.contains(date))
            .map(|(span, _)| json!({ "text": &text[span.clone()], "at": span.start }))
            .collect();
        // Nor is a figure beside another day than its own always wrong.
        let elsewhere =
            claims::out_of_place(text, &facts, &names, |fact, said| served.fits(*fact, said));
        let elsewhere: Vec<Value> = elsewhere
            .into_iter()
            .map(|(span, fact)| {
                let mut whens: Vec<String> = served.whens(fact).map(|w| w.to_string()).collect();
                let more = whens.len().saturating_sub(MAX_SERVED_FOR);
                let whens = whens.split_off(more);
                let mut one =
                    json!({ "text": &text[span.clone()], "at": span.start, "served_for": whens });
                if more > 0 {
                    one["and_earlier"] = more.into();
                }
                one
            })
            .collect();
        Ok(json!({
            "checked": findings.len(), "unsupported": unsupported, "dates_not_served": dates,
            "for_another_day": elsewhere,
        }))
    }
}

/// How much of a refusal's reason the log keeps, in characters.
const MAX_REASON: usize = 240;

/// How much of a refused question the log keeps, in characters. The
/// question behind an answer is kept whole.
const MAX_QUESTION: usize = 2_000;

/// How many proposals may wait for review at once. Each one holds money.
pub const MAX_OPEN: usize = 64;

/// How many of the times a figure was served for `verify_claims` names. A sum
/// that never changes was served for every day there is.
const MAX_SERVED_FOR: usize = 5;

/// The longest draft `verify_claims` reads in one call, as its schema says.
const MAX_CLAIM_TEXT: usize = 20_000;
