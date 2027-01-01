//! What the entries of a log are part of: a call made of others, a proposal
//! and what a person decided about it, a call to another vendor's server.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::CellId;
use laicai_flow::Tool;
use serde_json::Value;

use super::{entries, entry_or_none, event, position};
use crate::gateway::parts;

/// Written at a start after the machine went down in the middle of a call
/// that had more than one entry, when only some of them were kept.
pub(crate) const CUT_SHORT: &str = "cut short";

/// What a call was answered with, or that it was refused.
struct Ran {
    tool: String,
    /// Its arguments, as they were spelled.
    question: String,
    refused: bool,
}

impl Ran {
    fn of(event: &Value) -> Ran {
        let text = |name: &str| event[name].as_str().unwrap_or_default().to_owned();
        Ran {
            tool: text("tool"),
            question: text("question"),
            refused: event["event"] == "refused",
        }
    }

    fn arguments(&self) -> Value {
        serde_json::from_str(&self.question).unwrap_or_default()
    }

    /// Whether this can be the step that a plan or an overview has `written`.
    fn is(&self, tool: &Value, written: &Value) -> bool {
        !self.refused && *tool == self.tool && fits(tool, written, &self.arguments())
    }
}

/// Whether `asked` can be what became of the arguments `written` in a plan. A
/// reference to an earlier step can have become anything, and the gateway adds
/// the documents behind a booking to its `sources`.
fn fits(tool: &Value, written: &Value, asked: &Value) -> bool {
    if written.get("$from").is_some() {
        return true;
    }
    match (written, asked) {
        (Value::Object(written), Value::Object(asked)) => {
            let added = |key: &str| *tool == Tool::ProposeBooking.name() && key == "sources";
            let kept = |(key, value): (&String, &Value)| match (value, asked.get(key)) {
                (Value::Null, Some(Value::Array(_))) if added(key) => true,
                (Value::Array(written), Some(Value::Array(asked))) if added(key) => {
                    let mut both = written.iter().zip(asked);
                    written.len() <= asked.len() && both.all(|(w, a)| fits(&Value::Null, w, a))
                }
                (value, asked) => asked.is_some_and(|a| fits(&Value::Null, value, a)),
            };
            written.iter().all(kept)
                && asked
                    .keys()
                    .all(|key| written.contains_key(key) || added(key))
        }
        (Value::Array(written), Value::Array(asked)) => {
            let mut both = written.iter().zip(asked);
            written.len() == asked.len() && both.all(|(w, a)| fits(&Value::Null, w, a))
        }
        _ => written == asked,
    }
}

/// The calls that are made of others, and end with an entry of their own.
fn is_composed(event: &Value) -> bool {
    let of_others = [Tool::RunPlan, Tool::Overview].map(Tool::name);
    event["tool"]
        .as_str()
        .is_some_and(|tool| of_others.contains(&tool))
}

/// Whether an entry is the last word on a proposal, which then no longer
/// waits in the books.
fn settles(event: &Value) -> bool {
    event["event"] == "gave way"
        || event["event"] == "decision"
            && event["reservation"].is_u64()
            && matches!(event["decision"].as_str(), Some("posted" | "declined"))
}

/// Whether an entry is about a call to another vendor's server.
fn is_outside(event: &Value) -> bool {
    event["call"].is_u64() || event["released"].is_u64()
}

/// What began with what, as far as a log has been read.
#[derive(Default)]
pub(super) struct Flows {
    /// The entry that the last call began with, unless nothing more can
    /// belong to it. Calls do not overlap.
    call: Option<u64>,
    /// Who asked it, and for whom.
    whose: Option<(CellId, String)>,
    /// Whether that has had an answer. More can only follow in a call that
    /// is made of others.
    answered: bool,
    /// Whether more did follow, so that the entry of the whole has yet to
    /// come.
    in_a_plan: bool,
    /// What has run since the call began. A call made of others is one,
    /// once it is whole.
    ran: Vec<Ran>,
    /// What each client's proposals began with, by their numbers.
    proposed: BTreeMap<(CellId, u64), u64>,
    /// Those that were posted or declined.
    settled: BTreeSet<(CellId, u64)>,
    /// What calls to other vendors' servers began with and what they were,
    /// by the number of the entry that held or sent them.
    outside: BTreeMap<u64, (u64, Ran)>,
    /// Those of them that a person let go.
    let_go: BTreeSet<u64>,
}

impl Flows {
    /// Checks the entry that `event` says it is part of, and says if it
    /// names one. It `must` where it is part of one.
    pub(super) fn agree(
        &mut self,
        at: u64,
        cell: CellId,
        event: &Value,
        must: bool,
    ) -> Result<bool, String> {
        let flow = event["flow"].as_u64();
        let kind = event["event"].as_str().unwrap_or_default();
        let of_a_call = matches!(kind, "asked" | "refused" | "proposed");
        let began = if is_outside(event) {
            self.sent_before(event).map(|(began, _)| *began)
        } else if of_a_call {
            if self.answered && flow.is_none() {
                if must && self.in_a_plan {
                    return Err(format!(
                        "what began with {} says that it is a plan, and there is none \
                         before entry {at}",
                        entry_or_none(self.call)
                    ));
                }
                self.nothing_more();
            }
            self.call
        } else if kind == CUT_SHORT {
            self.unfinished()
        } else {
            let id = event["reservation"].as_u64();
            id.and_then(|id| self.proposed.get(&(cell, id)).copied())
        };
        // Whoever decides on what no longer waits is told so, and the server
        // has nothing left that says what it began with.
        let gone = kind == "decision"
            && event["decision"] == "denied"
            && (event["reservation"].as_u64())
                .is_some_and(|id| event["reason"] == format!("no reservation {id}"));
        if flow != began && ((must && !gone) || flow.is_some()) {
            return Err(format!(
                "entry {at} says that it is part of what began with {}, and that was {}",
                entry_or_none(flow),
                entry_or_none(began)
            ));
        }
        if must {
            self.fits_in(at, cell, event)?;
        }
        self.step(at, cell, event);
        Ok(flow.is_some())
    }

    /// Checks what an entry says against the others of its flow.
    fn fits_in(&self, at: u64, cell: CellId, event: &Value) -> Result<(), String> {
        let kind = event["event"].as_str().unwrap_or_default();
        let answers = kind == "asked" && (is_composed(event) || is_outside(event));
        let approves = matches!(
            event["decision"].as_str(),
            Some("posted" | "first_of_two" | "released")
        );
        let needs_one = answers || approves || kind == CUT_SHORT;
        if needs_one && event["flow"].is_null() {
            return Err(format!(
                "entry {at} does not say, or not rightly, what it is the end of"
            ));
        }
        let this = Ran::of(event);
        if is_outside(event) {
            let same = |(_, sent): &(u64, Ran)| {
                (&sent.tool, &sent.question) == (&this.tool, &this.question)
            };
            // What was refused is cut to a length, and is no answer.
            if matches!(kind, "asked" | "sent" | "decision")
                && !self.sent_before(event).is_some_and(same)
            {
                return Err(format!("entry {at} is about another call than it says"));
            }
            let held = event["released"].as_u64();
            if held.is_some_and(|held| !self.let_go.contains(&held)) {
                return Err(format!("entry {at} sends what nobody let go"));
            }
            return Ok(());
        }
        if matches!(kind, "asked" | "refused" | "proposed")
            && let (Some(_), Some((of, agent))) = (self.call, &self.whose)
            && (*of != cell || event["agent"] != **agent)
        {
            return Err(format!("entry {at} is part of what somebody else asked"));
        }
        let id = event["reservation"].as_u64();
        if kind == "decision"
            && event["decision"] != "denied"
            && id.is_some_and(|id| self.settled.contains(&(cell, id)))
        {
            return Err(format!("entry {at} decides what was decided before"));
        }
        if kind == "asked" && is_composed(event) {
            let agrees = if event["tool"] == Tool::RunPlan.name() {
                let plan = this.arguments();
                let steps = plan["steps"].as_array().map_or(&[][..], Vec::as_slice);
                let mut both = steps.iter().zip(&self.ran);
                steps.len() == self.ran.len()
                    && both.all(|(step, ran)| ran.is(&step["tool"], &step["arguments"]))
            } else {
                let parts = parts().map(|(tool, args)| (Value::from(tool.name()), args));
                let from = self.ran.len().checked_sub(parts.len());
                from.is_some_and(|from| {
                    let mut both = parts.iter().zip(&self.ran[from..]);
                    both.all(|((tool, args), ran)| ran.is(tool, args))
                })
            };
            if !agrees {
                return Err(format!("entry {at} is made of other steps than ran"));
            }
        }
        Ok(())
    }

    /// The call to another vendor's server that an entry is about.
    fn sent_before(&self, event: &Value) -> Option<&(u64, Ran)> {
        let call = event["call"].as_u64().or(event["released"].as_u64())?;
        self.outside.get(&call)
    }

    /// Takes note of an entry, whether or not it says what it should.
    fn step(&mut self, at: u64, cell: CellId, event: &Value) {
        let flow = event["flow"].as_u64();
        let start = flow.unwrap_or(at);
        let kind = event["event"].as_str().unwrap_or_default();
        let of_a_call = matches!(kind, "asked" | "refused" | "proposed") && !is_outside(event);
        if of_a_call {
            if flow.is_none() {
                self.nothing_more();
            }
            let agent = event["agent"].as_str().unwrap_or_default();
            self.whose = Some((cell, agent.to_owned()));
        }
        let id = event["reservation"].as_u64().map(|id| (cell, id));
        match kind {
            "held" | "sent" => drop(self.outside.insert(at, (start, Ran::of(event)))),
            CUT_SHORT => self.nothing_more(),
            "decision" if let Some(call) = event["call"].as_u64() => {
                if event["decision"] == "released" {
                    self.let_go.insert(call);
                } else {
                    self.let_go.remove(&call);
                }
            }
            "decision" | "gave way" => self.settled.extend(id.filter(|_| settles(event))),
            _ if !of_a_call => {}
            "proposed" => {
                self.in_a_plan |= self.answered;
                (self.call, self.answered) = (Some(start), false);
                if let Some(id) = id {
                    self.proposed.insert(id, start);
                    self.settled.remove(&id);
                }
            }
            // It is the last entry of its own call, also when a step was
            // refused, and the whole with it.
            _ if event["tool"] == Tool::RunPlan.name() => self.nothing_more(),
            // The other one ends its parts, and can be a step itself.
            "refused" if is_composed(event) => {
                (self.call, self.answered, self.in_a_plan) = (Some(start), true, false);
                self.ran.push(Ran::of(event));
            }
            _ if is_composed(event) => {
                let parts = parts().len();
                self.ran.truncate(self.ran.len().saturating_sub(parts));
                self.ran.push(Ran::of(event));
                self.in_a_plan = self.ran.len() > 1;
            }
            _ => {
                self.in_a_plan |= self.answered;
                (self.call, self.answered) = (Some(start), true);
                self.ran.push(Ran::of(event));
            }
        }
    }

    /// The entry that the last call began with, if it cannot have been all
    /// of that call.
    fn unfinished(&self) -> Option<u64> {
        self.call.filter(|_| self.in_a_plan || !self.answered)
    }

    /// `event` is the first that a version wrote which says what is part of
    /// what. What an older one left unfinished stays so.
    pub(super) fn newer_version(&mut self, event: &Value) {
        if event["flow"].as_u64() != self.call {
            self.nothing_more();
        }
    }

    fn nothing_more(&mut self) {
        (self.call, self.whose, self.answered, self.in_a_plan) = (None, None, false, false);
        self.ran.clear();
    }

    /// The books are older than the log: a crash or an operator took the last
    /// commands off them. What was decided since may wait again.
    pub(super) fn older_books(&mut self) {
        self.settled.clear();
    }
}

/// Whether a proposal was settled after the log last said where the journal
/// stands. A flush says that last, so this one was cut short, and the books
/// do not have what it settled.
pub(crate) fn settled_unvouched(archive: &[u8]) -> bool {
    let said = entries(archive)
        .filter(|(_, key, payload)| position(key, payload).is_some())
        .last();
    said.is_some_and(|(said, ..)| {
        entries(archive)
            .filter(|(at, ..)| *at > said)
            .filter_map(|(at, key, payload)| event(at, &key, payload))
            .any(|(_, event)| settles(&event))
    })
}

/// The client and the entry with which the last call in `archive` began, if
/// the archive has only part of it.
pub(crate) fn cut_short(archive: &[u8]) -> Option<(CellId, u64)> {
    let all: Vec<_> = entries(archive).collect();
    let mut tail = Vec::new();
    for (at, key, payload) in all.into_iter().rev() {
        if let Some((cell, event)) = event(at, &key, payload) {
            let first = event["flow"].is_null();
            tail.push((at, cell, event));
            if first {
                break;
            }
        }
    }
    let mut flows = Flows::default();
    for (at, cell, event) in tail.iter().rev() {
        flows.step(*at, *cell, event);
    }
    let began = flows.unfinished()?;
    Some((flows.whose?.0, began))
}
