//! Plans: several tool calls as one, written before any of them runs.
//!
//! An agent that decides its next call after reading the last answer can be
//! steered by whoever shaped that answer. In a plan it writes down every call
//! first, with references to earlier steps for arguments, and the gateway
//! carries the values across. The idea is CaMeL's (Debenedetti et al., 2025,
//! <https://arxiv.org/abs/2503.18813>), without loops or branches.
//!
//! What was read from a sealed document may flow into `propose_booking`,
//! which the gate checks, and nowhere else. Each step is an ordinary call,
//! granted, permitted and logged. A plan is checked whole before its first
//! step, and may propose a booking only as its last, so there is no half a
//! plan.

use std::collections::BTreeSet;

use laicai_flow::{Handle, Tool};
use serde_json::{Map, Value, json};

use super::inbox::{FROM_ANOTHER, REPORTED_ONCE};
use super::proposing::MAX_SOURCES;
use super::{Gateway, Refusal};

/// The most steps one plan may have.
const MAX_STEPS: usize = 16;

/// The most that references may bring into the arguments of one plan, in
/// bytes of text: as much as an agent could have written out itself. A few
/// letters can refer to a very long answer.
const MAX_CARRIED: usize = crate::rpc::MAX_LINE;

/// One step, as written.
struct Step<'a> {
    name: &'a str,
    tool: Tool,
    arguments: &'a Value,
}

/// What a finished step left behind.
struct Done<'a> {
    name: &'a str,
    tool: Tool,
    /// What the agent may be shown.
    shown: Value,
    /// What later steps may refer to. For a document that was read this
    /// is more than was shown, which is why the two are kept apart.
    held: Value,
    /// The documents whose words this may have in it.
    documents: BTreeSet<Handle>,
}

impl Gateway {
    pub(super) fn run_plan(&mut self, args: &Value) -> Result<Value, Refusal> {
        let steps = self.plan(args)?;
        let give_back = returned(args, &steps)?;

        let mut done: Vec<Done<'_>> = Vec::with_capacity(steps.len());
        let mut room = MAX_CARRIED;
        for step in &steps {
            let within = |refusal: Refusal| Refusal(format!("step `{}`: {}", step.name, refusal.0));
            // A refusal may quote what it was given, and what this step
            // was given may be what a document said. The log has the
            // reason; the agent is told that there is one.
            let mut from = Vec::new();
            let _ = references(step.arguments, &mut from);
            let behind = || done.iter().filter(|s| from.contains(&s.name));
            let sealed = behind().any(|s| s.tool == Tool::ReadDocument);
            let mut documents = behind()
                .flat_map(|s| s.documents.iter().copied())
                .collect::<BTreeSet<_>>();
            let unsaid = |refusal: Refusal| {
                if sealed {
                    Refusal(format!(
                        "step `{}` was refused. Its arguments were read off a document, \
                         so the reason is in the log and not given here",
                        step.name
                    ))
                } else {
                    within(refusal)
                }
            };
            let resolved = resolve(step.arguments, &done, &mut room);
            if let Err(refusal) = &resolved
                && sealed
            {
                self.record_refusal(step.tool, step.arguments, &refusal.0);
            }
            let mut arguments = resolved.map_err(unsaid)?;
            if !arguments.is_object() {
                return Err(within(Refusal("its `arguments` came to no object".into())));
            }
            // The gateway carried a document's words over, so it says so,
            // whatever the agent says.
            if step.tool == Tool::ProposeBooking {
                cite(&mut arguments, &documents).map_err(within)?;
            }
            if [Tool::ReadDocument, Tool::Reconcile].contains(&step.tool) {
                documents.extend(arguments["document"].as_str().and_then(Handle::parse));
            }
            let answered = self.answer(step.tool, &arguments);
            if let Err(refusal) = &answered
                && sealed
            {
                self.record_refusal(step.tool, &arguments, &refusal.0);
            }
            let mut shown = answered.map_err(unsaid)?.data;
            if sealed {
                unfigured(&mut shown);
            }
            let held = if step.tool == Tool::ReadDocument {
                self.read_sealed(&arguments).map_err(within)?
            } else {
                shown.clone()
            };
            done.push(Done {
                name: step.name,
                tool: step.tool,
                shown,
                held,
                documents,
            });
        }

        let results: Vec<Value> = done
            .into_iter()
            .filter(|step| give_back.contains(step.name))
            .map(|step| json!({ "step": step.name, "data": step.shown }))
            .collect();
        Ok(json!({ "ran": steps.len(), "results": results }))
    }

    /// Reads a plan and refuses it on paper if it could not run to its
    /// end: an unknown or ungranted tool, a reference to nothing, a
    /// sealed value going where it may not.
    fn plan<'a>(&self, args: &'a Value) -> Result<Vec<Step<'a>>, Refusal> {
        let written = args
            .get("steps")
            .and_then(Value::as_array)
            .filter(|steps| (1..=MAX_STEPS).contains(&steps.len()))
            .ok_or_else(|| Refusal(format!("a plan has between 1 and {MAX_STEPS} steps")))?;
        let mut steps: Vec<Step<'a>> = Vec::with_capacity(written.len());
        let mut sealed = BTreeSet::new();
        for (at, step) in written.iter().enumerate() {
            let (Some(name), Some(tool), Some(arguments)) = (
                step.get("name").and_then(Value::as_str),
                step.get("tool").and_then(Value::as_str),
                step.get("arguments").filter(|a| a.is_object()),
            ) else {
                return Err(shape());
            };
            if step.as_object().map_or(0, Map::len) != 3 {
                return Err(shape());
            }
            if !is_name(name) {
                return Err(Refusal(format!(
                    "`{name}` is not a step name: use a-z, 0-9 and _, starting with a letter"
                )));
            }
            if steps.iter().any(|earlier| earlier.name == name) {
                return Err(Refusal(format!("two steps are named `{name}`")));
            }
            let within = |why: String| Refusal(format!("step `{name}`: {why}"));
            let tool =
                Tool::from_name(tool).ok_or_else(|| within(format!("no tool named `{tool}`")))?;
            if tool == Tool::RunPlan {
                return Err(within("a plan cannot run a plan".into()));
            }
            if !self.session.grant.allows(tool) {
                return Err(within(format!(
                    "this session is not granted `{}`",
                    tool.name()
                )));
            }
            if tool == Tool::ProposeBooking && at + 1 != written.len() {
                return Err(within(
                    "a booking is proposed last, so that a plan cannot be left half done".into(),
                ));
            }
            let mut sources = Vec::new();
            references(arguments, &mut sources).map_err(|()| {
                within(
                    "a reference is `{\"$from\": step, \"at\": pointer}` and nothing else".into(),
                )
            })?;
            for source in sources {
                if !steps.iter().any(|earlier| earlier.name == source) {
                    return Err(Refusal(format!(
                        "step `{name}` refers to `{source}`, which is not an earlier step"
                    )));
                }
                if sealed.contains(source) && tool != Tool::ProposeBooking {
                    return Err(within(
                        "what was read from a document goes to `propose_booking` and nowhere else"
                            .into(),
                    ));
                }
            }
            // The answer names the booking by its number.
            let mut numbered = Vec::new();
            let _ = references(&arguments["id"], &mut numbered);
            if numbered.iter().any(|source| sealed.contains(source)) {
                return Err(within("a booking's `id` is not read off a document".into()));
            }
            if tool == Tool::ReadDocument {
                sealed.insert(name);
            }
            steps.push(Step {
                name,
                tool,
                arguments,
            });
        }
        Ok(steps)
    }
}

fn shape() -> Refusal {
    Refusal("a step has a `name`, a `tool` and `arguments`, and nothing else".into())
}

fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 32
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Takes what `value` needs, written out, off `room`. False if it is too
/// much, without looking at the rest.
fn fits(value: &Value, room: &mut usize) -> bool {
    let own = match value {
        Value::String(text) => text.len() + 2,
        Value::Object(fields) => 2 + fields.keys().map(|key| key.len() + 4).sum::<usize>(),
        Value::Array(items) => 2 + items.len(),
        Value::Number(number) => number.as_str().len(),
        Value::Bool(_) | Value::Null => 4,
    };
    match room.checked_sub(own) {
        None => false,
        Some(left) => {
            *room = left;
            match value {
                Value::Object(fields) => fields.values().all(|v| fits(v, room)),
                Value::Array(items) => items.iter().all(|v| fits(v, room)),
                _ => true,
            }
        }
    }
}

/// Takes out of an answer about a sealed document's figures every finding
/// that could have one of them in it, or one worked out from them: what
/// tax there should have been says what was paid. The log has them all, and
/// so does the reviewer.
fn unfigured(shown: &mut Value) {
    let Some(findings) = shown["findings"].as_array_mut() else {
        return;
    };
    let before = findings.len();
    // A finding with no digit in it has no figure in it. Those let through
    // count proposals and banks.
    findings.retain(|finding| {
        finding.as_str().is_some_and(|said| {
            !said.contains(|c: char| c.is_ascii_digit())
                || said.starts_with(REPORTED_ONCE)
                || said.starts_with(FROM_ANOTHER)
        })
    });
    if findings.len() < before {
        findings.push(json!(
            "a figure read off the document does not fit; the reason is in the log"
        ));
    }
}

/// Adds the documents `behind` a proposal to its sources, if it does not
/// name them itself. Sources that are no list are refused later.
fn cite(arguments: &mut Value, behind: &BTreeSet<Handle>) -> Result<(), Refusal> {
    for document in behind {
        let document = json!(document.to_string());
        if arguments["evidence"]["document"] == document {
            continue;
        }
        if arguments["sources"].is_null() {
            arguments["sources"] = json!([]);
        }
        if let Some(sources) = arguments["sources"].as_array_mut()
            && !sources.contains(&document)
        {
            if sources.len() >= MAX_SOURCES {
                return Err(Refusal(format!(
                    "a proposal has at most {MAX_SOURCES} sources, and the documents that its \
                     figures come from are among them"
                )));
            }
            sources.push(document);
        }
    }
    Ok(())
}

/// The steps whose results the agent asked to be given.
fn returned<'a>(args: &'a Value, steps: &[Step<'_>]) -> Result<BTreeSet<&'a str>, Refusal> {
    let names = match args.get("return") {
        None => &[][..],
        Some(Value::Array(names)) => names,
        Some(_) => return Err(Refusal("`return` must be a list of step names".into())),
    };
    names
        .iter()
        .map(|name| {
            let name = name
                .as_str()
                .ok_or_else(|| Refusal("`return` must be a list of step names".into()))?;
            if steps.iter().any(|step| step.name == name) {
                Ok(name)
            } else {
                Err(Refusal(format!(
                    "`return` names `{name}`, which is not a step"
                )))
            }
        })
        .collect()
}

/// The reference `value` is, if it is one: the step and the pointer.
/// `Err` if it has `$from` and is not well formed.
fn reference(value: &Value) -> Result<Option<(&str, &str)>, ()> {
    let Some(fields) = value.as_object().filter(|f| f.contains_key("$from")) else {
        return Ok(None);
    };
    let from = fields.get("$from").and_then(Value::as_str).ok_or(())?;
    let at = match fields.get("at") {
        None => "",
        Some(at) => at.as_str().ok_or(())?,
    };
    if fields.len() != 1 + usize::from(fields.contains_key("at")) {
        return Err(());
    }
    Ok(Some((from, at)))
}

/// Collects the steps `value` refers to, at any depth.
fn references<'a>(value: &'a Value, into: &mut Vec<&'a str>) -> Result<(), ()> {
    if let Some((from, _)) = reference(value)? {
        into.push(from);
        return Ok(());
    }
    match value {
        Value::Object(fields) => fields.values().try_for_each(|v| references(v, into)),
        Value::Array(items) => items.iter().try_for_each(|v| references(v, into)),
        _ => Ok(()),
    }
}

/// `value` with every reference replaced by what it refers to.
fn resolve(value: &Value, done: &[Done<'_>], room: &mut usize) -> Result<Value, Refusal> {
    if let Ok(Some((from, at))) = reference(value) {
        let held = done
            .iter()
            .find(|step| step.name == from)
            .and_then(|step| step.held.pointer(at))
            .ok_or_else(|| Refusal(format!("`{from}` returned nothing at `{at}`")))?;
        if !fits(held, room) {
            return Err(Refusal(
                "the plan carries too much between its steps".into(),
            ));
        }
        return Ok(held.clone());
    }
    Ok(match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, v)| Ok((key.clone(), resolve(v, done, room)?)))
                .collect::<Result<_, Refusal>>()?,
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| resolve(v, done, room))
                .collect::<Result<_, _>>()?,
        ),
        other => other.clone(),
    })
}
