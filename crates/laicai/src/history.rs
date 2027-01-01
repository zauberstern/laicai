//! `laicai history` and `laicai check-history`: every answer to one question,
//! in a file that shows by itself that none was left out.

use laicai_wire::trail::{Begins, Story, story};
use serde_json::json;

use crate::args::{Args, read_bytes, read_text};

/// Tells the history of the question that one entry of a log answers.
pub(crate) fn tell(args: &Args) -> Result<(), String> {
    let (path, notary) = (args.word("which archive?")?, args.notary()?);
    let entry = args.number("--entry")?.ok_or("--entry is required")?;
    let since = args.number("--since")?.unwrap_or(0);
    let bytes = read_bytes(path)?;
    let story = story(&bytes, &notary, entry, since).map_err(|e| format!("{path}: {e}"))?;
    println!("{}", story.to_json());
    Ok(())
}

/// Checks such a file and prints the answers, one JSON object to a line.
pub(crate) fn check(args: &Args) -> Result<(), String> {
    let (path, notary) = (args.word("which history?")?, args.notary()?);
    let file = serde_json::from_str(&read_text(path)?).map_err(|e| format!("{path}: {e}"))?;
    let story = Story::from_json(&file).ok_or_else(|| format!("{path}: not a history"))?;
    let checked = story
        .check(&notary)
        .map_err(|e| format!("{path}: not confirmed: {e}"))?;
    for told in &checked.told {
        println!(
            "{}",
            json!({
                "entry": told.entry, "at": told.at, "agent": told.agent, "answer": told.answer,
            })
        );
    }
    let begins = match checked.begins {
        Begins::First => "these are all there were".to_owned(),
        Begins::After(entry) => {
            format!("none is missing after entry {entry}, which has an earlier one")
        }
        Begins::Unsaid => "none is missing after the first of these; an older laicai logged that \
                           one, and did not say if any came before"
            .to_owned(),
    };
    eprintln!(
        "confirmed: client {} was told this about {} {}, and {begins}, up to the head of {} \
         entries signed at {}",
        checked.cell.0,
        checked.tool.name(),
        checked.question,
        checked.head.head.size,
        checked.head.head.issued_at
    );
    Ok(())
}
