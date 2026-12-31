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

use crate::gateway::{PARTS, books_key, event_key, outside_key, question_key};

/// Names the format, and its version.
const FORMAT: &str = "laicai-history-v1";

/// Why no story ends with an answer of version 0.3.0 or older: what came
/// after the update is filed elsewhere, and its proof would not show it.
const NO_SALT: &str = "its last answer is of a laicai that could not show whether a later one \
                       followed; ask the question once more, and that answer can";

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
    /// What the answer is filed under.
    key: Digest,
    /// The secret that is part of that. Versions up to 0.3.0 had none.
    salt: Option<String>,
}

impl Asked {
    fn same_question(&self, other: &Asked) -> bool {
        (self.cell, self.tool, &self.question) == (other.cell, other.tool, &other.question)
    }

    /// What the same question was filed under before there were salts.
    fn unsalted(&self) -> Digest {
        question_key(self.cell, self.tool, &self.question, None)
    }
}

/// The event that entry `at` is, if the gateway wrote it, and whose it is.
/// The key is what says so: an answer that is worded like one has another.
pub(crate) fn event(at: u64, key: &Digest, payload: &[u8]) -> Option<(CellId, Value)> {
    memchr::memmem::find(payload, br#""event":"#)?;
    let event: Value = serde_json::from_slice(payload).ok()?;
    // What is about no client in particular is filed under one there is not.
    let cell = event["cell"].as_u64().unwrap_or(u32::MAX.into());
    let cell = CellId(u32::try_from(cell).ok()?);
    let kind = event["event"].as_str()?.as_bytes();
    (event_key(cell, kind, at, event["salt"].as_str()) == *key).then_some((cell, event))
}

fn asked(cell: CellId, event: &Value) -> Option<Asked> {
    (event["event"] == "asked" && event["call"].is_null()).then_some(())?;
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
        salt: event["under"].as_str().map(str::to_owned),
    })
}

/// Entry `at`, if it says who asked the question that the next one answers.
fn question(at: u64, key: &Digest, payload: &[u8]) -> Option<Asked> {
    let (cell, event) = event(at, key, payload)?;
    asked(cell, &event)
}

pub(crate) fn entries(archive: &[u8]) -> impl Iterator<Item = (u64, Digest, &[u8])> {
    let entries = frames(archive).flatten().filter_map(|(_, f)| match f {
        Frame::Entry { key, payload } => Some((key, payload)),
        Frame::Head { .. } => None,
    });
    (0..)
        .zip(entries)
        .map(|(at, (key, payload))| (at, key, payload))
}

/// Tells the story of the question that entry `entry` of `archive` answers,
/// from the first answer at `since` or later, by the server's clock, or from
/// the last one that an older version logged, if that is later.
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
            sought = before.filter(|b| b.key == key);
            break;
        }
        before = question(at, &key, payload);
    }
    let sought = sought.ok_or_else(|| {
        format!("entry {entry} is not the answer to a question; `laicai read-log` has the numbers")
    })?;

    let mut found = Vec::new();
    let mut last = None;
    let mut before: Option<(Asked, &[u8])> = None;
    for (at, key, payload) in entries(archive) {
        if let Some((question, words)) = before.take()
            && question.key == key
            && question.same_question(&sought)
            && (question.at >= since || !found.is_empty())
        {
            // One that does not name the answer before it shows that none is
            // missing after it, and nothing about what came before.
            if question.begins == Begins::Unsaid {
                found.clear();
            }
            let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string());
            found.push((at, text(words)?, text(payload)?));
            last = Some(question);
        }
        before = question(at, &key, payload).map(|asked| (asked, payload));
    }
    let last = last.ok_or("that question has not been answered since then")?;
    if last.salt.is_none() {
        return Err(NO_SALT.into());
    }
    if found.len() > MAX_ANSWERS {
        return Err(format!(
            "there are {} answers and one history holds {MAX_ANSWERS}; begin later, with --since",
            found.len()
        ));
    }
    let places: Vec<u64> = found.iter().flat_map(|(at, ..)| [at - 1, *at]).collect();
    let proof = together::prove(archive, notary, &last.key, &places).map_err(|e| e.to_string())?;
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
        let mut last: Option<Asked> = None;
        let mut begins = Begins::Unsaid;
        for (entry, before, answer) in &self.entries {
            let at = entry.checked_sub(1).ok_or("there is no entry before 0")?;
            let no_question = || format!("entry {at} is not a question");
            let event: Value = serde_json::from_str(before).map_err(|_| no_question())?;
            let cell = event["cell"].as_u64().and_then(|c| u32::try_from(c).ok());
            let asked = cell.and_then(|cell| asked(CellId(cell), &event));
            let asked = asked.ok_or_else(no_question)?;
            if told.is_empty() {
                begins = asked.begins;
            }
            if let (Some(before), Some(last)) = (&last, told.last()) {
                if !before.same_question(&asked) {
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
            last = Some(asked);
        }
        let last = last.ok_or("there is no answer in it")?;
        if last.salt.is_none() {
            return Err(NO_SALT.into());
        }
        self.proof
            .verify(&last.key, &leaves, notary)
            .map_err(|e| describe(&e))?;
        Ok(Checked {
            cell: last.cell,
            tool: last.tool,
            question: last.question,
            told,
            begins,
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
/// each other: which answer came before, and what they are part of. From the
/// first entry on that names an earlier answer, all have to, and to say
/// nothing is as wrong as to say what is not so.
///
/// # Errors
///
/// The first entry that is not as it should be. The server that signed it was
/// wrong or lied.
pub fn entries_agree(archive: &[u8]) -> Result<Agreed, String> {
    let mut agreed = Agreed::default();
    let mut latest: BTreeMap<Digest, u64> = BTreeMap::new();
    let mut salts: BTreeMap<CellId, String> = BTreeMap::new();
    let mut flows = Flows::default();
    // Whether the log is of a version that says these things by now.
    let mut says = false;
    // What the next entry is filed under, if this one is a question.
    let mut owed: Option<Digest> = None;
    for (at, key, payload) in entries(archive) {
        if let Some(owed) = owed.take() {
            if key == owed {
                latest.insert(key, at);
                continue;
            }
            if says {
                return Err(format!("entry {at} is not the answer to entry {}", at - 1));
            }
        }
        latest.insert(key, at);
        let Some((cell, event)) = event(at, &key, payload) else {
            if says && !(key == books_key() && is_position(payload)) {
                return Err(format!("entry {at} does not say what it is"));
            }
            continue;
        };
        if let Some(question) = asked(cell, &event) {
            says |= question.begins != Begins::Unsaid;
            if says {
                let last = latest.get(&question.key);
                let last = last.or_else(|| latest.get(&question.unsalted()));
                if question.begins != last.map_or(Begins::First, |at| Begins::After(*at)) {
                    return Err(format!(
                        "entry {at} says that the answer before was {}, and it was {}",
                        match question.begins {
                            Begins::Unsaid => "it does not say which".into(),
                            Begins::First => entry_or_none(None),
                            Begins::After(entry) => entry_or_none(Some(entry)),
                        },
                        entry_or_none(last.copied())
                    ));
                }
                let salt = question.salt.unwrap_or_default();
                if *salts.entry(cell).or_insert_with(|| salt.clone()) != salt {
                    return Err(format!(
                        "entry {at} files a question of client {} under a second secret, \
                         where earlier answers to it do not show",
                        cell.0
                    ));
                }
                agreed.answers += 1;
            }
            owed = Some(question.key);
        } else if event["event"] == "asked" {
            owed = outside(cell, &event);
            if says && owed.is_none() {
                return Err(format!("entry {at} does not say what was asked"));
            }
        }
        agreed.flows += u64::from(flows.agree(at, cell, &event, says)?);
    }
    if says && owed.is_some() {
        return Err("the last entry is a question without its answer".into());
    }
    Ok(agreed)
}

/// What the answer to a question for another vendor's server is filed under.
fn outside(cell: CellId, event: &Value) -> Option<Digest> {
    event["call"].as_u64()?;
    let (tool, question) = (event["tool"].as_str()?, event["question"].as_str()?);
    if Tool::from_name(tool).is_some() {
        return None;
    }
    Some(outside_key(cell, tool, question, event["under"].as_str()))
}

/// Whether this says how far the journal had got.
fn is_position(payload: &[u8]) -> bool {
    serde_json::from_slice(payload).is_ok_and(|event: Value| event["event"] == "books")
}

fn entry_or_none(entry: Option<u64>) -> String {
    entry.map_or("none".into(), |entry| format!("entry {entry}"))
}

/// The calls that are made of others, and end with an entry of their own.
fn is_composed(event: &Value) -> bool {
    let of_others = [Tool::RunPlan, Tool::Overview].map(Tool::name);
    event["tool"]
        .as_str()
        .is_some_and(|tool| of_others.contains(&tool))
}

/// What began with what, as far as a log has been read.
#[derive(Default)]
struct Flows {
    /// The entry that the last call began with, unless nothing more can
    /// belong to it. Calls do not overlap.
    call: Option<u64>,
    /// Whether that has had an answer. More can only follow in a call that
    /// is made of others.
    answered: bool,
    /// Whether more did follow, so that the entry of the whole has yet to
    /// come.
    in_a_plan: bool,
    /// The tools that have answered since the call began. One made of
    /// others is one, once it is whole.
    ran: Vec<String>,
    /// What each client's proposals began with, by their numbers.
    proposed: BTreeMap<(CellId, u64), u64>,
    /// The same for calls to other vendors' servers, by the number of the
    /// entry that held or sent them.
    outside: BTreeMap<u64, u64>,
}

impl Flows {
    /// Checks the entry that `event` says it is part of, and says if it
    /// names one. It `must` where it is part of one.
    fn agree(&mut self, at: u64, cell: CellId, event: &Value, must: bool) -> Result<bool, String> {
        let flow = event["flow"].as_u64();
        let kind = event["event"].as_str().unwrap_or_default();
        let earlier = |name: &str| self.outside.get(&event[name].as_u64()?).copied();
        let began = if event["call"].is_u64() {
            earlier("call")
        } else if event["released"].is_u64() {
            earlier("released")
        } else if matches!(kind, "asked" | "refused" | "proposed") {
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
        let answers = kind == "asked" && (is_composed(event) || event["call"].is_u64());
        let needs_one = answers || kind == CUT_SHORT;
        if must && needs_one && flow.is_none() {
            return Err(format!(
                "entry {at} does not say, or not rightly, what it is the end of"
            ));
        }
        self.step(at, cell, event);
        // The question of a plan has its steps in it.
        if must && kind == "asked" && event["tool"] == Tool::RunPlan.name() {
            let plan: Value = event["question"]
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_default();
            let steps = plan["steps"].as_array().into_iter().flatten();
            if !steps.map(|step| &step["tool"]).eq(&self.ran) {
                return Err(format!("entry {at} is a plan of other steps than ran"));
            }
        }
        Ok(flow.is_some())
    }

    /// Takes note of an entry, whether or not it says what it should.
    fn step(&mut self, at: u64, cell: CellId, event: &Value) {
        let flow = event["flow"].as_u64();
        let start = flow.unwrap_or(at);
        let kind = event["event"].as_str().unwrap_or_default();
        // With the number of a call it is about another vendor's server.
        let of_a_call = matches!(kind, "asked" | "refused" | "proposed")
            && !event["call"].is_u64()
            && !event["released"].is_u64();
        if of_a_call && flow.is_none() {
            self.nothing_more();
        }
        match kind {
            "held" | "sent" => drop(self.outside.insert(at, start)),
            CUT_SHORT => self.nothing_more(),
            _ if !of_a_call => {}
            "proposed" => {
                self.in_a_plan |= self.answered;
                (self.call, self.answered) = (Some(start), false);
                if let Some(id) = event["reservation"].as_u64() {
                    self.proposed.insert((cell, id), start);
                }
            }
            // It is the last entry of its own call, also when a step was
            // refused, and the whole with it. What ran is still to be read.
            _ if event["tool"] == Tool::RunPlan.name() => {
                (self.call, self.answered, self.in_a_plan) = (None, false, false);
            }
            // The other one ends its parts, and can be a step itself.
            "refused" if is_composed(event) => {
                (self.call, self.answered, self.in_a_plan) = (Some(start), true, false);
                self.ran.push("refused".into());
            }
            _ if is_composed(event) => {
                let parts = PARTS.map(Tool::name);
                if self.ran.ends_with(&parts.map(str::to_owned)) {
                    self.ran.truncate(self.ran.len() - parts.len());
                }
                self.ran.push(Tool::Overview.name().to_owned());
                self.in_a_plan = self.ran.len() > 1;
            }
            _ => {
                self.in_a_plan |= self.answered;
                (self.call, self.answered) = (Some(start), true);
                let tool = event["tool"].as_str().unwrap_or_default();
                self.ran
                    .push(if kind == "refused" { kind } else { tool }.to_owned());
            }
        }
    }

    /// The entry that the last call began with, if it cannot have been all
    /// of that call.
    fn unfinished(&self) -> Option<u64> {
        self.call.filter(|_| self.in_a_plan || !self.answered)
    }

    fn nothing_more(&mut self) {
        (self.call, self.answered, self.in_a_plan) = (None, false, false);
        self.ran.clear();
    }
}

/// Written at a start after the machine went down in the middle of a call
/// that had more than one entry, when only some of them were kept.
pub(crate) const CUT_SHORT: &str = "cut short";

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
    let mut whose = None;
    for (at, cell, event) in tail.iter().rev() {
        flows.step(*at, *cell, event);
        if flows.call.is_some() {
            whose = Some(*cell);
        }
    }
    whose.zip(flows.unfinished())
}
