//! What the books said before, said again.
//!
//! Two questions come up after the fact, and each has its own clock to
//! turn back.
//!
//! *What did we report for the end of March, back in April?* The book is
//! bitemporal: every movement carries the day it happened and the moment
//! the book learned of it. [`statement`] reads a client's cash and units
//! at one point on both clocks, so a figure that was restated since is
//! still there as it was.
//!
//! *Is this archived answer really what the books gave?* The archive
//! proves an answer was given. [`reproduce`] proves the rest: it rebuilds
//! the book from the journal as it stood at that moment, puts the same
//! question to a fresh gateway, and compares the two answers.
//!
//! Prices, rates and names are not in the journal. They come from the
//! office, which the caller supplies as it was; an answer worked out from
//! other prices does not reproduce, and that is the finding. Prices that
//! came as files while the server ran are in the log, each file's with
//! the file, and [`files_before`] gives the office those that had come
//! by the time an answer was given.

use laicai_book::store::StoreError;
use laicai_book::{Command, Ledger, PagedBook, code};
use laicai_core::{AccountId, CellId, CustodianId, Digest, canon};
use laicai_flow::{Grant, Policy, Tool};
use laicai_gate::chart;
use laicai_seal::archive::{Frame, frames};
use serde_json::{Value, json};

use crate::gateway::{Gateway, Keys, Refusal, question_key};
use crate::world::World;

/// One balance of a client: cash at a bank, or units of a holding there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// The account.
    pub account: AccountId,
    /// What it counts: a currency, or an instrument's units.
    pub ledger: Ledger,
    /// Who keeps it.
    pub custodian: CustodianId,
    /// The balance on the day asked about, as known at the moment asked
    /// about, in minor or micro units.
    pub then: i128,
    /// The balance on the same day, as known now. Where the two differ,
    /// the past was restated in between.
    pub now: i128,
}

/// The cash and units of `cell` at the end of the day `on` (`yyyymmdd`),
/// counting only what `book` had learned when its clock read `known_at`.
///
/// The clock reads the stamp the next movement will get, and an answer's
/// `as_of` is such a reading. So what was known then is what was stamped
/// before it, and nothing booked later can join in. That holds once the
/// clock has read `known_at`; a moment still ahead of it can change. Lines
/// that are nothing on both counts are left out.
///
/// # Errors
///
/// History on the disk could not be read.
pub fn statement(
    book: &PagedBook,
    cell: CellId,
    on: u32,
    known_at: u64,
) -> Result<Vec<Line>, StoreError> {
    let mut lines = Vec::new();
    for a in book.memory().accounts_between(chart::of(cell)) {
        if a.code != code::CASH && a.code != code::POSITION {
            continue;
        }
        let then = match known_at.checked_sub(1) {
            Some(last) => book.credit_balance_as_of(a.id, on, last)?,
            None => 0,
        };
        let now = book.credit_balance_as_of(a.id, on, u64::MAX)?;
        if then != 0 || now != 0 {
            lines.push(Line {
                account: a.id,
                ledger: a.ledger,
                custodian: chart::custodian_of(a.id),
                then,
                now,
            });
        }
    }
    Ok(lines)
}

/// A question an agent asked, spelled out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The client it was about.
    pub cell: CellId,
    /// The tool that was called.
    pub tool: Tool,
    /// The arguments it was called with.
    pub arguments: Value,
}

impl Question {
    /// The question an "asked" event in the log records.
    pub fn logged(event: &[u8]) -> Option<Question> {
        let event: Value = serde_json::from_slice(event).ok()?;
        (event["event"] == "asked").then_some(())?;
        Some(Question {
            cell: CellId(u32::try_from(event["cell"].as_u64()?).ok()?),
            tool: Tool::from_name(event["tool"].as_str()?)?,
            arguments: serde_json::from_str(event["question"].as_str()?).ok()?,
        })
    }

    /// Whether this is the question an archived entry with `key` answers.
    /// The key is a hash of client, tool and arguments, so the archive can
    /// confirm a question whoever spells it out.
    pub fn is(&self, key: &Digest) -> bool {
        canon::to_string(&self.arguments)
            .is_ok_and(|arguments| question_key(self.cell, self.tool, &arguments) == *key)
    }
}

/// An answer as the archive holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Archived<'a> {
    /// What the question hashes to; see [`Question::is`].
    pub key: Digest,
    /// The bytes that were served.
    pub payload: &'a [u8],
    /// The entry logged just before it, which says what was asked.
    pub before: Option<&'a [u8]>,
    /// When its own head says it was signed, by the machine's clock.
    pub signed_at: u64,
    /// The latest time any head had been signed at by then. The book had
    /// reached it, and may have been further: a machine's clock can be set
    /// back between two runs of a server, and not every request that moves
    /// the book signs a head.
    pub at: u64,
}

/// Entry number `index` of an archive that has passed its audit.
pub fn archived(archive: &[u8], index: u64) -> Option<Archived<'_>> {
    let mut entries = 0;
    let mut at = 0;
    let (mut found, mut before) = (None, None);
    for (_, frame) in frames(archive).flatten() {
        match frame {
            Frame::Entry { key, payload } => {
                if entries == index {
                    found = Some((key, payload, before));
                }
                before = Some(payload);
                entries += 1;
            }
            Frame::Head { head, .. } => {
                at = at.max(head.head.issued_at);
                if let Some((key, payload, before)) = found {
                    return Some(Archived {
                        key,
                        payload,
                        before,
                        signed_at: head.head.issued_at,
                        at,
                    });
                }
            }
        }
    }
    None
}

/// Gives `office` what files brought it before entry `index` of `archive`
/// was written, prices and what funds hold, in the order they came. The
/// archive has passed its audit.
///
/// # Errors
///
/// The filings among them and the office file cannot both stand.
pub fn files_before(archive: &[u8], index: u64, office: &mut World) -> Result<(), String> {
    let entries = frames(archive)
        .flatten()
        .filter_map(|(_, frame)| match frame {
            Frame::Entry { key, payload } => Some((key, payload)),
            Frame::Head { .. } => None,
        });
    let mut filings = crate::gateway::Filings::default();
    for (at, (key, payload)) in (0..index).zip(entries) {
        crate::gateway::file_logged(office, &mut filings, &key, at, payload);
    }
    filings.stand(office)
}

/// What asking again came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Again {
    /// The books as they stood give the same answer.
    Same {
        /// How many commands of the journal had been applied.
        commands: usize,
        /// What in the answer was left out of the comparison, because it
        /// describes the run and not the books. Empty if nothing was.
        except: &'static [&'static str],
        /// Whether the book had already moved past the moment the answer
        /// was signed at. The machine's clock had been set back, or the
        /// answer is not from when its signature says.
        late: bool,
    },
    /// They give another one, at every moment the answer could be from.
    Different {
        /// The answer at the last of those moments, or why there was none.
        instead: Result<Value, Refusal>,
    },
    /// The journal never reached the moment the answer was given.
    TooEarly,
    /// The answer depends on what else its session had been told, or the
    /// call was a proposal and not a question. The books alone cannot
    /// repeat it.
    NotFromTheBooks,
}

/// The part of `tool`'s answer that describes the run it was given in,
/// or `None` if the books alone do not decide the answer.
fn beside_the_books(tool: Tool) -> Option<&'static [&'static str]> {
    match tool {
        Tool::Nav
        | Tool::Custody
        | Tool::Reconcile
        | Tool::PrivateAssets
        | Tool::Overview
        | Tool::Breakdown
        | Tool::CheckTrade => Some(&[]),
        // Whether the view was updated or rebuilt to answer, and how
        // much of what was kept had to be done again.
        Tool::Exposure | Tool::Performance => Some(&["refresh"]),
        // Handles are numbered in the order texts were first shown, and
        // which notices and files had come by then is not in the journal.
        Tool::Transactions => Some(&["memo", "documents"]),
        Tool::ProposeBooking
        | Tool::VerifyClaims
        | Tool::Calculate
        | Tool::ReadDocument
        | Tool::RunPlan => None,
    }
}

/// Puts `question` to the books as they stood when an answer was given
/// at `issued_at` (see [`Archived::at`]), and compares the result with `answer`.
///
/// `office` supplies everything but the book; `commands` is the whole
/// journal. A server lets its book catch up with the clock before every
/// answer, so the answer was given after the journal reached `issued_at`
/// and before anything a later request brought. Several requests can share
/// a second; each state the book passed through in it is tried.
///
/// The book can have been ahead of `issued_at`. An answer with an `as_of`
/// says where the book was, and is looked for there. For one without, the
/// later states are tried too, and a match among them is marked `late`.
///
/// # Errors
///
/// None while the book it builds is in memory, as it is.
pub fn reproduce(
    office: World,
    commands: &[Command],
    question: &Question,
    issued_at: u64,
    answer: &Value,
    keys: &Keys,
) -> Result<Again, StoreError> {
    let Some(except) = beside_the_books(question.tool) else {
        return Ok(Again::NotFromTheBooks);
    };
    // A bank's file is not in the journal either.
    if question.tool == Tool::Reconcile && question.arguments.get("document").is_some() {
        return Ok(Again::NotFromTheBooks);
    }
    let grant = Grant::new("auditor", question.cell, &Tool::ALL, u64::MAX, 0);
    let mut world = office;
    world.book = PagedBook::default();
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), keys);
    let as_of = answer.get("as_of").and_then(Value::as_u64);
    let reading = as_of.map_or(issued_at, |as_of| as_of.max(issued_at));
    gateway.set_time(reading);

    let mut given = answer.clone();
    set_aside(&mut given, except);
    let earlier = before_short_answers(question.tool, &given);
    if earlier {
        in_one_order(&mut given);
    }
    let mut last = Again::TooEarly;
    let mut late = false;
    for (i, command) in commands.iter().enumerate() {
        if matches!(command, Command::Expire { now } if *now > reading) {
            if as_of.is_some() && gateway.book().clock() >= reading {
                break;
            }
            late = true;
        }
        gateway.execute(command.clone())?;
        if gateway.book().clock() < reading {
            continue;
        }
        let instead = if earlier {
            as_before(&mut gateway, question.tool)
        } else {
            gateway
                .call(question.tool, &question.arguments)
                .map(|mut result| result["data"].take())
        };
        if let Ok(data) = &instead {
            let mut data = data.clone();
            as_it_was_said(question.tool, &given, &mut data);
            set_aside(&mut data, except);
            if data == given {
                return Ok(Again::Same {
                    commands: i + 1,
                    except,
                    late,
                });
            }
        }
        if !late || last == Again::TooEarly {
            last = Again::Different { instead };
        }
    }
    Ok(last)
}

/// Whether `answer` is a `nav` or a `custody` from before they answered
/// briefly: it lists every position and counts none.
fn before_short_answers(tool: Tool, answer: &Value) -> bool {
    match tool {
        Tool::Nav => answer.get("held").is_none(),
        Tool::Custody => answer["custodians"]
            .as_array()
            .is_some_and(|banks| banks.iter().any(|bank| bank.get("held").is_none())),
        _ => false,
    }
}

/// What `tool` says now, put the way it was said before the short
/// answers: every position, a page at a time until all are in, and
/// without the count or `nav`'s `holdings`. The order then was the office
/// file's, which an answer does not carry, so both sides are sorted.
fn as_before(gateway: &mut Gateway, tool: Tool) -> Result<Value, crate::gateway::Refusal> {
    let mut page = |skip: usize| {
        gateway
            .call(tool, &serde_json::json!({ "top": 200, "skip": skip }))
            .map(|mut result| result["data"].take())
    };
    let mut whole = page(0)?;
    for skip in (200..).step_by(200) {
        let mut next = page(skip)?;
        let mut more = false;
        for (list, rest) in lists(&mut whole).into_iter().zip(lists(&mut next)) {
            more |= !rest.is_empty();
            list.append(rest);
        }
        if !more {
            break;
        }
    }
    let strip = |row: &mut Value, names: &[&str]| {
        if let Some(fields) = row.as_object_mut() {
            fields.retain(|key, _| !names.contains(&key.as_str()));
        }
    };
    strip(&mut whole, &["held", "holdings"]);
    let banks = whole.get_mut("custodians").and_then(Value::as_array_mut);
    for bank in banks.into_iter().flatten() {
        strip(bank, &["held"]);
    }
    in_one_order(&mut whole);
    Ok(whole)
}

/// The lists of positions in a `nav` or a `custody`.
fn lists(answer: &mut Value) -> Vec<&mut Vec<Value>> {
    let Some(fields) = answer.as_object_mut() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (key, value) in fields {
        match (key.as_str(), value) {
            ("positions", Value::Array(list)) => found.push(list),
            ("custodians", Value::Array(banks)) => {
                found.extend(
                    banks
                        .iter_mut()
                        .filter_map(|bank| match &mut bank["positions"] {
                            Value::Array(list) => Some(list),
                            _ => None,
                        }),
                );
            }
            _ => {}
        }
    }
    found
}

fn in_one_order(answer: &mut Value) {
    for list in lists(answer) {
        list.sort_by(|a, b| a["isin"].as_str().cmp(&b["isin"].as_str()));
    }
}

/// A `performance` answered before the days were kept does not say how
/// they were brought forward. What is asked again to hold against it
/// does, and that part is left out: it was about the run and not about
/// the books then as well.
fn as_it_was_said(tool: Tool, given: &Value, again: &mut Value) {
    if tool == Tool::Performance
        && given.get("refresh").is_none()
        && let Some(fields) = again.as_object_mut()
    {
        fields.remove("refresh");
    }
}

/// Blanks the fields `names` wherever they stand in `value`. They have to
/// be there on both sides still: only what they say is set aside.
fn set_aside(value: &mut Value, names: &[&str]) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if names.contains(&key.as_str()) {
                    *inner = json!("");
                } else {
                    set_aside(inner, names);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| set_aside(item, names)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{Tool, as_it_was_said, set_aside};
    use serde_json::json;

    #[test]
    fn an_answer_from_before_the_days_were_kept_is_held_against_what_it_said() {
        let again = json!({ "return_percent": "0.06", "refresh": { "way": "first" } });
        // An older answer has no `refresh`, and is not asked for one.
        let old = json!({ "return_percent": "0.06" });
        let mut now = again.clone();
        as_it_was_said(Tool::Performance, &old, &mut now);
        set_aside(&mut now, &["refresh"]);
        assert_eq!(now, old);
        // A newer one has, and only what it says there is set aside.
        let (mut new, mut now) = (
            json!({ "return_percent": "0.06", "refresh": "kept" }),
            again,
        );
        as_it_was_said(Tool::Performance, &new, &mut now);
        set_aside(&mut now, &["refresh"]);
        set_aside(&mut new, &["refresh"]);
        assert_eq!(now, new);
        // Another tool's missing field is a difference still.
        let mut other = json!({ "total": "1.00", "refresh": "delta" });
        as_it_was_said(Tool::Exposure, &json!({ "total": "1.00" }), &mut other);
        assert!(other.get("refresh").is_some());
    }
}
