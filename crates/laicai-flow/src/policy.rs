//! The Cedar policy, and the one function that asks it questions.
//!
//! The rules are in `.cedar` files because their owners are in compliance,
//! not engineering. A deployment may replace `policies/default.cedar`;
//! nothing lifts what `policies/floor.cedar` forbids.

use std::str::FromStr;

use cedar_policy::{
    Authorizer, Context, Decision, Entities, EntityUid, PolicySet, Request, RestrictedExpression,
    Schema, ValidationMode, Validator,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use laicai_core::CellId;
use serde_json::json;

use crate::Influence;

pub mod prove;

/// Who is asking.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Actor {
    /// An AI agent, bound to one cell by its capability.
    Agent {
        /// The agent's name.
        id: String,
        /// Its one cell.
        cell: CellId,
    },
    /// An adviser or operator.
    Human {
        /// The person's login.
        id: String,
        /// The cells they serve.
        cells: Vec<CellId>,
    },
}

/// What they want to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    /// Read the net asset value.
    ReadNav,
    /// Read look-through exposures.
    ReadExposure,
    /// Read transactions (memos sealed).
    ReadTransactions,
    /// Check claims against facts.
    VerifyClaims,
    /// Read what each custodian keeps, or hold a statement against it.
    ReadCustody,
    /// Read commitments to private holdings and what they have returned.
    ReadPrivate,
    /// Read measured returns.
    ReadPerformance,
    /// Test a trade against the guidelines. Nothing is placed.
    CheckTrade,
    /// Try bookings on a copy of the accounts. Nothing is proposed.
    WhatIf,
    /// Do arithmetic on served figures.
    Calculate,
    /// Have the gateway read a sealed document. The actor is shown what
    /// kind of thing was found, never the words or the figures.
    ReadDocument,
    /// Propose a booking.
    ProposeBooking,
    /// Post a reviewed booking to the ledger.
    PostBooking,
    /// Open a sealed memo.
    RevealMemo,
}

impl Action {
    /// Every action, reads first.
    pub const ALL: [Action; 14] = [
        Action::ReadNav,
        Action::ReadExposure,
        Action::ReadCustody,
        Action::ReadPrivate,
        Action::ReadTransactions,
        Action::ReadPerformance,
        Action::ReadDocument,
        Action::CheckTrade,
        Action::WhatIf,
        Action::Calculate,
        Action::VerifyClaims,
        Action::ProposeBooking,
        Action::PostBooking,
        Action::RevealMemo,
    ];

    /// The action's name in a policy.
    pub const fn name(self) -> &'static str {
        match self {
            Action::ReadNav => "read_nav",
            Action::ReadExposure => "read_exposure",
            Action::ReadTransactions => "read_transactions",
            Action::VerifyClaims => "verify_claims",
            Action::ReadCustody => "read_custody",
            Action::ReadPrivate => "read_private",
            Action::ReadPerformance => "read_performance",
            Action::CheckTrade => "check_trade",
            Action::WhatIf => "what_if",
            Action::Calculate => "calculate",
            Action::ReadDocument => "read_document",
            Action::ProposeBooking => "propose_booking",
            Action::PostBooking => "post_booking",
            Action::RevealMemo => "reveal_memo",
        }
    }
}

/// Facts about the request that the policy may weigh.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Circumstances {
    /// For posting: who proposed the booking.
    pub proposer: Option<Actor>,
    /// Whose untrusted text had a part in any input to the action.
    pub shaped_by: BTreeSet<Influence>,
    /// Whether a human has looked at the untrusted inputs.
    pub reviewed: bool,
}

/// The policy's answer, with the policies that decided it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Allowed or not.
    pub allowed: bool,
    /// `@id`s of the deciding policies: the permits on allow, the forbids on
    /// deny. Empty on a deny means nothing permitted it.
    pub because: Vec<String>,
}

/// A loaded policy set.
#[derive(Debug)]
pub struct Policy {
    set: PolicySet,
    authorizer: Authorizer,
    /// Verdicts already reached. The policy set never changes after load
    /// and a verdict depends on nothing but the question, so the same
    /// question need not be put to Cedar twice.
    asked: Mutex<BTreeMap<Question, Verdict>>,
}

type Question = (Actor, Action, CellId, Circumstances);

/// Verdicts remembered at most. A gateway serves one grant and asks a
/// handful of distinct questions; the cap only stops a caller who varies
/// the question on purpose from growing the map.
const REMEMBERED: usize = 256;

/// The policy text could not be loaded.
#[derive(Debug)]
pub struct PolicyError(String);

impl core::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PolicyError {}

const DEFAULT: &str = include_str!("../policies/default.cedar");
const FLOOR: &str = include_str!("../policies/floor.cedar");
const SCHEMA: &str = include_str!("../policies/laicai.cedarschema");

impl Policy {
    /// The policy shipped with laicai.
    pub fn shipped() -> Policy {
        Policy::with_rules(DEFAULT).expect("the shipped policy parses; a test holds it to that")
    }

    /// The rules of the shipped policy, as a deployment would start from
    /// to write its own.
    pub fn shipped_rules() -> &'static str {
        DEFAULT
    }

    /// A deployment's own `rules`, on top of the ones that hold everywhere.
    /// What they do not permit is refused, and they cannot permit an agent
    /// to post, anyone to reach a client who is not theirs, or anyone to
    /// approve their own proposal.
    ///
    /// # Errors
    ///
    /// The text is not Cedar, or speaks of what does not exist here.
    pub fn with_rules(rules: &str) -> Result<Policy, PolicyError> {
        // On their own first, so that an error is about the file as given.
        Policy::parse(rules)?;
        Policy::parse(&format!("{FLOOR}\n{rules}"))
    }

    /// Parses Cedar policy text and nothing besides.
    pub fn parse(text: &str) -> Result<Policy, PolicyError> {
        let set = PolicySet::from_str(text).map_err(|e| PolicyError(e.to_string()))?;
        let schema = schema()?;
        let report = Validator::new(schema).validate(&set, ValidationMode::Strict);
        if !report.validation_passed() {
            let problems: Vec<String> = report
                .validation_errors()
                .map(ToString::to_string)
                .collect();
            return Err(PolicyError(problems.join("; ")));
        }
        Ok(Policy {
            set,
            authorizer: Authorizer::new(),
            asked: Mutex::new(BTreeMap::new()),
        })
    }

    /// Asks whether `actor` may do `action` to `cell`. Any internal error is
    /// a deny: an authoriser that fails open is not an authoriser.
    pub fn decide(
        &self,
        actor: &Actor,
        action: Action,
        cell: CellId,
        why: &Circumstances,
    ) -> Verdict {
        // Which text it was is for people. No rule can ask, and there are too
        // many of them to remember an answer for each.
        let seen = |by: &Influence| match by {
            Influence::Text(_) => Influence::Unnamed,
            other => other.clone(),
        };
        let why = &Circumstances {
            shaped_by: why.shaped_by.iter().map(seen).collect(),
            ..why.clone()
        };
        let question = (actor.clone(), action, cell, why.clone());
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(verdict) = asked.get(&question) {
            return verdict.clone();
        }
        let verdict = self.ask(actor, action, cell, why);
        if asked.len() < REMEMBERED {
            asked.insert(question, verdict.clone());
        }
        verdict
    }

    fn ask(&self, actor: &Actor, action: Action, cell: CellId, why: &Circumstances) -> Verdict {
        let deny = Verdict {
            allowed: false,
            because: Vec::new(),
        };
        let Some((request, entities)) = build(actor, action, cell, why) else {
            return deny;
        };
        let response = self
            .authorizer
            .is_authorized(&request, &self.set, &entities);
        if response.diagnostics().errors().next().is_some() {
            return deny;
        }
        // Cedar reports reasons as a set; sort them so the same question
        // always gets the same answer, byte for byte.
        let mut because: Vec<String> = response
            .diagnostics()
            .reason()
            .map(|id| {
                self.set
                    .annotation(id, "id")
                    .map_or_else(|| id.to_string(), str::to_owned)
            })
            .collect();
        because.sort();
        Verdict {
            allowed: response.decision() == Decision::Allow,
            because,
        }
    }
}

fn schema() -> Result<Schema, PolicyError> {
    let read = Schema::from_cedarschema_str(SCHEMA);
    let (schema, _) = read.map_err(|e| PolicyError(format!("schema: {e}")))?;
    Ok(schema)
}

fn uid(kind: &str, id: &str) -> Option<EntityUid> {
    EntityUid::from_str(&format!("Laicai::{kind}::{}", json!(id))).ok()
}

fn actor_uid(actor: &Actor) -> Option<EntityUid> {
    match actor {
        Actor::Agent { id, .. } => uid("Agent", id),
        Actor::Human { id, .. } => uid("Human", id),
    }
}

fn cell_ref(cell: CellId) -> serde_json::Value {
    json!({ "__entity": { "type": "Laicai::Cell", "id": cell.0.to_string() } })
}

fn build(
    actor: &Actor,
    action: Action,
    cell: CellId,
    why: &Circumstances,
) -> Option<(Request, Entities)> {
    let principal = actor_uid(actor)?;
    let mut entities = vec![
        json!({ "uid": { "type": "Laicai::Cell", "id": cell.0.to_string() }, "attrs": {}, "parents": [] }),
    ];
    for a in std::iter::once(actor).chain(why.proposer.as_ref()) {
        entities.push(match a {
            Actor::Agent { id, cell } => json!({
                "uid": { "type": "Laicai::Agent", "id": id },
                "attrs": { "cell": cell_ref(*cell) },
                "parents": []
            }),
            Actor::Human { id, cells } => json!({
                "uid": { "type": "Laicai::Human", "id": id },
                "attrs": { "cells": cells.iter().map(|c| cell_ref(*c)).collect::<Vec<_>>() },
                "parents": []
            }),
        });
    }
    if why.proposer.as_ref() == Some(actor) {
        entities.pop();
    }
    let entities = Entities::from_json_value(serde_json::Value::Array(entities), None).ok()?;
    let mut context = Vec::new();
    if action == Action::PostBooking {
        context.push((
            "steered_by_untrusted".to_owned(),
            RestrictedExpression::new_bool(!why.shaped_by.is_empty()),
        ));
        let servers = why.shaped_by.iter().filter_map(Influence::server);
        context.push((
            "servers".to_owned(),
            RestrictedExpression::new_set(
                servers.map(|name| RestrictedExpression::new_string(name.to_owned())),
            ),
        ));
        context.push((
            "reviewed".to_owned(),
            RestrictedExpression::new_bool(why.reviewed),
        ));
        if let Some(p) = &why.proposer {
            let name = match p {
                Actor::Agent { .. } => "agent_proposer",
                Actor::Human { .. } => "human_proposer",
            };
            context.push((
                name.to_owned(),
                RestrictedExpression::new_entity_uid(actor_uid(p)?),
            ));
        }
    }
    let request = Request::new(
        principal,
        uid("Action", action.name())?,
        uid("Cell", &cell.0.to_string())?,
        Context::from_pairs(context).ok()?,
        None,
    )
    .ok()?;
    Some((request, entities))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every proposal cites another memo, and the memory of verdicts is small.
    #[test]
    fn a_verdict_is_remembered_whichever_text_it_was() {
        let policy = Policy::shipped();
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![CellId(1)],
        };
        let by = |who: Influence| {
            let why = Circumstances {
                shaped_by: [who].into(),
                ..Circumstances::default()
            };
            policy.decide(&ben, Action::PostBooking, CellId(1), &why)
        };
        for n in 0..5 {
            assert!(!by(Influence::Text(format!("memo {n}"))).allowed);
        }
        assert_eq!(policy.asked.lock().unwrap().len(), 1);
        by(Influence::Server("prices".into()));
        assert_eq!(policy.asked.lock().unwrap().len(), 2);
    }
}
