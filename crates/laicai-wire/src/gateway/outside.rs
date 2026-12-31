//! What the gateway does for calls that go to other vendors' servers. The
//! books have no part in them; the log, the clock and the list of what may
//! not be repeated do.

use std::collections::{BTreeMap, VecDeque};

use laicai_core::{CellId, Digest, Domain};
use laicai_flow::{Grant, Influence};
use laicai_seal::Receipt;
use serde_json::{Value, json};

use super::{Gateway, MAX_QUESTION};
use crate::guard::{self, Scrubber};

/// What a day is, in the unit of the host's clock.
const DAY: u64 = 24 * 60 * 60;

/// What went to each server for each client in the last day and nobody saw
/// first: when, and how many bytes. A call counts from the moment it is let
/// go, whether or not it arrived.
#[derive(Debug, Default)]
pub(super) struct Sent(BTreeMap<(CellId, String), VecDeque<(u64, u64)>>);

impl Sent {
    fn add(&mut self, cell: CellId, server: &str, at: u64, bytes: u64) {
        let sent = self.0.entry((cell, server.to_owned())).or_default();
        sent.push_back((at, bytes));
        while sent
            .front()
            .is_some_and(|(then, _)| at >= then.saturating_add(DAY))
        {
            sent.pop_front();
        }
    }

    fn since(&self, cell: CellId, server: &str, now: u64) -> u64 {
        let sent = self.0.get(&(cell, server.to_owned())).into_iter().flatten();
        sent.filter(|(then, _)| now < then.saturating_add(DAY))
            .map(|(_, bytes)| *bytes)
            .fold(0, u64::saturating_add)
    }

    /// Counts what the log says was sent, unless a person had let it go.
    pub(super) fn recall(&mut self, cell: CellId, event: &Value) {
        if let (Some(tool), Some(question), Some(at), None) = (
            event["tool"].as_str(),
            event["question"].as_str(),
            event["at"].as_u64(),
            event.get("released"),
        ) && let Some((server, _)) = tool.split_once("__")
        {
            self.add(cell, server, at, (tool.len() + question.len()) as u64);
        }
    }
}

impl Gateway {
    /// How many bytes went to `server` for `cell` in the day before `now`
    /// that no person saw first.
    pub(crate) fn sent_outside(&self, cell: CellId, server: &str, now: u64) -> u64 {
        self.sent.since(cell, server, now)
    }

    pub(crate) fn count_outside(&mut self, cell: CellId, server: &str, now: u64, bytes: u64) {
        self.sent.add(cell, server, now, bytes);
    }

    pub(crate) fn scrubber(&self) -> &Scrubber {
        &self.scrubber
    }

    /// Puts something that happened to a call on the record, and returns
    /// its place there. `more` says what is particular to the event, and
    /// `began` with which entry the call began, if with an earlier one.
    pub(crate) fn note_outside(
        &mut self,
        event: &str,
        grant: &Grant,
        tool: &str,
        question: &str,
        began: Option<u64>,
        more: Value,
    ) -> u64 {
        let place = self.log.len();
        let mut entry = json!({
            "event": event, "agent": grant.agent, "cell": grant.cell.0, "tool": tool,
            "question": question, "at": self.now,
        });
        if let (Some(entry), Value::Object(more)) = (entry.as_object_mut(), more) {
            entry.extend(more);
        }
        self.record_part(began, grant.cell, event.as_bytes(), entry);
        place
    }

    /// [`Self::note_outside`] for a call that was turned down. A reason or
    /// a question can be as long as its author likes; the record is not.
    /// `held` is the call that a person has or had to see, if it was that.
    pub(crate) fn refuse_outside(
        &mut self,
        grant: &Grant,
        tool: &str,
        question: &str,
        held: Option<u64>,
        why: &str,
    ) {
        let tool: String = tool.chars().take(crate::proxy::MAX_NAME).collect();
        let question: String = question.chars().take(MAX_QUESTION).collect();
        let mut more = json!({ "reason": why });
        if let Some(held) = held {
            more["call"] = json!(held);
        }
        self.note_outside("refused", grant, &tool, &question, held, more);
    }

    /// Notes that a server's definition of `tool` is not the approved one.
    /// It concerns no client in particular.
    pub(crate) fn note_changed(&mut self, tool: &str, now_pinned: &str) {
        let event = json!({
            "event": "changed", "tool": tool, "pin": now_pinned, "at": self.now,
        });
        self.record(CellId(u32::MAX), b"changed", event);
    }

    /// Remembers that `agent` has heard what the server that `tool` belongs
    /// to had to say.
    pub(super) fn heard(&mut self, agent: &str, tool: &str) {
        let server = tool.split_once("__").map(|(server, _)| server.to_owned());
        let by = server.map_or(Influence::Unnamed, Influence::Server);
        let heard = self.told_outside.entry(agent.to_owned()).or_default();
        heard.insert(by);
    }

    /// Logs a server's answer behind the question it answers, `call` being
    /// the place where the question was logged when it was sent, and `began`
    /// where it was held before that, or the same.
    pub(crate) fn seal_outside(
        &mut self,
        grant: &Grant,
        tool: &str,
        question: &str,
        (began, call): (u64, u64),
        payload: &str,
    ) -> Receipt {
        // What the agent proposes from now on says so.
        self.heard(&grant.agent, tool);
        let salt = guard::client_salt(&self.pseudonyms, grant.cell);
        let asked = json!({
            "event": "asked", "agent": grant.agent, "cell": grant.cell.0, "tool": tool,
            "question": question, "call": call, "at": self.now, "under": salt,
        });
        self.record_part(Some(began), grant.cell, b"asked", asked);
        let key = outside_key(grant.cell, tool, question, Some(&salt));
        // The vendor took longer than a signature does.
        let place = self.append(key, payload.as_bytes());
        let said = laicai_seal::log::leaf(&key, payload.as_bytes());
        self.owe(key, said, place);
        self.sign();
        self.made
            .remove(&place)
            .expect("the entry was just appended and signed")
    }
}

/// What the answer of another vendor's server is filed under in the log.
pub(crate) fn outside_key(cell: CellId, tool: &str, question: &str, salt: Option<&str>) -> Digest {
    let cell = cell.0.to_le_bytes();
    let mut parts = vec![
        &b"proxied"[..],
        &cell[..],
        tool.as_bytes(),
        question.as_bytes(),
    ];
    parts.extend(salt.map(str::as_bytes));
    Domain::Receipt.hash_parts(&parts)
}
