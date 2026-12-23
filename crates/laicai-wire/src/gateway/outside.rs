//! What the gateway does for calls that go to other vendors' servers.
//!
//! The books have no part in such a call. The log, the clock and the list
//! of what may not be repeated do, and there is one of each.

use laicai_core::{CellId, Domain};
use laicai_flow::Grant;
use laicai_seal::{Receipt, archive};
use serde_json::{Value, json};

use super::{Gateway, MAX_QUESTION};
use crate::guard::Scrubber;

impl Gateway {
    pub(crate) fn scrubber(&self) -> &Scrubber {
        &self.scrubber
    }

    /// Notes whether the agent being served has heard from another
    /// vendor's server. What it proposes then says so.
    pub(crate) fn heard_outside(&mut self, heard: bool) {
        self.session.outside |= heard;
    }

    /// Puts something that happened to a call on the record, and returns
    /// its place there. `more` says what is particular to the event.
    pub(crate) fn note_outside(
        &mut self,
        event: &str,
        grant: &Grant,
        tool: &str,
        question: &str,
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
        self.record(grant.cell, event.as_bytes(), &entry);
        place
    }

    /// [`Self::note_outside`] for a call that was turned down. A reason or
    /// a question can be as long as its author likes; the record is not.
    pub(crate) fn refuse_outside(&mut self, grant: &Grant, tool: &str, question: &str, why: &str) {
        let tool: String = tool.chars().take(crate::proxy::MAX_NAME).collect();
        let question: String = question.chars().take(MAX_QUESTION).collect();
        self.note_outside("refused", grant, &tool, &question, json!({ "reason": why }));
    }

    /// Notes that a server's definition of `tool` is not the approved one.
    /// It concerns no client in particular.
    pub(crate) fn note_changed(&mut self, tool: &str, now_pinned: &str) {
        let event = json!({
            "event": "changed", "tool": tool, "pin": now_pinned, "at": self.now,
        });
        self.record(CellId(u32::MAX), b"changed", &event);
    }

    /// Logs a server's answer behind the question it answers, `call` being
    /// the place where the question was logged when it was sent.
    pub(crate) fn seal_outside(
        &mut self,
        grant: &Grant,
        tool: &str,
        question: &str,
        call: u64,
        payload: &str,
    ) -> Receipt {
        let asked = json!({
            "event": "asked", "agent": grant.agent, "cell": grant.cell.0, "tool": tool,
            "question": question, "call": call, "at": self.now,
        });
        self.note(grant.cell, b"asked", &asked);
        let key = Domain::Receipt.hash_parts(&[
            b"proxied",
            &grant.cell.0.to_le_bytes(),
            tool.as_bytes(),
            question.as_bytes(),
        ]);
        let index = self.log.append(key, payload.as_bytes());
        archive::write_entry(&mut self.archive, &key, payload.as_bytes());
        archive::write_head(&mut self.archive, &self.log.sign(self.now));
        self.log
            .receipt(index)
            .expect("the entry was just appended and signed")
    }
}
