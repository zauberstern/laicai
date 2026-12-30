//! One agent's session with the books of one client.
//!
//! Every tool call takes the same road: the capability must name the tool,
//! the policy must allow it, the tool runs against the book, and its answer
//! is minimised, scrubbed, written to the log and handed back with a receipt.
//! There is no second road. The order matters and is tested: a call the
//! policy refuses never touches the book, and an answer the scrubber refuses
//! never reaches the log or the agent.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::VerifyingKey;
use laicai_book::store::StoreError;
use laicai_book::{Book, Command, Mark, PagedBook, PendingState, Position, Transfer, code};
use laicai_core::{
    CellId, Currency, Digest, Domain, InstrumentId, Money, Ppb, Rounding, TransferId, Units, canon,
};
use laicai_flow::{Action, Actor, Grant, Handle, Policy, Tool, Vault};
use laicai_gate::{
    self as gate, Doubt, Event, Finding, Proposal, Reserved, Route, Second, Security, chart,
};
use laicai_lens::{ChangeSet, CostModel, Exposures, Graph, Strategy};
use laicai_seal::archive::{self, AuditError, Frame, Stretch, Written};
use laicai_seal::claims::{self, Fact};
use laicai_seal::{Log, Notary, Receipt};
use serde_json::{Value, json};

use crate::guard::{self, Scrubber};
use crate::reply::Receipts;
use crate::rpc::{Standing, object};
use crate::tools;
use crate::world::World;

mod analysis;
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
    facts: BTreeSet<Fact>,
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
            facts: BTreeSet::new(),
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

/// Answers to one question that were logged since the last head.
struct Owed {
    /// The hash of what was said, each time the same.
    said: Digest,
    places: Vec<u64>,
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
    vault: Vault,
    memos: BTreeMap<TransferId, Handle>,
    /// Handles of notices, by client and place in the client's file.
    filed: BTreeMap<(CellId, usize), Handle>,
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
    /// Every agent another vendor's server has ever told something, by
    /// name: neither a new token, another client nor a restart makes it
    /// forget.
    told_outside: BTreeSet<String>,
    /// What went to other vendors' servers in the last day.
    sent: outside::Sent,
    now: u64,
    pin: Digest,
    journal: Vec<Command>,
    /// Where the journal stands with every command applied, if the log is
    /// to vouch for it, and where the log last said it stood.
    position: Option<Position>,
    vouched: Option<Position>,
    /// The checkpoints of the books' history that the log named last,
    /// newest first.
    histories: [Option<Digest>; 2],
}

/// What the entries that hold the journal's position are about. It is one
/// question with a latest answer, so they share a key, and the freshness
/// map stays as small as the questions asked. No client is numbered zero,
/// so no answer has this key.
fn books_key() -> Digest {
    Domain::Receipt.hash_parts(&[&0u32.to_le_bytes(), b"books"])
}

/// How many entries the log takes before it records its own digest again. A
/// restart checks the signatures of about this many; at some fifteen
/// millionths of a second each, that is not noticed.
const SUM_EVERY: u64 = 2048;

/// What an exposure means does not change while a server runs. What funds
/// hold does, and is handed to the view as the change it is.
const LOOK_THROUGH: Digest = Digest::ZERO;

/// The last journal position an archive records. Audit the archive first:
/// this reads what it says and does not ask who said it.
pub fn last_position(archive: &[u8]) -> Option<Position> {
    position_of(&serde_json::from_slice(books_events(archive).last()?).ok()?)
}

fn books_events(archive: &[u8]) -> impl Iterator<Item = &[u8]> {
    let books = books_key();
    archive::frames(archive)
        .flatten()
        .filter_map(move |(_, frame)| match frame {
            Frame::Entry { key, payload } if key == books => Some(payload),
            _ => None,
        })
}

/// The digest of the log so far, where one of its entries records it.
fn stretch_of(payload: &[u8]) -> Option<Stretch> {
    memchr::memmem::find(payload, br#""log":"#)?;
    let event: Value = serde_json::from_slice(payload).ok()?;
    Some(Stretch {
        bytes: event["log"]["bytes"].as_u64()?,
        digest: digest_of(event["log"]["digest"].as_str()?)?,
    })
}

fn position_of(event: &Value) -> Option<Position> {
    Some(Position {
        commands: event["commands"].as_u64()?,
        chain: digest_of(event["chain"].as_str()?)?,
    })
}

fn digest_of(hex: &str) -> Option<Digest> {
    let bytes = laicai_core::hex::decode(hex)?;
    Some(Digest(bytes.try_into().ok()?))
}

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

/// What became of a person's decision.
enum Settled {
    Posted,
    Declined,
    /// It takes two people, and this was the first.
    FirstOfTwo,
    /// Nothing happened: there is something the approver did not look at.
    LookFirst,
}

/// The kind of log entry a decision leaves, and how it names a first
/// approval of two.
const DECISION: &[u8] = b"decision";
const FIRST_OF_TWO: &str = "first_of_two";

/// What a person hears who approves a payment that completes something, or
/// may, and does not say that they looked.
const LOOK_FIRST: &str = "not allowed: look at `completes` in the list of what waits, which is what this payment would complete or repeat among the client's own as they are now, then approve it as reviewed";

/// A reservation, and what its reviewer is shown.
struct Waiting {
    held: Held,
    brief: Value,
    /// Who approved it first, where it takes two.
    first: Option<First>,
    /// Who approved it without looking at what it completes, and was asked
    /// to look first.
    unread: Vec<String>,
    /// What it completes, as last listed for each person, by their name. The
    /// agent can change that with another proposal, after they looked and
    /// before they decide.
    shown: BTreeMap<String, Option<Value>>,
}

/// The first approval of a payment that takes two.
#[derive(Clone, Debug)]
struct First {
    by: String,
    /// What it completed when they approved it. Had they seen something
    /// else, they might not have.
    saw: Option<Value>,
}

impl Waiting {
    /// Nobody has seen or decided anything yet.
    fn new(held: Held, brief: Value) -> Waiting {
        Waiting {
            held,
            brief,
            first: None,
            unread: Vec::new(),
            shown: BTreeMap::new(),
        }
    }

    /// The first approval, if it still counts for a payment that by now
    /// completes `completes`. It was of what that person was shown. If it is
    /// something else since, whoever approves next is the first to know.
    fn approved_first(&self, completes: Option<&Value>) -> Option<&First> {
        (self.first.as_ref()).filter(|first| completes.is_none() || first.saw.as_ref() == completes)
    }
}

enum Held {
    /// A proposal, which a person may post or decline.
    Known(Box<Reserved>),
    /// Money the book holds for a proposal the log cannot account for. It
    /// can be let go and nothing else.
    Unexplained(Vec<Transfer>),
}

impl Held {
    fn is_open(&self, book: &Book) -> bool {
        match self {
            Held::Known(reserved) => reserved.is_open(book),
            Held::Unexplained(legs) => legs
                .iter()
                .any(|leg| book.pending_state(leg.id) == Some(PendingState::Open)),
        }
    }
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
        // No client's name or account number leaves in anyone's answer,
        // their own session's included. Counterparties are not on the
        // list: a payer chooses what they are called, and one called `EUR`
        // would have every answer withheld. They leave as pseudonyms.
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
            vault: Vault::default(),
            memos: BTreeMap::new(),
            filed: BTreeMap::new(),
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
            asked: BTreeMap::new(),
            proposed_from: BTreeMap::new(),
            logged_files: BTreeSet::new(),
            unfit: None,
            told_outside: BTreeSet::new(),
            sent: outside::Sent::default(),
            now: 0,
            pin,
            journal: Vec::new(),
            position: None,
            vouched: None,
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

    /// The ledger, for the human side of the house: every account and every
    /// open reservation, and as much of the past as is in memory. That is
    /// all of it unless history is kept on the disk; see
    /// [`Gateway::books`].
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

    /// Hands over the archive bytes written since the last call, for a host
    /// that stores them as it goes.
    ///
    /// They end in a signed head: what is not signed yet is signed for now,
    /// all of it at once.
    pub fn take_archive(&mut self) -> Vec<u8> {
        self.sign();
        self.sum_up();
        self.hashed = 0;
        std::mem::take(&mut self.archive)
    }

    /// Continues the log of an earlier session from its archive, so one
    /// deployment keeps one history however often it restarts. Call it
    /// before the first request; the archive must be this notary's and
    /// must check out in full. Do it before [`Gateway::resume_book`],
    /// which asks the log who proposed what is still waiting.
    ///
    /// Signatures the log has vouched for since are not checked again, as
    /// long as every byte is the one it was ([`Log::resume_vouched`]).
    ///
    /// # Errors
    ///
    /// Whatever the audit of the archive found.
    pub fn resume_log(&mut self, archive: &[u8]) -> Result<u64, AuditError> {
        let books = books_key();
        let (mut seen, mut summed) = (0, 0);
        let (entries, written) = self.log.resume_vouched(archive, |key, payload| {
            seen += 1;
            let found = (*key == books).then(|| stretch_of(payload)).flatten();
            if found.is_some() {
                summed = seen;
            }
            found
        })?;
        self.log.forget();
        (self.written, self.summed) = (written, summed);
        let mut last = None;
        for payload in books_events(archive) {
            last = Some(payload);
            let news = [&b"\"adopted\""[..], b"\"history\""];
            if !news
                .iter()
                .any(|word| memchr::memmem::find(payload, word).is_some())
            {
                continue;
            }
            let Ok(event) = serde_json::from_slice::<Value>(payload) else {
                continue;
            };
            if event["adopted"] == true {
                self.histories = [None; 2];
            }
            if let Some(named) = event["history"].as_str().and_then(digest_of) {
                self.histories = [Some(named), self.histories[0]];
            }
        }
        self.vouched = last
            .and_then(|payload| serde_json::from_slice(payload).ok())
            .and_then(|event| position_of(&event));
        self.recall(archive);
        Ok(entries)
    }

    /// The journal's position as the log last recorded it.
    pub fn vouched(&self) -> Option<Position> {
        self.vouched
    }

    /// From now on the log keeps the journal's position, starting from
    /// `position`. Goes on the record at once if it is news: the journal is
    /// new, `dropped` commands were taken off its end, or an operator chose
    /// it over what the log said.
    pub(crate) fn keep(&mut self, position: Position, dropped: usize, adopted: bool) {
        self.position = Some(position);
        let news = self.vouched != Some(position);
        let history = self.books().published();
        if news || dropped > 0 || !self.names(history) || self.sum_due() {
            self.record_position(position, dropped, adopted && news);
        }
    }

    /// Puts the journal's position on the record, if commands were applied
    /// since it last was, and now and then the log's own digest. A host
    /// calls this last before it takes the archive
    /// and the commands of one flush, and stores the commands first: the
    /// signed position then says that every one of them was on the disk.
    ///
    /// Does nothing for a deployment that does not keep both files.
    pub fn vouch(&mut self) {
        if let Some(position) = self.position
            && (self.vouched != Some(position)
                || !self.names(self.books().unpublished())
                || self.sum_due())
        {
            self.record_position(position, 0, false);
        }
    }

    /// Whether the log names this checkpoint of the books' history as one of
    /// the last two, or there is none to name. The last may have been
    /// written down and, for a crash, never have come to count; then the one
    /// before it still does.
    pub(crate) fn names(&self, checkpoint: Option<Digest>) -> bool {
        checkpoint.is_none() || self.histories.contains(&checkpoint)
    }

    /// Moves the books' history towards the disk, if that is where it is
    /// kept. A host calls this after it has stored a flush, with the place
    /// its journal has got to.
    ///
    /// A checkpoint counts from when the log that names it is on the disk,
    /// so it is written after one flush, named in the next, and put in its
    /// place after that. Without a log it counts at once.
    ///
    /// # Errors
    ///
    /// If the disk fails. The host should stop.
    pub fn settle(&mut self, mark: Mark) -> Result<(), StoreError> {
        let logged = self.position.is_some();
        if logged && self.names(self.books().unpublished()) {
            self.world.book.publish()?;
        }
        self.world.book.settle(mark)?;
        if !logged {
            self.world.book.publish()?;
        }
        Ok(())
    }

    /// Whether the log has grown enough since it last recorded its digest.
    fn sum_due(&self) -> bool {
        self.log.len() - self.summed >= SUM_EVERY
    }

    /// The digest of the whole log up to here.
    fn sum_up(&mut self) -> Stretch {
        self.written.add(&self.archive[self.hashed..]);
        self.hashed = self.archive.len();
        self.written.so_far()
    }

    fn record_position(&mut self, position: Position, dropped: usize, adopted: bool) {
        let mut event = json!({
            "event": "books", "commands": position.commands, "chain": position.chain.to_hex(),
            "at": self.now,
        });
        if dropped > 0 {
            event["dropped"] = json!(dropped);
        }
        if adopted {
            event["adopted"] = json!(true);
            // What it named before was the history of other books.
            self.histories = [None; 2];
        }
        let books = self.books();
        let history = books.unpublished().or(books.published());
        if let Some(checkpoint) = history.filter(|_| !self.names(history)) {
            event["history"] = json!(checkpoint.to_hex());
            self.histories = [history, self.histories[0]];
        }
        if self.sum_due() {
            // A restart takes the log's word only for what ends in a head.
            self.sign();
            let so_far = self.sum_up();
            event["log"] = json!({ "bytes": so_far.bytes, "digest": so_far.digest.to_hex() });
            self.summed = self.log.len();
        }
        self.write_down(books_key(), &event);
        self.vouched = Some(position);
    }

    /// The archive auditors replay. As with [`Self::take_archive`], what is
    /// not signed yet is signed for first.
    pub fn archive(&mut self) -> &[u8] {
        self.sign();
        &self.archive
    }

    /// Signs for every answer logged since this was last called, has `store`
    /// put what the gateway wrote where it is to be kept, and gives the
    /// receipts once it has. Without them no answer can be read, so none
    /// goes out before its record is kept.
    ///
    /// # Errors
    ///
    /// Whatever `store` reports. The answers are then lost with it.
    pub fn receipts(
        &mut self,
        store: impl FnOnce(&mut Gateway) -> std::io::Result<()>,
    ) -> std::io::Result<Receipts> {
        self.sign();
        store(self)?;
        Ok(self.unstored())
    }

    /// [`Self::receipts`] for a caller of the gateway itself, who stores the
    /// record by themselves.
    pub(crate) fn unstored(&mut self) -> Receipts {
        self.sign();
        Receipts {
            by_place: std::mem::take(&mut self.made),
            notary: self.log.public(),
        }
    }

    /// Signs a head over every entry that has none, and makes the receipts
    /// owed against it. An entry can only be proven to be the latest while
    /// it is, so this comes before a second, different answer to a question.
    fn sign(&mut self) {
        if !std::mem::take(&mut self.unsigned) {
            return;
        }
        archive::write_head(&mut self.archive, &self.log.sign(self.now));
        for owed in std::mem::take(&mut self.owed).into_values() {
            let latest = owed.places.last().expect("something was logged");
            let receipt = self.log.receipt(*latest);
            let receipt = receipt.expect("it is the latest, and was just signed");
            for place in owed.places {
                self.made.insert(place, receipt.clone());
            }
        }
        self.log.forget();
    }

    /// The notary's public key.
    pub fn notary(&self) -> VerifyingKey {
        self.log.public()
    }

    /// The pin over the tool definitions.
    pub fn pin(&self) -> Digest {
        self.pin
    }

    /// The reservations of this session's cell that wait for a person.
    pub fn reserved(&self) -> Vec<u64> {
        self.reserved
            .get(&self.session.grant.cell)
            .map(|open| open.keys().copied().collect())
            .unwrap_or_default()
    }

    /// What waits for a person in `cell`, as a reviewer should see it:
    /// who proposed what, where the gate sent it and why. Nobody has been
    /// shown it by that; [`Gateway::show`] is for a person.
    pub fn waiting(&self, cell: CellId) -> Vec<Value> {
        self.briefs(cell).into_iter().map(|(_, b, _)| b).collect()
    }

    /// The same for the person named `to`, whose approval then counts for
    /// what they were shown.
    pub fn show(&mut self, cell: CellId, to: &str) -> Vec<Value> {
        let briefs = self.briefs(cell);
        let mut shown = Vec::with_capacity(briefs.len());
        for (id, brief, completes) in briefs {
            let open = self.reserved.get_mut(&cell);
            if let Some(waiting) = open.and_then(|open| open.get_mut(&id)) {
                waiting.shown.insert(to.to_owned(), completes);
            }
            shown.push(brief);
        }
        shown
    }

    /// Each reservation of `cell` with its brief and what it completes.
    fn briefs(&self, cell: CellId) -> Vec<(u64, Value, Option<Value>)> {
        let mut past = self.past(cell, shape::READ);
        let open = self.reserved.get(&cell).into_iter().flatten();
        open.map(|(id, w)| {
            let found = self.found(cell, w, &mut past);
            let mut brief = w.brief.clone();
            if let Some(first) = w.approved_first(found.completes.as_ref()) {
                brief["first_approval_by"] = json!(first.by);
            }
            found.add_to(&mut brief);
            (*id, brief, found.completes)
        })
        .collect()
    }

    /// The tools this session's capability unlocks.
    pub fn tools(&self) -> Vec<Tool> {
        Tool::ALL
            .into_iter()
            .filter(|t| self.session.grant.allows(*t))
            .collect()
    }

    /// A human approves (or, with `post = false`, declines) a reservation
    /// in this session's cell.
    pub fn decide(
        &mut self,
        id: u64,
        approver: &Actor,
        reviewed: bool,
        post: bool,
    ) -> Result<(), Refusal> {
        self.decide_in(self.session.grant.cell, id, approver, reviewed, post)
    }

    /// A human approves or declines reservation `id` of `cell`. Whatever
    /// comes of it goes on the signed record with the approver's name: a
    /// booking posted, one declined, and an approval the policy denied.
    pub fn decide_in(
        &mut self,
        cell: CellId,
        id: u64,
        approver: &Actor,
        reviewed: bool,
        post: bool,
    ) -> Result<(), Refusal> {
        let waiting = self.reserved.get(&cell).and_then(|open| open.get(&id));
        let found = waiting.map(|w| self.found(cell, w, &mut self.past(cell, shape::READ)));
        let found = found.unwrap_or_default();
        let unread = waiting.map(|w| w.unread.clone()).unwrap_or_default();
        let (Actor::Human { id: by, .. } | Actor::Agent { id: by, .. }) = approver;
        let seen = waiting.is_some_and(|w| w.shown.get(by) == Some(&found.completes));
        let look = found.completes.is_some() && !(reviewed && seen);
        let outcome = self.resolve(
            cell,
            id,
            approver,
            (reviewed, look),
            found.completes.as_ref(),
            post,
        );
        // An entry of its own would tell the agent, who sees the log grow,
        // that there was something to look at. The next one has it.
        if matches!(outcome, Ok(Settled::LookFirst)) {
            let open = self.reserved.get_mut(&cell);
            if let Some(waiting) = open.and_then(|open| open.get_mut(&id))
                && !waiting.unread.contains(by)
            {
                waiting.unread.push(by.clone());
            }
            return Err(Refusal(LOOK_FIRST.into()));
        }
        let mut event = json!({
            "event": "decision", "cell": cell.0, "reservation": id, "by": by, "reviewed": reviewed, "at": self.now,
            "decision": match &outcome {
                Err(_) | Ok(Settled::LookFirst) => "denied",
                Ok(Settled::Posted) => "posted",
                Ok(Settled::Declined) => "declined",
                Ok(Settled::FirstOfTwo) => FIRST_OF_TWO,
            },
        });
        if let Err(refusal) = &outcome {
            event["reason"] = json!(refusal.0.chars().take(MAX_REASON).collect::<String>());
        }
        // What the reviewer was shown is on the record, and so is what they
        // never listed, as that. An agent holds the
        // hashes of entries beside its own and could try what it guesses
        // against them, so there is something in here nobody can guess.
        found.add_to(&mut event);
        if !seen && let Some(completes) = event.as_object_mut().and_then(|e| e.remove("completes"))
        {
            event["completes_not_shown"] = completes;
        }
        if !unread.is_empty() {
            event["approved_unread_by"] = json!(unread);
        }
        event["salt"] = json!(guard::salt(&self.pseudonyms, cell, self.log.len()));
        self.record(cell, DECISION, &event);
        outcome.map(|_| ())
    }

    /// Whether reservation `id` of `cell` has one person's approval and
    /// waits for another's.
    pub fn awaits_second(&self, cell: CellId, id: u64) -> bool {
        self.reserved
            .get(&cell)
            .and_then(|open| open.get(&id))
            .is_some_and(|w| w.first.is_some() && w.held.is_open(self.book()))
    }

    fn resolve(
        &mut self,
        cell: CellId,
        id: u64,
        approver: &Actor,
        (reviewed, look): (bool, bool),
        completes: Option<&Value>,
        post: bool,
    ) -> Result<Settled, Refusal> {
        let waiting = self
            .reserved
            .get(&cell)
            .and_then(|open| open.get(&id))
            .ok_or_else(|| Refusal(format!("no reservation {id}")))?;
        let now = self.book().clock();
        let (Actor::Human { id: by, .. } | Actor::Agent { id: by, .. }) = approver;
        let command = match (&waiting.held, post) {
            (Held::Known(reserved), true) => {
                let command = gate::approve(&self.policy, reserved, approver, reviewed, now)
                    .map_err(|d| Refusal(format!("not allowed: {}", d.because.join("; "))))?;
                if look {
                    return Ok(Settled::LookFirst);
                }
                // Where it takes two, the first approval books nothing
                // and the second has to be someone else's.
                if let Some(why) = waiting.brief["second_person"].as_str() {
                    match waiting.approved_first(completes) {
                        Some(first) if same_person(&first.by, by) => {
                            return Err(Refusal(format!(
                                "not allowed: {why}, so a second person has to approve, and you were the first"
                            )));
                        }
                        Some(_) => {}
                        // An approval of what the book no longer
                        // holds would be an approval of nothing.
                        None if !reserved.is_open(self.book()) => {
                            return Err(Refusal(format!(
                                "reservation {id} has lapsed; it can only be declined"
                            )));
                        }
                        None => {
                            let first = First {
                                by: by.clone(),
                                saw: completes.cloned(),
                            };
                            if let Some(waiting) = self
                                .reserved
                                .get_mut(&cell)
                                .and_then(|open| open.get_mut(&id))
                            {
                                waiting.first = Some(first);
                            }
                            return Ok(Settled::FirstOfTwo);
                        }
                    }
                }
                command
            }
            (Held::Known(reserved), false) => reserved.decline(now),
            (Held::Unexplained(_), true) => {
                return Err(Refusal(
                    "the log does not say who proposed this or why; it can only be declined".into(),
                ));
            }
            (Held::Unexplained(legs), false) => gate::release(legs, now),
        };
        let reply = self.execute(command).map_err(unreadable)?;
        if !reply.transfer_errors.is_empty() {
            return Err(Refusal(format!(
                "the book refused: {:?}",
                reply.transfer_errors
            )));
        }
        self.reserved.entry(cell).or_default().remove(&id);
        Ok(if post {
            Settled::Posted
        } else {
            Settled::Declined
        })
    }

    /// Every command the gateway applied to the book since the last call, in
    /// order. A durable deployment writes these to its journal; the simulator
    /// replays them to check that the journal would rebuild the same book.
    pub fn drain_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.journal)
    }

    /// Applies a command on the human side of the house (expiries, opening
    /// balances, statements arriving), recording it like any other.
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

    /// Runs one tool call end to end and returns the structured result with
    /// its receipt, or a refusal. A refusal is written to the log as well:
    /// what an agent was denied is as much a part of the record as what it
    /// was told.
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
        let outcome = self.answer(tool, args);
        match &outcome {
            Ok(told) => self.owe(told.key, told.said, told.place),
            Err(refusal) => self.record_refusal(tool, args, &refusal.0),
        }
        outcome
    }

    /// Notes that whoever asked is owed a receipt for the entry at `place`.
    /// If one like it is owed already, it was noted when it was logged.
    fn owe(&mut self, key: Digest, said: Digest, place: u64) {
        self.owed.entry(key).or_insert_with(|| Owed {
            said,
            places: vec![place],
        });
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
        self.record(grant.cell, b"refused", &event);
    }

    fn record_refusal(&mut self, tool: Tool, args: &Value, reason: &str) {
        // Reasons can quote what the agent sent; keep the record bounded.
        let reason: String = reason.chars().take(MAX_REASON).collect();
        let question: String = canon::foreign(args).chars().take(MAX_QUESTION).collect();
        let event = json!({
            "event": "refused", "agent": self.session.grant.agent,
            "cell": self.session.grant.cell.0, "tool": tool.name(),
            "question": question, "reason": reason, "at": self.now,
        });
        self.record(self.session.grant.cell, b"refused", &event);
    }

    /// Writes something that happened, as opposed to something that was
    /// asked, to the log.
    fn record(&mut self, cell: CellId, kind: &[u8], event: &Value) {
        // Each event is its own question, so none supersedes another: its
        // place in the log is part of its key, and that never repeats, not
        // even across restarts.
        let key = Domain::Receipt.hash_parts(&[
            &cell.0.to_le_bytes(),
            kind,
            &self.log.len().to_le_bytes(),
        ]);
        self.write_down(key, event);
    }

    fn write_down(&mut self, key: Digest, event: &Value) {
        let payload = canon::to_string(event).unwrap_or_default();
        self.append(key, payload.as_bytes());
    }

    fn append(&mut self, key: Digest, payload: &[u8]) -> u64 {
        self.unsigned = true;
        archive::write_entry(&mut self.archive, &key, payload);
        self.log.append(key, payload)
    }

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
        };
        guard::minimise(&mut data, &tools::allowed_fields(tool));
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

    /// Logs an answer and, just before it, who asked what: the receipt's
    /// key commits to the question, but nobody can read a hash. Returns the
    /// place of the answer, its key and the hash of what it says.
    fn enter(&mut self, tool: Tool, args: &str, payload: &[u8]) -> (u64, Digest, Digest) {
        let key = question_key(self.session.grant.cell, tool, args);
        let said = laicai_seal::log::leaf(&key, payload);
        if self.owed.get(&key).is_some_and(|owed| owed.said != said) {
            self.sign();
        }
        let asked = json!({
            "event": "asked", "agent": self.session.grant.agent,
            "cell": self.session.grant.cell.0, "tool": tool.name(),
            "question": args, "at": self.now,
        });
        self.record(self.session.grant.cell, b"asked", &asked);
        let place = self.append(key, payload);
        // Said again, it is the later one that can be proven the latest.
        if let Some(owed) = self.owed.get_mut(&key) {
            owed.places.push(place);
        }
        (place, key, said)
    }

    fn base(&self) -> Currency {
        self.world
            .clients
            .get(&self.session.grant.cell)
            .map_or(Currency::EUR, |c| c.base)
    }

    /// `m` in this session's reporting currency. A currency with no rate on
    /// file is a refusal: a position silently valued at zero is a wrong
    /// figure with a receipt.
    fn in_base(&self, m: Money, of: &str) -> Result<Money, Refusal> {
        in_currency(&self.world, self.base(), m, of)
    }

    /// What `units` of a security called `name` are worth at `price`, in
    /// this session's reporting currency.
    fn valued(&self, name: &str, units: i128, price: Money) -> Result<Money, Refusal> {
        valued_in(&self.world, self.base(), name, units, price)
    }

    fn holdings(&self) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
        self.holdings_of(self.session.grant.cell)
    }

    /// What `cell` holds: instrument, units, and value in this session's
    /// reporting currency.
    fn holdings_of(&self, cell: CellId) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
        holdings_in(&self.world, cell, self.base())
    }

    /// Cash in every currency the client holds, not only the one they
    /// report in, as the book has it now.
    fn cash_now(&self) -> Result<i128, Refusal> {
        let mut cash = 0;
        for account in self
            .book()
            .accounts_between(chart::of(self.session.grant.cell))
        {
            // Nothing in a currency needs no rate to be worth nothing.
            if account.code != code::CASH || account.credit_balance() == 0 {
                continue;
            }
            let Some(currency) = account.ledger.as_currency() else {
                continue;
            };
            let held = Money::from_minor(account.credit_balance(), currency);
            cash += self.in_base(held, &format!("cash in {currency}"))?.minor();
        }
        Ok(cash)
    }

    fn nav(&mut self, args: &Value) -> Result<Value, Refusal> {
        let (top, skip) = page(args, 25)?;
        let base = self.base();
        // Either what the book and the prices say now, or what they say
        // of the close of one day.
        let on = match args.get("on") {
            None | Some(Value::Null) => None,
            Some(day) => Some(
                day.as_str()
                    .and_then(parse_date)
                    .ok_or_else(|| Refusal("`on` must be a date, yyyy-mm-dd".into()))?,
            ),
        };
        let (cash, mut held, oldest_price) = match on {
            None => (self.cash_now()?, self.holdings()?, None),
            Some(day) => {
                let moves = self.moves(self.session.grant.cell)?;
                let worth = self.worth(&moves, day)?;
                (worth.cash, worth.held, worth.oldest_price)
            }
        };
        // The largest first, so that a short answer is the part that
        // matters, and in the same order every time it is asked.
        held.sort_by_key(|(id, _, value)| (core::cmp::Reverse(value.minor().abs()), *id));
        let holdings: i128 = held.iter().map(|(_, _, value)| value.minor()).sum();
        let count = held.len();
        let mut positions = Vec::new();
        for (id, units, value) in held.into_iter().skip(skip).take(top) {
            let inst = &self.world.instruments[&id];
            self.session
                .facts
                .extend([Fact::from(Units(units)), Fact::from(value)]);
            positions.push(json!({
                "isin": inst.isin, "name": inst.name,
                "units": Units(units).to_string(), "value": amount(value),
            }));
        }
        let figures = [cash, holdings, cash + holdings].map(|m| Money::from_minor(m, base));
        self.session.facts.extend(figures.map(Fact::from));
        self.session
            .facts
            .extend(i64::try_from(count).map(Fact::from));
        let mut out = json!({
            "nav": amount(figures[2]), "cash": amount(figures[0]),
            "holdings": amount(figures[1]), "currency": base.code(),
            "held": count, "positions": positions, "as_of": self.book().clock(),
        });
        if let Some(day) = on {
            self.session.dates.insert(day);
            out["on"] = json!(date(day));
            if let Some(priced) = oldest_price {
                self.session.dates.insert(priced);
                out["oldest_price"] = json!(date(priced));
            }
        }
        Ok(out)
    }

    /// Names in `out` the funds that hold each other behind `held`, ring by
    /// ring, if there are any: what is said of them is a solution and not a
    /// sum, and a person who adds the filings up will not arrive at it.
    fn say_rings(&self, out: &mut Value, held: BTreeSet<InstrumentId>) {
        let held: Vec<InstrumentId> = held.into_iter().collect();
        let rings = self.world.graph.rings_behind(&held);
        if !rings.is_empty() {
            out["funds_holding_each_other"] = rings
                .iter()
                .map(|ring| json!(self.world.names(ring)))
                .collect();
        }
    }

    /// Brings every exposure kept forward to what funds hold now. `before`
    /// is what they held.
    fn compositions_changed(&mut self, before: &Graph) {
        if self.applied.is_empty() {
            return;
        }
        let change = ChangeSet {
            holdings: Vec::new(),
            graph: Some(self.world.graph.clone()),
            definition: LOOK_THROUGH,
        };
        self.exposures
            .refresh(before, &change, CostModel::default());
    }

    fn exposure(&mut self, args: &Value) -> Result<Value, Refusal> {
        let top = usize::try_from(arg_u64(args, "top")?.unwrap_or(10).clamp(1, 50)).unwrap_or(10);
        let limit = i64::try_from(arg_u64(args, "limit_percent")?.unwrap_or(10).clamp(1, 100))
            .unwrap_or(10);
        let cell = self.session.grant.cell;
        let now: BTreeMap<InstrumentId, i128> = self
            .holdings()?
            .into_iter()
            .map(|(i, _, v)| (i, v.minor()))
            .collect();
        let applied = self.applied.get(&cell).cloned().unwrap_or_default();
        let mut deltas = Vec::new();
        for id in now.keys().chain(applied.keys()).collect::<BTreeSet<_>>() {
            let d = now.get(id).copied().unwrap_or(0) - applied.get(id).copied().unwrap_or(0);
            if d != 0 {
                deltas.push((cell, *id, d));
            }
        }
        let change = ChangeSet {
            holdings: deltas,
            graph: None,
            definition: LOOK_THROUGH,
        };
        let refresh = self
            .exposures
            .refresh(&self.world.graph, &change, CostModel::default());
        let held = now.keys().copied().collect();
        self.applied.insert(cell, now);
        let base = self.base();
        let rows = self.exposures.top(cell, top + 1);
        // The whole is rounded once. Rounding each issuer and adding them
        // up drifts from it by the cents a fund's look-through splits.
        let total = laicai_lens::view::to_minor(
            self.exposures
                .cell(cell)
                .map_or(0, |m| m.values().copied().sum()),
        );
        let share = |v: i128| analysis::share(v, total);
        let unmapped = self
            .exposures
            .cell(cell)
            .and_then(|m| m.get(&laicai_core::IssuerId::UNMAPPED))
            .map_or(0, |v| laicai_lens::view::to_minor(*v));
        let mut issuers = Vec::new();
        for (issuer, v) in rows {
            if issuer == laicai_core::IssuerId::UNMAPPED {
                continue;
            }
            if issuers.len() == top {
                break;
            }
            let value = Money::from_minor(v, base);
            self.session
                .facts
                .extend([Fact::from(value), Fact::from(share(v))]);
            issuers.push(json!({
                "issuer": self.world.issuers.get(&issuer).cloned().unwrap_or_else(|| issuer.to_string()),
                "value": amount(value), "share_percent": percent(share(v)),
            }));
        }
        let breaches: Vec<Value> = self
            .exposures
            .concentration_breaches(cell, Ppb::percent(limit))
            .into_iter()
            .map(|(issuer, s)| {
                // One may stand further down than `top` reaches.
                self.session.facts.insert(Fact::from(s));
                json!({
                    "issuer": self.world.issuers.get(&issuer).cloned().unwrap_or_else(|| issuer.to_string()),
                    "share_percent": percent(s),
                })
            })
            .collect();
        let [total_money, unmapped] = [total, unmapped].map(|m| Money::from_minor(m, base));
        self.session.facts.extend([
            Fact::from(total_money),
            Fact::from(unmapped),
            Fact::from(Ppb::percent(limit)),
        ]);
        let mut out = json!({
            "total": amount(total_money), "currency": base.code(), "issuers": issuers,
            "breaches": breaches, "limit_percent": limit, "unmapped": amount(unmapped),
            "refresh": strategy_name(refresh.strategy),
        });
        self.say_rings(&mut out, held);
        Ok(out)
    }

    fn transactions(&mut self, args: &Value) -> Result<Value, Refusal> {
        let limit = arg_u64(args, "limit")?.unwrap_or(20).clamp(1, 200);
        let base = self.base();
        let cash = chart::cash_at(self.session.grant.cell, self.custodian(args)?, base);
        let mut out = Vec::new();
        let latest: Vec<_> = self
            .world
            .book
            .postings_of(cash)
            .take(usize::try_from(limit).unwrap_or(20))
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        for p in latest {
            let money = Money::from_minor(i128::try_from(p.amount).unwrap_or(i128::MAX), base);
            self.session.facts.insert(Fact::from(money));
            self.session.dates.insert(p.effective);
            let mut row = json!({
                "date": date(p.effective), "amount": amount(money), "currency": base.code(),
                "direction": if p.credit == cash { "in" } else { "out" },
            });
            if let Some(a) = self.world.annotations.get(&p.transfer) {
                let cell = self.session.grant.cell;
                if let Some(party) = &a.counterparty {
                    row["counterparty"] =
                        json!(guard::pseudonym(&self.pseudonyms, cell, "cp", party));
                }
                if let Some(memo) = &a.memo {
                    let handle = *self
                        .memos
                        .entry(p.transfer)
                        .or_insert_with(|| self.vault.hide(cell, memo.clone()));
                    row["memo"] = json!(handle.to_string());
                }
            }
            out.push(row);
        }
        let documents = self.documents(limit);
        Ok(json!({ "transactions": out, "documents": documents }))
    }

    /// The client's latest notices, each as a handle.
    fn documents(&mut self, limit: u64) -> Vec<Value> {
        let cell = self.session.grant.cell;
        let filed = self.world.documents.get(&cell).map_or(&[][..], |d| d);
        let mut latest: Vec<_> = filed.iter().enumerate().collect();
        latest.sort_by_key(|(place, document)| std::cmp::Reverse((document.date, *place)));
        latest.truncate(usize::try_from(limit).unwrap_or(20));
        latest
            .into_iter()
            .map(|(place, document)| {
                self.session.dates.insert(document.date);
                let handle = *self
                    .filed
                    .entry((cell, place))
                    .or_insert_with(|| self.vault.hide(cell, document.text.clone()));
                let mut row =
                    json!({ "date": date(document.date), "document": handle.to_string() });
                if let Some(bank) = document.custodian {
                    row["custodian"] = json!(bank.0);
                }
                row
            })
            .collect()
    }

    /// What the gate needs to know of the security `event` is about. It
    /// asks for no other.
    fn securities(&self, event: &Event) -> BTreeMap<InstrumentId, Security> {
        let known = |id| self.world.instruments.get(&id).map(|i| (id, i));
        let known = event.instrument().and_then(known);
        known
            .map(|(id, i)| {
                let security = Security {
                    currency: i.price.currency(),
                    withholding: i.withholding,
                };
                (id, security)
            })
            .into_iter()
            .collect()
    }

    fn propose(&mut self, args: &Value) -> Result<Value, Refusal> {
        let id = arg_u64(args, "id")?
            .filter(|id| *id != 0)
            .ok_or_else(|| Refusal("`id` is required and must not be zero".into()))?;
        if self.reserved().len() >= MAX_OPEN {
            return Err(Refusal(format!(
                "{MAX_OPEN} proposals are waiting for review; none can be added until some are decided"
            )));
        }
        if self.reserved().contains(&id) {
            return Err(Refusal(format!(
                "proposal {id} is already reserved; use a new id"
            )));
        }
        let reading = self.event(
            args.get("reading")
                .ok_or_else(|| Refusal("`reading` is required".into()))?,
        )?;
        let second_reading = args
            .get("second_reading")
            .map(|e| self.event(e))
            .transpose()?
            // It came in the same call from the same agent, whoever the
            // agent says it asked.
            .map(|event| Second {
                by: self.session.agent.clone(),
                event,
            });
        // What another vendor's server said is a stranger's text, and
        // nobody can tell which of the agent's thoughts it is behind.
        let mut steered = self.told_outside.contains(&self.session.grant.agent);
        steered |= self.sources(args)?;
        let mut doubts = Vec::new();
        let mut movement = None;
        if let Some(evidence) = args.get("evidence") {
            let grounding = self.ground(&args["reading"], evidence, self.custodian(args)?)?;
            if !grounding.contradicted.is_empty() {
                return Ok(json!({ "status": "refused", "findings": grounding.contradicted }));
            }
            doubts = grounding.doubts;
            movement = grounding.movement;
            steered = true;
        }
        let paid = self.where_paid(args)?;
        let proposal = Proposal {
            id,
            cell: self.session.grant.cell,
            at: self.custodian(args)?,
            by: self.session.agent.clone(),
            reading,
            second_reading,
            steered_by_untrusted: steered,
            doubts,
        };
        let securities = self.securities(&proposal.reading);
        match gate::check(self.book(), &securities, &self.config, proposal) {
            Err(refused) => {
                Ok(json!({ "status": "refused", "findings": describe(&refused.findings) }))
            }
            Ok(checked) => {
                let findings = describe(checked.findings());
                let legs = checked.transfers().len();
                let route = match checked.route() {
                    Route::Routine => "routine",
                    Route::Review => "review",
                };
                if let Some(refused) = self.open_for(&checked)? {
                    return Ok(refused);
                }
                let (command, reserved) = checked.reserve(self.book().clock());
                let reply = self.execute(command).map_err(unreadable)?;
                if !reply.transfer_errors.is_empty() {
                    let why: Vec<String> = reply
                        .transfer_errors
                        .iter()
                        .map(|(_, e)| format!("the book refused a leg: {e:?}"))
                        .collect();
                    return Ok(json!({ "status": "refused", "findings": why }));
                }
                let mut findings = findings;
                let mut brief = json!({
                    "reservation": id, "proposed_by": self.session.grant.agent, "route": route,
                    "legs": legs, "reading": args["reading"],
                    "shaped_by_untrusted_text": steered,
                });
                self.for_the_reviewers(id, &mut brief, &mut findings, movement, paid);
                brief["findings"] = json!(findings);
                self.log_proposal(id, &reserved, &brief);
                let held = Held::Known(Box::new(reserved));
                self.reserved
                    .entry(self.session.grant.cell)
                    .or_default()
                    .insert(id, Waiting::new(held, brief));
                Ok(
                    json!({ "status": "reserved", "route": route, "findings": findings, "legs": legs, "reservation": id }),
                )
            }
        }
    }

    /// Adds to `brief` what the evidence showed that a reviewer has to
    /// know: that a bank reported the movement, or why it takes two of
    /// them and where the notice wants the money sent.
    fn for_the_reviewers(
        &mut self,
        id: u64,
        brief: &mut Value,
        findings: &mut Vec<String>,
        movement: Option<Digest>,
        paid: Option<evidence::Paid>,
    ) {
        if let Some(paid) = paid {
            // Which notice was held against the accounts on file, and
            // what it asks for, whoever has to approve.
            brief["asks_payment_to"] = json!(paid.pay_to);
            brief["notice"] = json!(paid.notice);
            if !paid.holders.is_empty() {
                let holders = paid.holders.iter().take(crate::holder::MOST).map(
                    |h| json!({ "notice_says": h.says, "on_file": h.on_file, "names_are": h.fits }),
                );
                brief["account_holder"] = holders.collect();
                if paid.holders.len() > crate::holder::MOST {
                    brief["more_account_holders_than_these"] = json!(true);
                }
            }
            if paid.unreadable > 0 {
                brief["accounts_that_could_not_be_read"] = json!(paid.unreadable);
            }
            if let Some(why) = paid.why {
                brief["second_person"] = json!(why);
                findings.push(format!("{why}; two people have to approve"));
            }
        }
        if let Some(mark) = movement {
            // A restart finds here that it was proposed.
            brief["bank_movement"] = json!(mark.to_hex());
            self.proposed_of(mark, id);
        }
    }

    /// Whether `args` names sources, each of which has to be a handle of
    /// this client's.
    fn sources(&self, args: &Value) -> Result<bool, Refusal> {
        let sources = match args.get("sources") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Refusal("`sources` must be a list of handles".into())),
        };
        for s in sources {
            let handle = s
                .as_str()
                .and_then(Handle::parse)
                .ok_or_else(|| Refusal(format!("not a source handle: {s}")))?;
            if !self.vault.owns(handle, self.session.grant.cell) {
                return Err(Refusal(format!("unknown source {handle}")));
            }
        }
        Ok(!sources.is_empty())
    }

    /// Opens the accounts for a security the client has not held before.
    /// They hold nothing, whatever becomes of the proposal. Returns the
    /// answer to give if the book would not have them.
    fn open_for(&mut self, checked: &gate::Checked) -> Result<Option<Value>, Refusal> {
        let Some(open) = checked.opens(self.book().clock()) else {
            return Ok(None);
        };
        let reply = self.execute(open).map_err(unreadable)?;
        if reply.account_errors.is_empty() {
            return Ok(None);
        }
        let why: Vec<String> = reply
            .account_errors
            .iter()
            .map(|(_, e)| format!("the book refused an account: {e:?}"))
            .collect();
        Ok(Some(json!({ "status": "refused", "findings": why })))
    }

    fn event(&self, e: &Value) -> Result<Event, Refusal> {
        let text = |k: &str| e.get(k).and_then(Value::as_str);
        let currency = text("currency")
            .and_then(Currency::from_code)
            .ok_or_else(|| Refusal("unknown currency".into()))?;
        let money = |k: &str| -> Result<Money, Refusal> {
            let s = text(k).ok_or_else(|| Refusal(format!("`{k}` is required for this kind")))?;
            Money::parse(s, currency).map_err(|err| Refusal(format!("`{k}`: {err}")))
        };
        let effective = text("effective")
            .and_then(parse_date)
            .ok_or_else(|| Refusal("`effective` must be a date that exists, yyyy-mm-dd".into()))?;
        let instrument = || -> Result<InstrumentId, Refusal> {
            let isin =
                text("isin").ok_or_else(|| Refusal("`isin` is required for this kind".into()))?;
            self.world
                .by_isin(isin)
                .map(|(id, _)| id)
                .ok_or_else(|| Refusal(format!("unknown ISIN {isin}")))
        };
        let fund = || -> Result<InstrumentId, Refusal> {
            e.get("fund")
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
                .map(InstrumentId)
                .filter(|id| self.world.private.contains_key(id))
                .ok_or_else(|| {
                    Refusal("`fund` must be the number of a private holding on file".into())
                })
        };
        let ratio = |k: &str| -> Result<u32, Refusal> {
            e.get(k)
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v > 0)
                .ok_or_else(|| Refusal(format!("`{k}` must be a positive integer")))
        };
        Ok(match text("kind") {
            Some("dividend") => Event::Dividend {
                instrument: instrument()?,
                gross: money("gross")?,
                withheld: money("withheld")?,
                effective,
            },
            Some("return_of_capital") => Event::ReturnOfCapital {
                instrument: instrument()?,
                amount: money("amount")?,
                effective,
            },
            Some("split") => Event::Split {
                instrument: instrument()?,
                from: ratio("from")?,
                to: ratio("to")?,
                price: money("price")?,
                cash_in_lieu: money("cash_in_lieu")?,
                effective,
            },
            Some("fee") => Event::Fee {
                amount: money("amount")?,
                effective,
            },
            Some("capital_call") => Event::CapitalCall {
                fund: fund()?,
                amount: money("amount")?,
                effective,
            },
            Some("distribution") => Event::Distribution {
                fund: fund()?,
                amount: money("amount")?,
                recallable: match e.get("recallable") {
                    None | Some(Value::Null) => Money::zero(currency),
                    Some(_) => money("recallable")?,
                },
                effective,
            },
            Some(kind @ ("purchase" | "sale")) => {
                let costs = match e.get("costs") {
                    None | Some(Value::Null) => Money::zero(currency),
                    Some(_) => money("costs")?,
                };
                let figures = (units_of(e)?, money("amount")?, costs);
                trade(kind == "purchase", instrument()?, figures, effective)
            }
            _ => {
                return Err(Refusal(
                    "`kind` must be dividend, return_of_capital, split, fee, capital_call, distribution, purchase or sale".into(),
                ));
            }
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
        let facts: Vec<Fact> = self.session.facts.iter().copied().collect();
        let names: Vec<&str> = self.session.names.iter().map(String::as_str).collect();
        let findings = claims::check_draft(text, &facts, &names);
        let unsupported: Vec<Value> = findings
            .iter()
            .filter(|f| f.backed_by.is_none())
            .map(|f| json!({ "text": &text[f.span.clone()], "at": f.span.start }))
            .collect();
        // A date nobody served is not a wrong date: letters carry their
        // own. It is listed apart, for a person to glance at.
        let dates: Vec<Value> = claims::dates(text)
            .into_iter()
            .filter(|(_, date)| !self.session.dates.contains(date))
            .map(|(span, _)| json!({ "text": &text[span.clone()], "at": span.start }))
            .collect();
        Ok(json!({
            "checked": findings.len(), "unsupported": unsupported, "dates_not_served": dates,
        }))
    }
}

/// What an answer is filed under in the log: whose books, which tool, and
/// the canonical spelling of the arguments.
pub(crate) fn question_key(cell: CellId, tool: Tool, args: &str) -> Digest {
    Domain::Receipt.hash_parts(&[
        &cell.0.to_le_bytes(),
        tool.name().as_bytes(),
        args.as_bytes(),
    ])
}

/// The fields of an answer that hold a name, as the office file gives it.
const NAMED: [&str; 5] = [
    "name",
    "issuer",
    "label",
    "guideline",
    "funds_holding_each_other",
];

/// Adds to `out` every name in `data` with a digit in it. `named` says
/// whether `data` stands under one of the fields in [`NAMED`].
fn names_in(data: &Value, named: bool, out: &mut BTreeSet<String>) {
    match data {
        Value::Object(fields) => {
            for (key, value) in fields {
                names_in(value, NAMED.contains(&key.as_str()), out);
            }
        }
        Value::Array(rows) => rows.iter().for_each(|row| names_in(row, named, out)),
        // A name that is a number and no more would let that number pass.
        Value::String(name)
            if named
                && name.contains(|c: char| c.is_ascii_digit())
                && name.contains(char::is_alphabetic) =>
        {
            out.insert(name.clone());
        }
        _ => {}
    }
}

/// How much of a refusal's reason the log keeps, in characters.
const MAX_REASON: usize = 240;

/// How much of a refused question the log keeps, in characters. The
/// question behind an answer is kept whole.
const MAX_QUESTION: usize = 2_000;

/// How many proposals may wait for review at once. Each one holds money.
pub const MAX_OPEN: usize = 64;

/// The longest draft `verify_claims` reads in one call, as its schema says.
const MAX_CLAIM_TEXT: usize = 20_000;

fn action(tool: Tool) -> Option<Action> {
    Some(match tool {
        Tool::Nav => Action::ReadNav,
        Tool::Exposure | Tool::Breakdown => Action::ReadExposure,
        Tool::Transactions => Action::ReadTransactions,
        Tool::ProposeBooking => Action::ProposeBooking,
        Tool::VerifyClaims => Action::VerifyClaims,
        Tool::Custody | Tool::Reconcile => Action::ReadCustody,
        Tool::PrivateAssets => Action::ReadPrivate,
        Tool::Performance => Action::ReadPerformance,
        Tool::CheckTrade => Action::CheckTrade,
        Tool::Calculate => Action::Calculate,
        Tool::ReadDocument => Action::ReadDocument,
        Tool::RunPlan | Tool::Overview => return None,
    })
}

/// How many rows of a list to show, and how many to pass over first:
/// `top`, from 1 to 200 and `default` when it is not given, and `skip`.
fn page(args: &Value, default: u64) -> Result<(usize, usize), Refusal> {
    let top = arg_u64(args, "top")?.unwrap_or(default).clamp(1, 200);
    let skip = arg_u64(args, "skip")?.unwrap_or(0);
    Ok((
        usize::try_from(top).unwrap_or(200),
        usize::try_from(skip).unwrap_or(usize::MAX),
    ))
}

fn arg_u64(args: &Value, key: &str) -> Result<Option<u64>, Refusal> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| Refusal(format!("`{key}` must be a non-negative integer"))),
    }
}

/// `1234.50`, without the currency code.
fn amount(m: Money) -> String {
    let s = m.to_string();
    s.split_once(' ').map_or(s.clone(), |(n, _)| n.to_owned())
}

/// A share as a percentage with two decimals: `48.00`.
fn percent(p: Ppb) -> String {
    let hundredths = laicai_core::money::div_round(i128::from(p.0), 100_000, Rounding::HalfEven);
    let sign = if hundredths < 0 { "-" } else { "" };
    let h = hundredths.unsigned_abs();
    format!("{sign}{}.{:02}", h / 100, h % 100)
}

fn date(yyyymmdd: u32) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        yyyymmdd / 10_000,
        yyyymmdd / 100 % 100,
        yyyymmdd % 100
    )
}

/// A calendar date written `yyyy-mm-dd`, as `yyyymmdd`; `None` for any
/// other spelling and for a date that never happened.
fn parse_date(s: &str) -> Option<u32> {
    match claims::dates(s).as_slice() {
        [(span, date)] if *span == (0..s.len()) && s.contains('-') => Some(*date),
        _ => None,
    }
}

fn strategy_name(s: Strategy) -> &'static str {
    match s {
        Strategy::NoOp => "unchanged",
        Strategy::Delta => "delta",
        Strategy::Rebuild { .. } => "rebuild",
        Strategy::Full(_) => "full",
    }
}

fn describe(findings: &[Finding]) -> Vec<String> {
    findings
        .iter()
        .map(|f| match f {
            Finding::UnknownInstrument(i) => format!("unknown instrument {i}"),
            Finding::WrongCurrency { expected } => format!("this security pays in {expected}"),
            Finding::NotPositive => "amounts must be positive".into(),
            Finding::NoPosition(_) => "the client holds none of this security".into(),
            Finding::WithholdingMissing { expected } => format!("withholding tax is missing; the statutory rate gives {expected}"),
            Finding::WithholdingDiffers { expected } => format!("withholding differs from the statutory {expected}; a treaty rate?"),
            Finding::WithholdingExceedsGross => "more withheld than paid".into(),
            Finding::BasisExceeded { available } => format!("return of capital exceeds the remaining cost basis of {available}; book the excess as a gain"),
            Finding::BadRatio => "the split ratio is not a split".into(),
            Finding::CashInLieuWrong { expected } => format!("cash in lieu should be {expected}"),
            Finding::NoCommitment(_) => "the client has no commitment to this holding in this currency".into(),
            Finding::BeyondCommitment { unfunded } => format!("the call exceeds the {unfunded} still uncalled"),
            Finding::RecallExceeds { most } => format!("at most {most} of this could be called again"),
            Finding::CashShort { available } => format!("this costs more than the {available} in cash kept there"),
            Finding::BeyondPosition { held } => format!("only {held} units of this are kept there"),
            Finding::CostsExceedProceeds => "the charges are not less than what the sale fetched".into(),
            Finding::AnotherWaits(_) => "another booking of this security is still waiting for a person; it is decided first".into(),
            Finding::ReadingsDisagree => "the two readings disagree".into(),
            Finding::SingleReading => "only one reading was given".into(),
            Finding::SameReader => "both readings came from the agent that proposed this".into(),
            Finding::UntrustedInfluence => "untrusted text shaped this proposal".into(),
            Finding::Material => "above the materiality threshold".into(),
            Finding::Doubtful(Doubt::Uncited(field)) => format!("no place in the document was cited for `{field}`"),
            Finding::Doubtful(Doubt::Unsure(field, percent)) => format!("whoever read the document was only {percent} % sure of `{field}`"),
        })
        .collect()
}

fn hex(d: &Digest) -> String {
    d.to_hex()
}

/// A receipt as JSON, for the wire.
pub fn receipt_json(r: &Receipt, notary: &VerifyingKey) -> Value {
    let h = &r.head.head;
    json!({
        "key": hex(&r.key), "index": r.index,
        "tree_size": h.size, "root": hex(&h.root), "fresh_root": hex(&h.fresh), "issued_at": h.issued_at,
        "signature": laicai_core::hex::encode(&r.head.signature),
        "notary": laicai_core::hex::encode(notary.as_bytes()),
        "inclusion": r.inclusion.iter().map(hex).collect::<Vec<_>>(),
        "fresh": {
            "bits": r.fresh.path.iter().map(|(bit, _)| *bit).collect::<Vec<_>>(),
            "path": r.fresh.path.iter().map(|(_, other)| hex(other)).collect::<Vec<_>>(),
        },
    })
}

/// Reads a receipt back out of the JSON [`receipt_json`] wrote.
pub fn receipt_from(r: &Value) -> Option<Receipt> {
    let digest = |v: &Value| v.as_str().and_then(Digest::from_hex);
    let digests = |v: &Value| -> Option<Vec<Digest>> { v.as_array()?.iter().map(digest).collect() };
    let forks = |fresh: &Value| -> Option<Vec<(u8, Digest)>> {
        let bits = fresh["bits"].as_array()?;
        let path = digests(&fresh["path"])?;
        if bits.len() != path.len() {
            return None;
        }
        bits.iter()
            .zip(path)
            .map(|(bit, other)| Some((u8::try_from(bit.as_u64()?).ok()?, other)))
            .collect()
    };
    let signature: [u8; 64] = laicai_core::hex::decode(r["signature"].as_str()?)?
        .try_into()
        .ok()?;
    Some(Receipt {
        key: digest(&r["key"])?,
        index: r["index"].as_u64()?,
        head: laicai_seal::SignedHead {
            head: laicai_seal::TreeHead {
                size: r["tree_size"].as_u64()?,
                root: digest(&r["root"])?,
                fresh: digest(&r["fresh_root"])?,
                issued_at: r["issued_at"].as_u64()?,
            },
            signature,
        },
        inclusion: digests(&r["inclusion"])?,
        fresh: laicai_seal::fresh::FreshProof {
            path: forks(&r["fresh"])?,
        },
    })
}

/// Checks a tool result the way a client would: canonicalise `data`, rebuild
/// the receipt from JSON, verify it against a pinned notary key.
pub fn verify_result(result: &Value, notary: &VerifyingKey) -> bool {
    let Ok(payload) = canon::to_string(&result["data"]) else {
        return false;
    };
    result
        .get("receipt")
        .and_then(receipt_from)
        .is_some_and(|receipt| receipt.verify(payload.as_bytes(), notary).is_ok())
}

/// The `units` of a purchase or sale, to six decimal places.
fn units_of(reading: &Value) -> Result<Units, Refusal> {
    let text = reading
        .get("units")
        .and_then(Value::as_str)
        .ok_or_else(|| Refusal("`units` is required for this kind".into()))?;
    Units::parse(text).map_err(|err| Refusal(format!("`units`: {err}")))
}

fn trade(
    buying: bool,
    instrument: InstrumentId,
    (units, amount, costs): (Units, Money, Money),
    effective: u32,
) -> Event {
    if buying {
        Event::Purchase {
            instrument,
            units,
            amount,
            costs,
            effective,
        }
    } else {
        Event::Sale {
            instrument,
            units,
            amount,
            costs,
            effective,
        }
    }
}

/// `m` in `base`, by the rates on file.
fn in_currency(world: &World, base: Currency, m: Money, of: &str) -> Result<Money, Refusal> {
    if m.currency() == base {
        return Ok(m);
    }
    let rate = world.fx.get(&(m.currency(), base)).ok_or_else(|| {
        Refusal(format!(
            "there is no exchange rate from {} to {base} on file, so {of} cannot be valued",
            m.currency()
        ))
    })?;
    m.convert(*rate, base, Rounding::HalfEven)
        .map_err(|_| Refusal(format!("{of} is too large to value")))
}

/// What `units` of a security called `name` are worth in `base` at `price`.
fn valued_in(
    world: &World,
    base: Currency,
    name: &str,
    units: i128,
    price: Money,
) -> Result<Money, Refusal> {
    let value = units
        .checked_mul(price.minor())
        .map(|v| laicai_core::money::div_round(v, Units::ONE.0, Rounding::HalfEven))
        .ok_or_else(|| Refusal(format!("{name} is too large to value")))?;
    let value = in_currency(
        world,
        base,
        Money::from_minor(value, price.currency()),
        name,
    )?;
    if value.minor().unsigned_abs() > laicai_lens::view::MAX_HOLDING.unsigned_abs() {
        return Err(Refusal(format!("{name} is too large to value")));
    }
    Ok(value)
}

/// What `cell` holds by the book of `world`: instrument, units, and value
/// in `base`.
pub(crate) fn holdings_in(
    world: &World,
    cell: CellId,
    base: Currency,
) -> Result<Vec<(InstrumentId, i128, Money)>, Refusal> {
    // The cell's own accounts, and not every instrument the office
    // knows: a client holds dozens of thousands. One instrument kept
    // at two custodians is one holding here, valued once.
    let mut units_of: BTreeMap<InstrumentId, i128> = BTreeMap::new();
    for account in world.book.memory().accounts_between(chart::of(cell)) {
        if account.code == code::POSITION
            && let Some(id) = account.ledger.as_instrument()
        {
            *units_of.entry(id).or_default() += account.credit_balance();
        }
    }
    let mut held = Vec::new();
    for (id, units) in units_of {
        let Some(inst) = world.instruments.get(&id) else {
            continue;
        };
        if units == 0 {
            continue;
        }
        let value = valued_in(world, base, &inst.name, units, inst.price)?;
        held.push((id, units, value));
    }
    Ok(held)
}
