//! `laicai read-log`: the archive as an auditor reads it.
//!
//! `verify-log` says that a log is whole. This says what is in it: who
//! asked, on behalf of which client, through which tool, in what words,
//! and what they were told. The audit runs first, so nothing is shown
//! that the notary's signature does not cover.

use std::io::Write;

use laicai_seal::archive::{self, Frame};
use serde_json::{Value, json};

use crate::{archive_and_notary, flag};

/// Which entries to show; an absent field takes all.
struct Wanted<'a> {
    agent: Option<&'a str>,
    cell: Option<u64>,
    tool: Option<&'a str>,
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

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (path, notary) = archive_and_notary(args)?;
    let cell = flag(args, "--cell")
        .map(|c| c.parse().map_err(|_| "--cell wants a number"))
        .transpose()?;
    let wanted = Wanted {
        agent: flag(args, "--agent"),
        cell,
        tool: flag(args, "--tool"),
    };
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    archive::audit(&bytes, &notary).map_err(|e| format!("{path}: {e:?}"))?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    lines(&bytes, &wanted, |line| {
        writeln!(out, "{line}").map_err(|e| e.to_string())
    })?;
    out.flush().map_err(|e| e.to_string())
}

/// One JSON object per event, in order. An answer is folded into the
/// question logged just before it.
fn lines(
    bytes: &[u8],
    wanted: &Wanted<'_>,
    mut show: impl FnMut(&Value) -> Result<(), String>,
) -> Result<(), String> {
    let mut asked: Option<Value> = None;
    let mut index = 0u64;
    for frame in archive::frames(bytes) {
        let Ok((_, Frame::Entry { payload, .. })) = frame else {
            continue;
        };
        let said = serde_json::from_slice(payload)
            .unwrap_or_else(|_| json!(String::from_utf8_lossy(payload)));
        let line = if let Some(mut question) = asked.take() {
            // Whatever follows a question is its answer, also when a
            // vendor words an answer like one of our own events.
            question["answer"] = said;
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
        if wanted.takes(&line) {
            let mut numbered = json!({ "entry": index });
            if let (Some(to), Value::Object(from)) = (numbered.as_object_mut(), line) {
                to.extend(from);
            }
            show(&numbered)?;
        }
        index += 1;
    }
    Ok(())
}
