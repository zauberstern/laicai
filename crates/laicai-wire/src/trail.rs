//! What the entries of a signed log say about each other.
//!
//! Before an answer stands who asked, and there also which entry had the last
//! answer to the same question. Following that back, a [`Story`] holds every
//! answer to one question from some moment on, with one proof for all, and
//! whoever reads it sees that none is missing.
//!
//! It rests on what the server wrote down when it answered. One that means to
//! hide an answer has to leave it out of the next one's entry then and there,
//! and [`entries_agree`] finds that in the log for ever after.

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;
use laicai_core::{CellId, Digest};
use laicai_flow::Tool;
use laicai_seal::archive::{Frame, frames};
use laicai_seal::fresh::FreshProof;
use laicai_seal::log::leaf;
use laicai_seal::together::{self, Together};
use laicai_seal::{ReceiptError, SignedHead};
use serde_json::{Value, json};

use crate::gateway::{event_key, question_key};

/// Names the format, and its version.
const FORMAT: &str = "laicai-history-v1";

/// The most answers one story holds. A longer one is told in parts.
pub const MAX_ANSWERS: usize = 100_000;

/// One question, and what was answered to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// The entry of the answer. The one before it says who asked.
    pub entry: u64,
    /// Which agent asked.
    pub agent: String,
    /// When, by the server's clock.
    pub at: u64,
    /// The answer as it was served.
    pub answer: Value,
}

/// How far back a story goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begins {
    /// With the first answer there ever was.
    First,
    /// After an earlier answer, in this entry, that it does not hold.
    After(u64),
    /// With an entry of a version that did not say if there was one before.
    Unsaid,
}

/// What a story that was checked says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The client it is about.
    pub cell: CellId,
    /// The tool that was asked.
    pub tool: Tool,
    /// The arguments, as they were spelled.
    pub question: String,
    /// Every answer from where it begins, up to the head.
    pub told: Vec<Told>,
    /// Where it begins.
    pub begins: Begins,
    /// The signed head after which nothing is known.
    pub head: SignedHead,
}

/// A question and its answers as the log has them, with the proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    /// For each answer its entry, the entry before it, and itself.
    entries: Vec<(u64, String, String)>,
    proof: Together,
}

/// An entry that says who asked what, read.
struct Asked {
    cell: CellId,
    tool: Tool,
    question: String,
    agent: String,
    at: u64,
    begins: Begins,
    key: Digest,
}

/// The event that entry `at` is, if the gateway wrote it, and whose it is.
/// The key is what says so: an answer that is worded like one has another.
fn event(at: u64, key: &Digest, payload: &[u8]) -> Option<(CellId, Value)> {
    memchr::memmem::find(payload, br#""event":"#)?;
    let event: Value = serde_json::from_slice(payload).ok()?;
    let cell = CellId(u32::try_from(event["cell"].as_u64()?).ok()?);
    let kind = event["event"].as_str()?.as_bytes();
    (event_key(cell, kind, at, event["salt"].as_str()) == *key).then_some((cell, event))
}

fn asked(cell: CellId, event: &Value) -> Option<Asked> {
    (event["event"] == "asked").then_some(())?;
    let tool = Tool::from_name(event["tool"].as_str()?)?;
    let question = event["question"].as_str()?.to_owned();
    Some(Asked {
        key: question_key(cell, tool, &question, event["under"].as_str()),
        begins: match event.get("earlier") {
            None => Begins::Unsaid,
            Some(Value::Null) => Begins::First,
            Some(entry) => Begins::After(entry.as_u64()?),
        },
        cell,
        tool,
        question,
        agent: event["agent"].as_str()?.to_owned(),
        at: event["at"].as_u64()?,
    })
}

/// Entry `at`, if it says who asked the question that the next one answers.
fn question(at: u64, key: &Digest, payload: &[u8]) -> Option<Asked> {
    let (cell, event) = event(at, key, payload)?;
    asked(cell, &event)
}

fn entries(archive: &[u8]) -> impl Iterator<Item = (u64, Digest, &[u8])> {
    let entries = frames(archive).flatten().filter_map(|(_, f)| match f {
        Frame::Entry { key, payload } => Some((key, payload)),
        Frame::Head { .. } => None,
    });
    (0..)
        .zip(entries)
        .map(|(at, (key, payload))| (at, key, payload))
}

/// Tells the story of the question that entry `entry` of `archive` answers,
/// from the first answer at `since` or later, by the server's clock.
///
/// # Errors
///
/// The archive does not pass its audit, or there is no such answer.
pub fn story(
    archive: &[u8],
    notary: &VerifyingKey,
    entry: u64,
    since: u64,
) -> Result<Story, String> {
    let mut before: Option<Asked> = None;
    let mut sought = None;
    for (at, key, payload) in entries(archive) {
        if at == entry {
            sought = before.filter(|b| b.key == key).map(|b| b.key);
            break;
        }
        before = question(at, &key, payload);
    }
    let sought = sought.ok_or_else(|| {
        format!("entry {entry} is not the answer to a question; `laicai read-log` has the numbers")
    })?;

    let mut found = Vec::new();
    let mut before: Option<(Asked, &[u8])> = None;
    for (at, key, payload) in entries(archive) {
        if key == sought
            && let Some((question, words)) = before.take()
            && question.key == key
            && (question.at >= since || !found.is_empty())
        {
            let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string());
            found.push((at, text(words)?, text(payload)?));
        }
        before = question(at, &key, payload).map(|asked| (asked, payload));
    }
    if found.is_empty() {
        return Err("that question has not been answered since then".into());
    }
    if found.len() > MAX_ANSWERS {
        return Err(format!(
            "there are {} answers and one history holds {MAX_ANSWERS}; begin later, with --since",
            found.len()
        ));
    }
    let places: Vec<u64> = found.iter().flat_map(|(at, ..)| [at - 1, *at]).collect();
    let proof = together::prove(archive, notary, &sought, &places).map_err(|e| e.to_string())?;
    Ok(Story {
        entries: found,
        proof: proof.ok_or("the log does not end with the latest answer it has")?,
    })
}

impl Story {
    /// Checks a story with nothing but the notary's public key: that the
    /// notary signed for every answer in it, that all are to one question,
    /// that each names the one before it, and that the last is the latest.
    ///
    /// # Errors
    ///
    /// What does not hold.
    pub fn check(&self, notary: &VerifyingKey) -> Result<Checked, String> {
        let mut leaves = Vec::with_capacity(self.entries.len() * 2);
        let mut told: Vec<Told> = Vec::with_capacity(self.entries.len());
        let mut first: Option<Asked> = None;
        for (entry, before, answer) in &self.entries {
            let at = entry.checked_sub(1).ok_or("there is no entry before 0")?;
            let no_question = || format!("entry {at} is not a question");
            let event: Value = serde_json::from_str(before).map_err(|_| no_question())?;
            let cell = event["cell"].as_u64().and_then(|c| u32::try_from(c).ok());
            let asked = cell.and_then(|cell| asked(CellId(cell), &event));
            let asked = asked.ok_or_else(no_question)?;
            if let (Some(first), Some(last)) = (&first, told.last()) {
                if first.key != asked.key {
                    return Err(format!("entry {entry} answers another question"));
                }
                if asked.begins != Begins::After(last.entry) {
                    return Err(match asked.begins {
                        Begins::After(missing) => format!(
                            "entry {entry} follows an answer in entry {missing}, which is not here"
                        ),
                        _ => format!("entry {entry} does not say which answer came before it"),
                    });
                }
            }
            let words = event_key(asked.cell, b"asked", at, event["salt"].as_str());
            leaves.push((at, leaf(&words, before.as_bytes())));
            leaves.push((*entry, leaf(&asked.key, answer.as_bytes())));
            told.push(Told {
                entry: *entry,
                agent: asked.agent.clone(),
                at: asked.at,
                answer: serde_json::from_str(answer)
                    .map_err(|e| format!("entry {entry} is not JSON: {e}"))?,
            });
            first.get_or_insert(asked);
        }
        let first = first.ok_or("there is no answer in it")?;
        self.proof
            .verify(&first.key, &leaves, notary)
            .map_err(|e| describe(&e))?;
        Ok(Checked {
            cell: first.cell,
            tool: first.tool,
            question: first.question,
            told,
            begins: first.begins,
            head: self.proof.head,
        })
    }

    /// As a file.
    pub fn to_json(&self) -> Value {
        let entries = self.entries.iter().map(
            |(entry, asked, answer)| json!({ "entry": entry, "asked": asked, "answer": answer }),
        );
        let fresh = self.proof.fresh.path.iter();
        json!({
            "format": FORMAT,
            "answers": entries.collect::<Vec<_>>(),
            "head": self.proof.head.to_line(),
            "inclusions": self.proof.inclusions.iter().map(Digest::to_hex).collect::<Vec<_>>(),
            "latest": fresh.map(|(bit, hash)| json!([bit, hash.to_hex()])).collect::<Vec<_>>(),
        })
    }

    /// Reads what [`Story::to_json`] wrote. `None` if it is something else.
    pub fn from_json(file: &Value) -> Option<Story> {
        (file["format"] == FORMAT).then_some(())?;
        let answers = file["answers"].as_array()?;
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let hash = |v: &Value| Digest::from_hex(v.as_str()?);
        let entries = answers.iter().map(|one| {
            let entry = one["entry"].as_u64()?;
            Some((entry, text(&one["asked"])?, text(&one["answer"])?))
        });
        let fresh = file["latest"].as_array()?.iter().map(|step| {
            let [bit, other] = &step.as_array()?[..] else {
                return None;
            };
            Some((u8::try_from(bit.as_u64()?).ok()?, hash(other)?))
        });
        Some(Story {
            entries: entries.collect::<Option<_>>()?,
            proof: Together {
                head: SignedHead::from_line(file["head"].as_str()?)?,
                inclusions: (file["inclusions"].as_array()?.iter().map(hash))
                    .collect::<Option<_>>()?,
                fresh: FreshProof {
                    path: fresh.collect::<Option<_>>()?,
                },
            },
        })
    }
}

fn describe(e: &ReceiptError) -> String {
    match e {
        ReceiptError::BadSignature => "the head is not signed by this notary".into(),
        ReceiptError::Freshness(_) => {
            "it does not prove that the last answer is the latest there is".into()
        }
        _ => "an entry is not what the notary signed for, or stands elsewhere".into(),
    }
}

/// What the entries of a log say about each other, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Agreed {
    /// Answers whose entry says rightly which answer to the same question
    /// came before, or that none did.
    pub answers: u64,
    /// Entries that name rightly the one that what they are part of began with.
    pub flows: u64,
}

/// Goes through an audited archive and checks what its entries say about
/// each other: which answer came before, and what they are part of.
///
/// # Errors
///
/// The first entry that says something that is not so. The server that signed
/// it was wrong or lied.
pub fn entries_agree(archive: &[u8]) -> Result<Agreed, String> {
    let mut agreed = Agreed::default();
    let mut latest: BTreeMap<Digest, u64> = BTreeMap::new();
    let mut before: Option<Asked> = None;
    let mut flows = Flows::default();
    for (at, key, payload) in entries(archive) {
        if let Some(question) = before.take()
            && question.key == key
        {
            let last = latest.get(&key).copied();
            let says = match question.begins {
                Begins::Unsaid => None,
                Begins::First => Some(None),
                Begins::After(entry) => Some(Some(entry)),
            };
            if let Some(says) = says {
                if says != last {
                    return Err(format!(
                        "entry {} says that the answer before was {}, and it was {}",
                        at - 1,
                        entry_or_none(says),
                        entry_or_none(last)
                    ));
                }
                agreed.answers += 1;
            }
        }
        latest.insert(key, at);
        if let Some((cell, event)) = event(at, &key, payload) {
            agreed.flows += u64::from(flows.agree(at, cell, &event)?);
            before = asked(cell, &event);
        }
    }
    Ok(agreed)
}

fn entry_or_none(entry: Option<u64>) -> String {
    entry.map_or("none".into(), |entry| format!("entry {entry}"))
}

/// What began with what, as far as a log has been read.
#[derive(Default)]
struct Flows {
    /// The entry that the last call began with. Calls do not overlap.
    call: Option<u64>,
    /// What each client's proposals began with, by their numbers.
    proposed: BTreeMap<(CellId, u64), u64>,
}

impl Flows {
    /// Checks the entry that `event` says it is part of, and says if it
    /// names one.
    fn agree(&mut self, at: u64, cell: CellId, event: &Value) -> Result<bool, String> {
        let flow = event["flow"].as_u64();
        let kind = event["event"].as_str().unwrap_or_default();
        let reservation = event["reservation"].as_u64();
        let began = match kind {
            "asked" | "refused" | "proposed" => {
                if flow.is_none() {
                    self.call = Some(at);
                }
                if kind == "proposed"
                    && let Some(id) = reservation
                {
                    self.proposed.insert((cell, id), flow.unwrap_or(at));
                }
                self.call
            }
            _ => reservation.and_then(|id| self.proposed.get(&(cell, id)).copied()),
        };
        if flow.is_some() && flow != began {
            return Err(format!(
                "entry {at} says that it is part of what began with {}, and that was {}",
                entry_or_none(flow),
                entry_or_none(began)
            ));
        }
        Ok(flow.is_some())
    }
}
