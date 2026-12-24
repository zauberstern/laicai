//! What the banks send, taken in while the server runs.
//!
//! A bank's file is filed as a document of the client whose account it
//! names, exactly as it came, and nothing is booked for it. From there it
//! is used as a notice is: `reconcile` holds a statement of holdings or
//! of cash against the book, `read_document` says what movements a file
//! reports, and a plan proposes the booking for one of them without its
//! figures passing through the agent. The gate then holds the proposal
//! against the file once more: it has to be a movement the file reports,
//! whole, and at the bank that sent it.
//!
//! A file is known by its digest. The same bytes arriving again, under
//! any name, change nothing.

use laicai_core::{CellId, Currency, CustodianId, Domain, Money, Units};
use laicai_flow::Handle;
use serde_json::{Value, json};

use super::{Gateway, Refusal, date, parse_date};
use crate::bank::{self, File, Kind, Movement};
use crate::world::Document;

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

impl Gateway {
    /// Files `text`, a bank's file, with the client whose account it names.
    /// The same file handed in again is recognised and changes nothing.
    ///
    /// # Errors
    ///
    /// It is not a file this reads, or its account is not one on file.
    pub fn receive(&mut self, text: &str) -> Result<Received, String> {
        let file = bank::read(text)
            .ok_or("not a statement of holdings, movements or cash that can be read")?;
        let (cell, custodian) = *self
            .world
            .accounts
            .get(&file.account)
            .ok_or("the account it names is not one the office file has")?;
        let digest = Domain::Receipt.hash_parts(&[b"bank file", text.as_bytes()]);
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
            self.note(cell, RECEIVED, &event);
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
            let outcome = self.receive(&text);
            host.filed(&name, &outcome);
        }
    }

    /// How many documents are filed for `cell`.
    pub fn documents_of(&self, cell: CellId) -> usize {
        self.world.documents.get(&cell).map_or(0, Vec::len)
    }

    /// Notes a file an earlier run logged, so that it is not logged again.
    pub(super) fn recall_file(&mut self, event: &Value) {
        if let Some(digest) = event["file"]
            .as_str()
            .and_then(laicai_core::Digest::from_hex)
        {
            self.logged_files.insert(digest);
        }
    }

    /// The bank's file behind `handle`, if it is one, and the bank it is
    /// from. `None` for any other document.
    pub(super) fn bank_file(&self, handle: Handle) -> Result<Option<(File, CustodianId)>, Refusal> {
        let cell = self.session.grant.cell;
        let sealed = self
            .vault
            .reveal(handle, cell)
            .map_err(|_| Refusal(format!("unknown source {handle}")))?;
        let Some(file) = bank::read(sealed.value()) else {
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
                        |m| json!({ "currency": m.currency().code(), "amount": super::amount(*m) }),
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
        let cite = |figure: &bank::Figure| json!({ "at": [figure.at.start, figure.at.end], "confidence": TAGGED });
        Ok(json!({
            "reading": reading_of(movement),
            "evidence": { "document": handle.to_string(), "fields": {
                "isin": cite(&movement.isin), "units": cite(&movement.units),
                "amount": cite(&movement.amount), "effective": cite(&movement.effective),
            }},
        }))
    }

    /// Whether `reading`, proposed at `at`, is a movement `file` reports,
    /// whole: said the way the agent will be told if it is not.
    pub(super) fn against_file(
        reading: &Value,
        at: CustodianId,
        file: &File,
        custodian: CustodianId,
    ) -> Option<String> {
        if at != custodian {
            return Some(format!(
                "the file is from custodian {}, and the booking is proposed at another",
                custodian.0
            ));
        }
        let reported = file.movements.iter().any(|m| same(reading, m));
        (!reported).then(|| "the bank's file reports no such movement".into())
    }
}

/// The kind of log entry a file leaves.
pub(super) const RECEIVED: &[u8] = b"received";

fn handle_of(args: &Value) -> Result<Handle, Refusal> {
    args.get("document")
        .and_then(Value::as_str)
        .and_then(Handle::parse)
        .ok_or_else(|| Refusal("`document` must be a source handle".into()))
}

/// The movement `args` asks for, if it asks for one.
fn which<'a>(args: &Value, file: &'a File) -> Result<Option<&'a Movement>, Refusal> {
    let Some(number) = super::arg_u64(args, "movement")? else {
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
