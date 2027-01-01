//! What arrives while the server runs. A file is known by its digest, and the
//! same bytes again, under any name, change nothing. Nothing is booked for
//! any of them.
//!
//! **A bank's file** is filed as a document of the client whose account it
//! names. `reconcile` holds it against the book, `read_document` says what
//! movements it reports, and a plan proposes one without its figures passing
//! through the agent. The gate then checks that it is a movement of the file,
//! whole, at that bank, and not proposed before.
//!
//! **A file of prices** goes into the office's prices, and every price it
//! changed into the log, so that a restart has them without the file.
//!
//! **A file of what funds hold** goes into what the office looks through.
//! Only those funds, the funds above them and their holders are worked out
//! again.

use std::collections::BTreeMap;

use laicai_book::PendingState;
use laicai_book::store::StoreError;
use laicai_core::{
    CellId, Currency, CustodianId, Digest, Domain, InstrumentId, Money, Ppb, TransferId, Units,
};
use laicai_flow::Handle;
use laicai_lens::Node;
use laicai_lens::prices::Given;
use serde_json::{Value, json};

use super::log::event_key;
use super::say::{amount, date, parse_date};
use super::{Gateway, Refusal};
use crate::bank::{self, File, Kind, Movement};
use crate::office::refused_graph;
use crate::world::{Document, World};
use crate::{filings, prices};

/// How sure the reader is of a figure under its own tag.
const TAGGED: u8 = 100;

/// What became of a file that was handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    /// The client whose account it names.
    pub cell: CellId,
    /// The bank that keeps the account.
    pub custodian: CustodianId,
    /// Which statement it is.
    pub kind: Kind,
    /// The day it is of, as `yyyymmdd`.
    pub date: u32,
    /// Whether this run had not seen these bytes before.
    pub new: bool,
}

/// What became of a file of prices that was handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Priced {
    /// Prices for a security and day that had none.
    pub added: usize,
    /// Prices that replaced another for the same security and day.
    pub corrected: usize,
    /// Lines for securities the office file does not have.
    pub unknown: usize,
    /// Whether these bytes had not been taken before, in this run or one
    /// the log remembers.
    pub new: bool,
}

/// What became of a file of what funds hold that was handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filed {
    /// Funds it says something new of.
    pub funds: usize,
    /// Funds it is about that have said something for a later day.
    pub outdated: usize,
    /// Funds looked through again for it: those, and all that hold one.
    pub again: usize,
    /// Lines for funds or securities the office file does not have. What a
    /// known fund holds of an unknown security is unmapped.
    pub unknown: usize,
    /// Whether this had not been taken before, in this run or one the log
    /// remembers.
    pub new: bool,
}

/// What became of a file from the inbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// It was a bank's file.
    Statement(Received),
    /// It was a file of prices.
    Prices(Priced),
    /// It was a file of what funds hold.
    Filings(Filed),
}

impl Gateway {
    /// Takes `text`, whatever kind of file it is: a bank's, prices, or what
    /// funds hold.
    ///
    /// # Errors
    ///
    /// Says what is wrong with it. Nothing of such a file is taken in.
    pub fn take(&mut self, text: &str) -> Result<Taken, String> {
        if prices::begins(text) {
            self.receive_prices(text).map(Taken::Prices)
        } else if filings::begins(text) {
            self.receive_filings(text).map(Taken::Filings)
        } else {
            self.receive(text).map(Taken::Statement)
        }
    }

    /// Takes `text`, a file of prices, into the office's prices. One handed
    /// in before changes nothing, so it cannot undo a later correction.
    ///
    /// # Errors
    ///
    /// It cannot be read, or it prices a security in another currency than
    /// its own. Nothing of it is taken then.
    pub fn receive_prices(&mut self, text: &str) -> Result<Priced, String> {
        let mut known = Vec::new();
        let mut unknown = 0;
        let rows = prices::read(text)?;
        // A file of prices is what it says and not how it is written: the
        // same lines in another order, or with other line ends, are the
        // same file, and sent again they undo no correction.
        let mut said: Vec<String> = rows
            .iter()
            .map(|row| format!("{};{};{}\n", row.isin, row.date, amount(row.price)))
            .collect();
        said.sort_unstable();
        let digest = Domain::Receipt.hash_parts(&[b"prices", said.concat().as_bytes()]);
        for row in rows {
            let Some((id, instrument)) = self.world.by_isin(&row.isin) else {
                unknown += 1;
                continue;
            };
            let currency = instrument.price.currency();
            if row.price.currency() != currency {
                return Err(format!(
                    "line {}: {} is priced in {currency}",
                    row.line, row.isin
                ));
            }
            known.push((id, row));
        }
        let mut took = Priced {
            added: 0,
            corrected: 0,
            unknown,
            new: !self.logged_files.contains(&digest) && self.received.insert(digest),
        };
        if !took.new {
            return Ok(took);
        }
        let (mut changed, mut corrections) = (Vec::new(), Vec::new());
        for (id, row) in known {
            let given = self.world.price_given(id, row.date, row.price.minor());
            match given {
                Some(Given::New) => took.added += 1,
                Some(Given::Corrected { was }) => {
                    took.corrected += 1;
                    let was = Money::from_minor(was, row.price.currency());
                    corrections.push(json!({
                        "isin": row.isin, "date": date(row.date),
                        "was": amount(was), "now": amount(row.price),
                    }));
                }
                Some(Given::Same) | None => continue,
            }
            changed.push(json!([row.isin, date(row.date), amount(row.price)]));
        }
        self.logged_files.insert(digest);
        let event = json!({
            "event": "prices", "cell": OFFICE.0, "file": digest.to_hex(), "at": self.now,
            "prices": changed, "corrected": corrections, "unknown": unknown,
        });
        self.record(OFFICE, PRICES, event);
        Ok(took)
    }

    /// Takes `text`, a file of what funds hold, in place of what those funds
    /// held, except where that is of a later day. One handed in before
    /// changes nothing.
    ///
    /// # Errors
    ///
    /// It cannot be read, it says of a share what it holds, or it leaves
    /// funds that hold nothing but each other. Nothing of it is taken then.
    /// The last depends on what else was filed, so it is logged and the file
    /// not tried again.
    fn receive_filings(&mut self, text: &str) -> Result<Filed, String> {
        let read = filings::read(text)?;
        // As with prices, a file is what it says: every line, whether or
        // not the office knows what it is about.
        let mut said: Vec<String> = read
            .iter()
            .flat_map(|filing| {
                let line = |(isin, w): &(String, Ppb)| {
                    format!("{};{};{isin};{}\n", filing.date, filing.fund, w.0)
                };
                filing.holds.iter().map(line)
            })
            .collect();
        said.sort_unstable();
        let digest = Domain::Receipt.hash_parts(&[b"filings", said.concat().as_bytes()]);
        let known = |isin: &str| self.world.by_isin(isin).map(|(id, _)| id);
        let (mut unknown, mut outdated) = (0, 0);
        let mut corrected = BTreeMap::new();
        let mut days = BTreeMap::new();
        // What is logged is what the file says, also of what the office
        // does not have: it may have it at a later start.
        let mut said = Vec::new();
        for filing in read {
            let holds: Vec<Value> = filing.holds.iter().map(|(i, w)| json!([i, w.0])).collect();
            let logged = json!({ "fund": filing.fund, "date": date(filing.date), "holds": holds });
            let Some(fund) = known(&filing.fund) else {
                unknown += filing.holds.len();
                said.push(logged);
                continue;
            };
            let Some(Node::Fund(before)) = self.world.graph.node(fund) else {
                return Err(format!(
                    "line {}: {} is not a fund",
                    filing.line, filing.fund
                ));
            };
            let mut holds: Vec<(InstrumentId, Ppb)> = Vec::new();
            for (isin, w) in &filing.holds {
                match known(isin) {
                    Some(id) => holds.push((id, *w)),
                    None => unknown += 1,
                }
            }
            if filing.date < self.world.filed_on(fund) {
                outdated += 1;
                continue;
            }
            // One order for what is the same, however a file is sorted.
            holds.sort_unstable();
            let mut before = before.clone();
            before.sort_unstable();
            if holds != before {
                corrected.insert(fund, holds);
            }
            days.insert(fund, filing.date);
            said.push(logged);
        }
        let mut filed = Filed {
            funds: corrected.len(),
            outdated,
            again: 0,
            unknown,
            new: !self.logged_files.contains(&digest) && !self.received.contains(&digest),
        };
        if !filed.new {
            return Ok(filed);
        }
        if !corrected.is_empty() {
            let before = self.world.graph.clone();
            let again = match self.world.graph.amend(corrected) {
                Ok(again) => again,
                Err(why) => {
                    // The file may still lie in the folder at the next
                    // start, when other filings stand and it would pass,
                    // over the one that corrected it. Refused is refused.
                    let why = refused_graph(&why, |id| self.world.names(&[*id]).concat());
                    self.received.insert(digest);
                    self.logged_files.insert(digest);
                    let event = json!({
                        "event": "filings", "cell": OFFICE.0, "file": digest.to_hex(),
                        "at": self.now, "funds": [], "refused": why,
                    });
                    self.record(OFFICE, FILINGS, event);
                    return Err(why);
                }
            };
            filed.again = again.len();
            self.compositions_changed(&before);
        }
        self.world.filed.extend(days);
        self.received.insert(digest);
        self.logged_files.insert(digest);
        let event = json!({
            "event": "filings", "cell": OFFICE.0, "file": digest.to_hex(), "at": self.now,
            "funds": said, "looked_through_again": filed.again, "outdated": outdated, "unknown": unknown,
        });
        self.record(OFFICE, FILINGS, event);
        Ok(filed)
    }

    /// Notes in `filings` what a file of an earlier run said funds hold, and
    /// the file, so that it is not taken again.
    pub(super) fn recall_filings(&mut self, event: &Value, filings: &mut Filings) {
        self.recall_file(event);
        filings.note(event);
    }

    /// Has the filings of earlier runs stand.
    pub(super) fn filings_stand(&mut self, filings: Filings) {
        self.unfit = filings.stand(&mut self.world).err();
    }

    /// Why the filings in the log and the office file cannot both stand, if
    /// they cannot. Such an office is not to be served.
    #[must_use]
    pub fn unfit(&self) -> Option<&str> {
        self.unfit.as_deref()
    }

    /// Takes back into the prices what a file an earlier run logged had
    /// changed, and notes the file, so that it is not taken again.
    pub(super) fn recall_prices(&mut self, event: &Value) {
        self.recall_file(event);
        prices_logged(&mut self.world, event);
    }

    /// Files `text`, a bank's file, with the client whose account it names.
    /// One handed in before changes nothing.
    ///
    /// # Errors
    ///
    /// It is not a file this reads, or its account is not one on file.
    pub fn receive(&mut self, text: &str) -> Result<Received, String> {
        let file = bank::read(text)?;
        let (cell, custodian) = *self
            .world
            .accounts
            .get(&file.account)
            .ok_or("the account it names is not one the office file has")?;
        let digest = digest_of(text);
        let new = self.received.insert(digest);
        if new {
            self.world
                .documents
                .entry(cell)
                .or_default()
                .push(Document {
                    date: file.date,
                    custodian: Some(custodian),
                    text: text.to_owned(),
                });
        }
        // The log says once that it came, however often the server starts.
        if self.logged_files.insert(digest) {
            let event = json!({
                "event": "received", "cell": cell.0, "custodian": custodian.0,
                "kind": file.kind.name(), "dated": date(file.date),
                "file": digest.to_hex(), "at": self.now,
            });
            self.record(cell, RECEIVED, event);
        }
        Ok(Received {
            cell,
            custodian,
            kind: file.kind,
            date: file.date,
            new,
        })
    }

    /// Files whatever the host says has come from the banks, and tells it
    /// what became of each.
    pub fn take_in(&mut self, host: &mut impl crate::Host) {
        for (name, text) in host.arrived() {
            let outcome = self.take(&text);
            host.filed(&name, &outcome);
        }
    }

    /// How many documents are filed for `cell`.
    pub fn documents_of(&self, cell: CellId) -> usize {
        self.world.documents.get(&cell).map_or(0, Vec::len)
    }

    /// Notes a file an earlier run logged, so that it is not logged again.
    pub(super) fn recall_file(&mut self, event: &Value) {
        if let Some(digest) = event["file"].as_str().and_then(Digest::from_hex) {
            self.logged_files.insert(digest);
        }
    }

    /// The bank's file behind `handle`, if it is one, and the bank it is
    /// from. `None` for any other document: a file is one that came in as
    /// a file, and a notice or a memo that is worded like one is not.
    pub(super) fn bank_file(&self, handle: Handle) -> Result<Option<(File, CustodianId)>, Refusal> {
        let cell = self.session.grant.cell;
        let sealed = self
            .vault
            .reveal(handle, cell)
            .map_err(|_| Refusal(format!("unknown source {handle}")))?;
        if !self.received.contains(&digest_of(sealed)) {
            return Ok(None);
        }
        let Ok(file) = bank::read(sealed) else {
            return Ok(None);
        };
        match self.world.accounts.get(&file.account) {
            Some((whose, custodian)) if *whose == cell => Ok(Some((file, *custodian))),
            _ => Err(Refusal(format!(
                "{handle} is about an account that is not this client's"
            ))),
        }
    }

    /// `reconcile`, given a document in place of the statement's lines.
    pub(super) fn statement_from(&self, args: &Value) -> Result<(Value, File), Refusal> {
        if args.get("positions").is_some() || args.get("cash").is_some() {
            return Err(Refusal(
                "give the statement's lines or a `document`, not both".into(),
            ));
        }
        let handle = handle_of(args)?;
        let Some((file, custodian)) = self.bank_file(handle)? else {
            return Err(Refusal(format!("{handle} is not a bank's statement")));
        };
        if args
            .get("custodian")
            .is_some_and(|named| *named != json!(custodian.0))
        {
            return Err(Refusal(format!(
                "{handle} is from custodian {}, not the one named",
                custodian.0
            )));
        }
        let mut statement = json!({ "custodian": custodian.0 });
        match file.kind {
            Kind::Holdings => {
                statement["positions"] = file
                    .positions
                    .iter()
                    .map(|(isin, units)| json!({ "isin": isin, "units": units.to_string() }))
                    .collect();
            }
            Kind::Cash => {
                statement["cash"] = file
                    .cash
                    .iter()
                    .map(
                        |m| json!({ "currency": m.currency().code(), "amount": super::say::amount(*m) }),
                    )
                    .collect();
            }
            Kind::Movements => {
                return Err(Refusal(format!(
                    "{handle} reports movements, which are proposed and not held against \
                     the book; read_document says how many it has"
                )));
            }
        }
        Ok((statement, file))
    }

    /// What `read_document` says of a bank's file: which statement it is,
    /// and for one of movements how many, or what one of them is.
    pub(super) fn read_file(
        args: &Value,
        file: &File,
        custodian: CustodianId,
    ) -> Result<Value, Refusal> {
        if file.kind != Kind::Movements {
            return Ok(json!({
                "kind": file.kind.name(), "custodian": custodian.0, "dated": date(file.date),
            }));
        }
        let Some(movement) = which(args, file)? else {
            return Ok(json!({
                "kind": file.kind.name(), "custodian": custodian.0, "dated": date(file.date),
                "movements": file.movements.len(),
            }));
        };
        let fields: Vec<Value> = ["isin", "units", "amount", "effective"]
            .iter()
            .map(|name| json!({ "field": name, "confidence": TAGGED }))
            .collect();
        let Some(movement) = movement else {
            // Not a purchase or a sale: a person enters it.
            return Ok(json!({ "kind": "other_movement", "custodian": custodian.0 }));
        };
        Ok(json!({
            "kind": if movement.bought { "purchase" } else { "sale" },
            "custodian": custodian.0, "fields": fields,
        }))
    }

    /// One movement of a file as a proposal takes it; see
    /// [`Gateway::read_sealed`].
    pub(super) fn sealed_movement(
        args: &Value,
        handle: Handle,
        file: &File,
    ) -> Result<Value, Refusal> {
        let Some(movement) = which(args, file)? else {
            return Err(Refusal(
                "say which `movement` of the file, counted from 1".into(),
            ));
        };
        let Some(movement) = movement else {
            return Err(Refusal(
                "that movement is not a purchase or a sale against payment; \
                 it is for a person to enter"
                    .into(),
            ));
        };
        let cite = |figure: &bank::Figure| json!({ "at": [figure.at.start, figure.at.end], "confidence": TAGGED });
        Ok(json!({
            "reading": reading_of(movement),
            "evidence": { "document": handle.to_string(), "fields": {
                "isin": cite(&movement.isin), "units": cite(&movement.units),
                "amount": cite(&movement.amount), "effective": cite(&movement.effective),
            }},
        }))
    }

    /// Holds `reading`, proposed at `at`, against `file`: it has to be a
    /// movement the file reports, whole, that is not proposed already. Gives
    /// the movement's mark, or what the agent is told.
    pub(super) fn against_file(
        &self,
        reading: &Value,
        at: CustodianId,
        file: &File,
        custodian: CustodianId,
    ) -> Result<Digest, String> {
        if at != custodian {
            return Err(format!(
                "{FROM_ANOTHER} {}, and the booking is proposed at another",
                custodian.0
            ));
        }
        let Some(movement) = file.movements.iter().flatten().find(|m| same(reading, m)) else {
            return Err("the bank's file reports no such movement".into());
        };
        let cell = self.session.grant.cell;
        let mark = mark_of(cell, custodian, movement);
        let Some(earlier) = self.proposed_from.get(&mark) else {
            return Ok(mark);
        };
        match self.state_of(cell, *earlier) {
            Ok(Some(PendingState::Open | PendingState::Posted)) => {
                Err(format!("{REPORTED_ONCE}, and proposal {earlier} is of it"))
            }
            // Declined or lapsed.
            Ok(_) => Ok(mark),
            Err(_) => Err("the books could not be read".into()),
        }
    }

    /// [`Gateway::against_file`] for `sources`, which are not the evidence: a
    /// source may be cited for any reason. `NoneSuch` if a bank reports
    /// trades there and this is not one of them.
    pub(super) fn reported(
        &self,
        reading: &Value,
        sources: &[Handle],
        at: CustodianId,
    ) -> Reported {
        if !matches!(reading["kind"].as_str(), Some("purchase" | "sale")) {
            return Reported::Nothing;
        }
        let files = sources.iter().filter_map(|s| self.bank_file(*s).ok()?);
        let (its, others): (Vec<_>, Vec<_>) = files
            .filter(|(file, _)| file.kind == bank::Kind::Movements)
            .partition(|(_, custodian)| *custodian == at);
        let has = |(file, _): &&(File, CustodianId)| {
            let mut movements = file.movements.iter().flatten();
            movements.any(|m| same(reading, m))
        };
        // Two banks can report the same trade, each its own.
        match its.iter().find(has).or_else(|| others.iter().find(has)) {
            Some((file, custodian)) => match self.against_file(reading, at, file, *custodian) {
                Ok(mark) => Reported::Movement(mark),
                Err(why) => Reported::Refused(why),
            },
            None if its.is_empty() && others.is_empty() => Reported::Nothing,
            None => Reported::NoneSuch,
        }
    }

    /// What has become of proposal `id` of `cell`, however long ago it was:
    /// what is settled leaves the memory for the disk.
    pub(super) fn state_of(
        &self,
        cell: CellId,
        id: u64,
    ) -> Result<Option<PendingState>, StoreError> {
        let first = TransferId((u128::from(cell.0) << 80) | (u128::from(id) << 16) | 1);
        self.books().pending_state(first)
    }

    /// Notes that proposal `id` is of the movement with `mark`.
    pub(super) fn proposed_of(&mut self, mark: Digest, id: u64) {
        self.proposed_from.insert(mark, id);
    }
}

/// How two refusals begin.
pub(super) const REPORTED_ONCE: &str = "the bank reports this movement once";
pub(super) const FROM_ANOTHER: &str = "the file is from custodian";

/// What the bank's files among a proposal's sources say about it.
pub(super) enum Reported {
    /// There are none, or it is no trade.
    Nothing,
    /// They report trades, and not this one.
    NoneSuch,
    /// They report it, and it may be proposed.
    Movement(Digest),
    /// They report it, and it may not.
    Refused(String),
}

/// The kind of log entry a file leaves.
pub(super) const RECEIVED: &[u8] = b"received";

/// Gives `world` the prices a logged file of prices changed. A line about
/// a security the office no longer has is passed over.
fn prices_logged(world: &mut World, event: &Value) {
    for line in event["prices"].as_array().into_iter().flatten() {
        let text = |n: usize| line[n].as_str();
        let (Some(isin), Some(day), Some(price)) = (text(0), text(1), text(2)) else {
            continue;
        };
        let Some((id, instrument)) = world.by_isin(isin) else {
            continue;
        };
        let (Some(day), Ok(price)) = (
            parse_date(day),
            Money::parse(price, instrument.price.currency()),
        ) else {
            continue;
        };
        world.price_given(id, day, price.minor());
    }
}

/// What the log says funds have filed: for each the latest day, and of two
/// filings for one day the later. Nothing is looked through until all of it
/// is read: the office file may have changed, and only the end result has to
/// fit it.
#[derive(Default)]
pub(crate) struct Filings(BTreeMap<String, (u32, Vec<(String, Ppb)>)>);

impl Filings {
    /// Notes what a logged file said.
    fn note(&mut self, event: &Value) {
        for filing in event["funds"].as_array().into_iter().flatten() {
            let (Some(fund), Some(day)) = (
                filing["fund"].as_str(),
                filing["date"].as_str().and_then(parse_date),
            ) else {
                continue;
            };
            if self.0.get(fund).is_some_and(|(last, _)| day < *last) {
                continue;
            }
            let lines = filing["holds"].as_array().into_iter().flatten();
            let line = |line: &Value| Some((line[0].as_str()?.to_owned(), Ppb(line[1].as_i64()?)));
            self.0
                .insert(fund.to_owned(), (day, lines.filter_map(line).collect()));
        }
    }

    /// Has them stand in `world`. Passed over are funds the office no longer
    /// has, and filings from before the day of the office file. Lines for
    /// securities it no longer has are unmapped.
    ///
    /// # Errors
    ///
    /// The office file was changed, and these now leave funds that hold
    /// nothing but each other. Then nothing stands, and the funds are named.
    pub(crate) fn stand(self, world: &mut World) -> Result<(), String> {
        let named = |isin: &str| world.by_isin(isin).map(|(id, _)| id);
        let mut corrected = BTreeMap::new();
        let mut days = BTreeMap::new();
        for (fund, (day, lines)) in self.0 {
            let Some(fund) = named(&fund) else {
                continue;
            };
            let is_fund = matches!(world.graph.node(fund), Some(Node::Fund(_)));
            if !is_fund || day < world.filed_on(fund) {
                continue;
            }
            let known = |(isin, w): &(String, Ppb)| Some((named(isin)?, *w));
            let mut holds: Vec<(InstrumentId, Ppb)> = lines.iter().filter_map(known).collect();
            holds.sort_unstable();
            corrected.insert(fund, holds);
            days.insert(fund, day);
        }
        if !corrected.is_empty() {
            world.graph.amend(corrected).map_err(|why| {
                let why = refused_graph(&why, |id| world.names(&[*id]).concat());
                format!(
                    "with the office file as it is now, what funds have filed cannot stand; {why}"
                )
            })?;
        }
        world.filed.extend(days);
        Ok(())
    }
}

/// Gives `world` what entry `index` of a log says a file of prices brought
/// the whole office, if it is such an entry, and `filings` what one of
/// those brought.
pub(crate) fn file_logged(
    world: &mut World,
    filings: &mut Filings,
    key: &Digest,
    index: u64,
    payload: &[u8],
) {
    // Cheaper than parsing every answer ever given.
    let says = |event: &str| memchr::memmem::find(payload, event.as_bytes()).is_some();
    if !says(r#""event":"prices""#) && !says(r#""event":"filings""#) {
        return;
    }
    let event: Value = serde_json::from_slice(payload).unwrap_or_default();
    let is = |kind: &[u8]| *key == event_key(OFFICE, kind, index, event["salt"].as_str());
    if is(PRICES) {
        prices_logged(world, &event);
    } else if is(FILINGS) {
        filings.note(&event);
    }
}

/// What kind of log entry a file of prices leaves.
pub(super) const PRICES: &[u8] = b"prices";

/// What kind of log entry a file of what funds hold leaves.
pub(super) const FILINGS: &[u8] = b"filings";

/// Whose log entry a file of prices is, or of what funds hold: no client's.
/// The kind of an entry is part of its key, so a client with this number
/// loses nothing by it.
const OFFICE: CellId = CellId(0);

pub(super) fn digest_of(text: &str) -> Digest {
    Domain::Receipt.hash_parts(&[b"bank file", text.as_bytes()])
}

/// What makes a movement the one it is: whose, where, and every figure.
/// Two files that report it, a day's and a week's, report one movement.
fn mark_of(cell: CellId, custodian: CustodianId, movement: &Movement) -> Digest {
    let money = |written: &str| Money::parse(written, movement.currency).map_or(0, |m| m.minor());
    let units = Units::parse(&movement.units.value).map_or(0, |u| u.0);
    Domain::Receipt.hash_parts(&[
        b"bank movement",
        &cell.0.to_le_bytes(),
        &custodian.0.to_le_bytes(),
        &[u8::from(movement.bought)],
        movement.isin.value.as_bytes(),
        &units.to_le_bytes(),
        movement.currency.code().as_bytes(),
        &money(&movement.amount.value).to_le_bytes(),
        movement.effective.value.as_bytes(),
    ])
}

fn handle_of(args: &Value) -> Result<Handle, Refusal> {
    args.get("document")
        .and_then(Value::as_str)
        .and_then(Handle::parse)
        .ok_or_else(|| Refusal("`document` must be a source handle".into()))
}

/// The movement `args` asks for, if it asks for one.
fn which<'a>(args: &Value, file: &'a File) -> Result<Option<&'a Option<Movement>>, Refusal> {
    let Some(number) = super::say::arg_u64(args, "movement")? else {
        return Ok(None);
    };
    usize::try_from(number)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| file.movements.get(n))
        .map(Some)
        .ok_or_else(|| Refusal(format!("the file has {} movements", file.movements.len())))
}

fn reading_of(movement: &Movement) -> Value {
    json!({
        "kind": if movement.bought { "purchase" } else { "sale" },
        "isin": movement.isin.value, "units": movement.units.value,
        "amount": movement.amount.value, "currency": movement.currency.code(),
        "effective": movement.effective.value,
    })
}

/// Whether `reading` says what `movement` says, figure for figure, and
/// adds no charges of its own.
fn same(reading: &Value, movement: &Movement) -> bool {
    let text = |key: &str| reading.get(key).and_then(Value::as_str);
    let currency = text("currency").and_then(Currency::from_code);
    let money = |written: &str| currency.and_then(|c| Money::parse(written, c).ok());
    let kind = if movement.bought { "purchase" } else { "sale" };
    text("kind") == Some(kind)
        && currency == Some(movement.currency)
        && text("isin") == Some(movement.isin.value.as_str())
        && text("units").and_then(|u| Units::parse(u).ok())
            == Units::parse(&movement.units.value).ok()
        && text("amount").and_then(money) == money(&movement.amount.value)
        && text("effective").and_then(parse_date) == parse_date(&movement.effective.value)
        && text("costs").is_none_or(|costs| money(costs).is_some_and(|c| c.is_zero()))
}
