//! `laicai read-log`: who asked, for which client, through which tool, in
//! what words, and what they were told. The audit runs first, so nothing is
//! shown that the notary's signature does not cover.

use std::io::Write;

use laicai_seal::archive::{self, Frame};
use serde_json::{Value, json};

use crate::args::{Args, read_bytes};

/// Which entries to show; an absent field takes all.
struct Wanted<'a> {
    agent: Option<&'a str>,
    cell: Option<u64>,
    tool: Option<&'a str>,
    /// Any entry of what happened together, or of what came of it.
    flow: Option<u64>,
}

impl Wanted<'_> {
    fn takes(&self, event: &Value) -> bool {
        // A decision is made by a person, who stands where an agent would.
        let who = event.get("agent").or_else(|| event.get("by"));
        self.agent
            .is_none_or(|name| who.and_then(Value::as_str) == Some(name))
            && self
                .cell
                .is_none_or(|cell| event["cell"].as_u64() == Some(cell))
            && self
                .tool
                .is_none_or(|tool| event["tool"].as_str() == Some(tool))
    }
}

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let (path, notary) = (args.word("which archive?")?, args.notary()?);
    let wanted = Wanted {
        agent: args.flag("--agent"),
        cell: args.number("--cell")?,
        tool: args.flag("--tool"),
        flow: args.number("--flow")?,
    };
    let bytes = read_bytes(path)?;
    archive::audit(&bytes, &notary).map_err(|e| format!("{path}: {e}"))?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let began = match wanted.flow {
        None => None,
        Some(entry) => Some(flow_of(&bytes, entry)?),
    };
    lines(&bytes, |entry, flow, line| {
        if began.is_some_and(|began| began != flow) || !wanted.takes(&line) {
            return Ok(());
        }
        let mut numbered = json!({ "entry": entry });
        if let (Some(to), Value::Object(from)) = (numbered.as_object_mut(), line) {
            to.extend(from);
        }
        writeln!(out, "{numbered}").map_err(|e| e.to_string())
    })?;
    out.flush().map_err(|e| e.to_string())
}

/// The entry that the flow `entry` is part of began with.
fn flow_of(bytes: &[u8], entry: u64) -> Result<u64, String> {
    let mut found = None;
    lines(bytes, |at, flow, _| {
        // A question and its answer are shown as one, under the later number.
        if found.is_none() && (at == entry || at == entry + 1) {
            found = Some(flow);
        }
        Ok(())
    })?;
    found.ok_or_else(|| format!("the log has no entry {entry}"))
}

/// Every event in order, with its number and that of the entry it began
/// with. An answer is folded into the question logged just before it.
fn lines(
    bytes: &[u8],
    mut show: impl FnMut(u64, u64, Value) -> Result<(), String>,
) -> Result<(), String> {
    let mut asked: Option<Value> = None;
    let mut index = 0u64;
    for frame in archive::frames(bytes) {
        let Ok((_, Frame::Entry { payload, .. })) = frame else {
            continue;
        };
        let said = serde_json::from_slice(payload)
            .unwrap_or_else(|_| json!(String::from_utf8_lossy(payload)));
        let mut began = index;
        let line = if let Some(mut question) = asked.take() {
            // Whatever follows a question is its answer, also when a
            // vendor words an answer like one of our own events.
            question["answer"] = said;
            began -= 1;
            question
        } else if said["event"] == "asked" {
            asked = Some(said);
            index += 1;
            continue;
        } else if said["event"].is_string() {
            said
        } else {
            // Written before questions were logged beside their answers.
            json!({ "event": "asked", "answer": said })
        };
        show(index, line["flow"].as_u64().unwrap_or(began), line)?;
        index += 1;
    }
    Ok(())
}
