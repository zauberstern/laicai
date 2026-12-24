//! Plans: several tool calls as one, written before any of them runs.
//!
//! An agent that calls tools one at a time decides its next call after
//! reading the last answer. If that answer was shaped by someone else,
//! so is the decision. A plan removes the moment where that can happen:
//! the agent writes down every call first, and says where each call's
//! arguments come from, by reference to an earlier step. The gateway
//! runs the steps and carries the values across. Nothing read during the
//! plan can change what the plan does, and a value the model has no need
//! to see never passes through it.
//!
//! The idea is CaMeL's (Debenedetti et al., 2025,
//! <https://arxiv.org/abs/2503.18813>), cut down to what a ledger needs:
//! no loops, no branches, sixteen steps. What was read from a sealed
//! document may flow into `propose_booking`, where the gate checks it,
//! and nowhere else.
//!
//! Each step is an ordinary tool call: granted or not, permitted or not,
//! and in the log with a receipt of its own. A plan is checked whole
//! before its first step runs, and it may propose a booking only as its
//! last step, so there is no such thing as half a plan.

use std::collections::BTreeSet;

use laicai_flow::Tool;
use serde_json::{Map, Value, json};

use super::{Gateway, Refusal};

/// The most steps one plan may have.
const MAX_STEPS: usize = 16;

/// One step, as written.
struct Step<'a> {
    name: &'a str,
    tool: Tool,
    arguments: &'a Value,
}

/// What a finished step left behind.
struct Done<'a> {
    name: &'a str,
    /// What the agent may be shown.
    shown: Value,
    /// What later steps may refer to. For a document that was read this
    /// is more than was shown, which is why the two are kept apart.
    held: Value,
}

impl Gateway {
    pub(super) fn run_plan(&mut self, args: &Value) -> Result<Value, Refusal> {
        let steps = self.plan(args)?;
        let give_back = returned(args, &steps)?;

        let mut done: Vec<Done<'_>> = Vec::with_capacity(steps.len());
        for step in &steps {
            let within = |refusal: Refusal| Refusal(format!("step `{}`: {}", step.name, refusal.0));
            let arguments = resolve(step.arguments, &done).map_err(within)?;
            // A refusal may quote what it was given, and what this step
            // was given may be what a document said. The log has the
            // reason; the agent is told that there is one.
            let mut from = Vec::new();
            let sealed = references(step.arguments, &mut from).is_ok()
                && steps
                    .iter()
                    .any(|s| s.tool == Tool::ReadDocument && from.contains(&s.name));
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
            let shown = self.answer(step.tool, &arguments).map_err(unsaid)?["data"].take();
            let held = if step.tool == Tool::ReadDocument {
                self.read_sealed(&arguments).map_err(within)?
            } else {
                shown.clone()
            };
            done.push(Done {
                name: step.name,
                shown,
                held,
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
fn resolve(value: &Value, done: &[Done<'_>]) -> Result<Value, Refusal> {
    if let Ok(Some((from, at))) = reference(value) {
        return done
            .iter()
            .find(|step| step.name == from)
            .and_then(|step| step.held.pointer(at))
            .cloned()
            .ok_or_else(|| Refusal(format!("`{from}` returned nothing at `{at}`")));
    }
    Ok(match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, v)| Ok((key.clone(), resolve(v, done)?)))
                .collect::<Result<_, Refusal>>()?,
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| resolve(v, done))
                .collect::<Result<_, _>>()?,
        ),
        other => other.clone(),
    })
}
