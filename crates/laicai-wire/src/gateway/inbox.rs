//! What the banks send, taken in while the server runs.
//!
//! A bank's file is filed as a document of the client whose account it
//! names, exactly as it came, and nothing is booked for it. From there it
//! is used as a notice is: `reconcile` holds a statement of holdings or
//! of cash against the book, `read_document` says what movements a file
//! reports, and a plan proposes the booking for one of them without its
//! figures passing through the agent. The gate then holds the proposal
//! against the file once more: it has to be a movement the file reports,
//! whole, at the bank whose account it names, and not one that was
//! proposed before.
//!
//! A file is known by its digest. The same bytes arriving again, under
//! any name, change nothing.

use laicai_book::PendingState;
use laicai_core::{CellId, Currency, CustodianId, Digest, Domain, Money, TransferId, Units};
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
            self.record(cell, RECEIVED, &event);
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
        if !self.received.contains(&digest_of(sealed.value())) {
            return Ok(None);
        }
        let Ok(file) = bank::read(sealed.value()) else {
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
    /// movement the file reports, whole, and one nobody has proposed
    /// before unless that proposal came to nothing. Gives the movement's
    /// mark, or what the agent is told.
    pub(super) fn against_file(
        &self,
        reading: &Value,
        at: CustodianId,
        file: &File,
        custodian: CustodianId,
    ) -> Result<Digest, String> {
        if at != custodian {
            return Err(format!(
                "the file is from custodian {}, and the booking is proposed at another",
                custodian.0
            ));
        }
        let Some(movement) = file.movements.iter().flatten().find(|m| same(reading, m)) else {
            return Err("the bank's file reports no such movement".into());
        };
        let cell = self.session.grant.cell;
        let mark = mark_of(cell, custodian, movement);
        match self.proposed_from.get(&mark) {
            Some(earlier) if self.still_proposed(cell, *earlier) => Err(format!(
                "the bank reports this movement once, and proposal {earlier} is of it"
            )),
            _ => Ok(mark),
        }
    }

    /// Whether proposal `id` of `cell` still waits or was booked: not
    /// declined and not lapsed.
    fn still_proposed(&self, cell: CellId, id: u64) -> bool {
        let first = TransferId((u128::from(cell.0) << 80) | (u128::from(id) << 16) | 1);
        matches!(
            self.book().pending_state(first),
            Some(PendingState::Open | PendingState::Posted)
        )
    }

    /// Notes that proposal `id` is of the movement with `mark`.
    pub(super) fn proposed_of(&mut self, mark: Digest, id: u64) {
        self.proposed_from.insert(mark, id);
    }
}

/// The kind of log entry a file leaves.
pub(super) const RECEIVED: &[u8] = b"received";

fn digest_of(text: &str) -> Digest {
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
