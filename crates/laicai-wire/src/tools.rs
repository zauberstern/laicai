//! The tools as the agent sees them, and the digest that pins them.
//!
//! What a description says changes what the model will do. So the digest of
//! `tools.json` goes out with every listing, and a client that pins it
//! notices when a tool begins to be described otherwise.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use laicai_core::{Digest, Domain, canon};
use laicai_flow::Tool;
use serde_json::Value;

struct Entry {
    definition: Value,
    /// The fields the tool may return, at any depth.
    answers: BTreeSet<String>,
}

static ENTRIES: LazyLock<[Entry; Tool::ALL.len()]> = LazyLock::new(|| {
    let mut described: Vec<Value> =
        serde_json::from_str(include_str!("tools.json")).expect("tools.json is JSON");
    let mut entries = Tool::ALL.map(|tool| {
        let mut definition = described
            .iter_mut()
            .find(|one| one["name"] == tool.name())
            .expect("tools.json describes every tool")
            .take();
        let answers = definition
            .as_object_mut()
            .and_then(|fields| fields.shift_remove("answers"))
            .expect("tools.json says what every tool answers");
        let answers = answers.as_array().into_iter().flatten();
        Entry {
            answers: answers
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            definition,
        }
    });
    // A plan's answer holds those of its steps.
    let any: BTreeSet<String> = entries.iter().flat_map(|e| e.answers.clone()).collect();
    entries[place(Tool::RunPlan)].answers = any;
    entries
});

fn place(tool: Tool) -> usize {
    let mut all = Tool::ALL.into_iter();
    all.position(|t| t == tool).expect("ALL has every tool")
}

/// The definitions of the tools in `tools`, in wire order.
pub fn listing(tools: impl IntoIterator<Item = Tool>) -> Vec<Value> {
    let definition = |tool| ENTRIES[place(tool)].definition.clone();
    tools.into_iter().map(definition).collect()
}

/// The digest of a listing's canonical JSON.
pub fn pin(listing: &[Value]) -> Digest {
    let text =
        canon::to_string(&Value::Array(listing.to_vec())).expect("definitions use integers only");
    Domain::ToolSchema.hash(text.as_bytes())
}

/// The fields a tool may return. Anything else is dropped on the way out.
pub(crate) fn allowed_fields(tool: Tool) -> &'static BTreeSet<String> {
    &ENTRIES[place(tool)].answers
}
