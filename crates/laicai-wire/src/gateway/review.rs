//! What waits for a person, and what they decide.

use std::collections::BTreeMap;

use laicai_book::{Book, PendingState, Transfer};
use laicai_core::{CellId, Digest};
use laicai_flow::Actor;
use laicai_gate as gate;
use laicai_gate::Reserved;
use serde_json::{Value, json};

use super::{Gateway, MAX_REASON, Refusal, evidence, same_person, shape, unreadable};

/// What became of a person's decision.
pub(super) enum Settled {
    Posted,
    Declined,
    /// It takes two people, and this was the first.
    FirstOfTwo,
    /// Nothing happened: there is something the approver did not look at.
    LookFirst,
}

/// The kind of log entry a decision leaves, and how it names a first
/// approval of two.
pub(super) const DECISION: &[u8] = b"decision";

pub(super) const FIRST_OF_TWO: &str = "first_of_two";

/// What a person hears who approves what completes or repeats something, or
/// may, and does not say that they looked.
const LOOK_FIRST: &str = "not allowed: look at `completes` in the list of what waits, which is what this would complete or repeat among the client's own payments and bookings as they are now, then approve it as reviewed";

/// A reservation, and what its reviewer is shown.
pub(super) struct Waiting {
    pub(super) held: Held,
    pub(super) brief: Value,
    /// The entry of the log that what led to it began with.
    pub(super) flow: Option<u64>,
    /// Who approved it first, where it takes two.
    pub(super) first: Option<First>,
    /// Who approved it without looking at what it completes, and was asked
    /// to look first.
    pub(super) unread: Vec<String>,
    /// What it completes, as last listed for each person, by their name. The
    /// agent can change that with another proposal, after they looked and
    /// before they decide.
    pub(super) shown: BTreeMap<String, Option<Value>>,
}

/// The first approval of a payment that takes two.
#[derive(Clone, Debug)]
pub(super) struct First {
    pub(super) by: String,
    /// What it completed when they approved it. Had they seen something
    /// else, they might not have.
    pub(super) saw: Option<Value>,
}

impl Waiting {
    /// Nobody has seen or decided anything yet.
    pub(super) fn new(held: Held, brief: Value, flow: Option<u64>) -> Waiting {
        Waiting {
            held,
            brief,
            flow,
            first: None,
            unread: Vec::new(),
            shown: BTreeMap::new(),
        }
    }

    /// The first approval, if it still counts for a payment that by now
    /// completes `completes`. It was of what that person was shown. If it is
    /// something else since, whoever approves next is the first to know.
    pub(super) fn approved_first(&self, completes: Option<&Value>) -> Option<&First> {
        (self.first.as_ref()).filter(|first| completes.is_none() || first.saw.as_ref() == completes)
    }
}

pub(super) enum Held {
    /// A proposal, which a person may post or decline.
    Known(Box<Reserved>),
    /// Money the book holds for a proposal the log cannot account for. It
    /// can be let go and nothing else.
    Unexplained(Vec<Transfer>),
}

impl Held {
    pub(super) fn is_open(&self, book: &Book) -> bool {
        match self {
            Held::Known(reserved) => reserved.is_open(book),
            Held::Unexplained(legs) => legs
                .iter()
                .any(|leg| book.pending_state(leg.id) == Some(PendingState::Open)),
        }
    }
}

impl Gateway {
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
    pub(crate) fn decide_in(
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
        let flow = waiting.and_then(|w| w.flow);
        let shaped_by = waiting.and_then(|w| w.brief.get("shaped_by").cloned());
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
        // never listed.
        found.add_to(&mut event);
        if !seen && let Some(completes) = event.as_object_mut().and_then(|e| e.remove("completes"))
        {
            event["completes_not_shown"] = completes;
        }
        if let Some(shaped_by) = shaped_by {
            event["shaped_by"] = shaped_by;
        }
        if !unread.is_empty() {
            event["approved_unread_by"] = json!(unread);
        }
        self.flow = flow;
        self.record(cell, DECISION, event);
        self.flow = None;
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

    pub(super) fn resolve(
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

    /// Adds to `brief` what the evidence showed that a reviewer has to
    /// know: that a bank reported the movement, or why it takes two of
    /// them and where the notice wants the money sent.
    pub(super) fn for_the_reviewers(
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
            brief["notice"] = json!(paid.notice.map(|notice| self.written(notice).to_string()));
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
}
