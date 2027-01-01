//! What the entries of a log say about each other: every answer to one
//! question, with none left out, and what each entry is part of.

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;
use laicai_book::Command;
use laicai_core::{Digest, Domain};
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_seal::archive::{Frame, frames, replay, write_entry, write_head};
use laicai_seal::{Log, Notary, together};
use laicai_sim::fixture::{self, ADLER, BRANDT};
use laicai_wire::trail::{Agreed, Begins, Story, entries_agree, story};
use laicai_wire::{Gateway, Keys, NotResumed};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

fn notary() -> Notary {
    Notary::from_seed(&KEYS.notary)
}

/// An office with what it has on disk.
struct Office {
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
}

impl Office {
    fn open() -> Office {
        let (world, journal) = fixture::office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        Office {
            gateway: Gateway::new(world, grant, Policy::shipped(), &KEYS),
            archive: Vec::new(),
            journal,
        }
    }

    fn restarted(mut self, agent: &str) -> Office {
        self.keep();
        let (world, setup) = fixture::office();
        let grant = Grant::new(agent, ADLER, &Tool::ALL, u64::MAX, 1);
        self.gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        self.gateway.resume_log(&self.archive).unwrap();
        let more = self.gateway.resume_book(&setup, &self.journal).unwrap();
        self.journal.extend(more);
        self
    }

    fn keep(&mut self) {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
    }

    fn ask(&mut self, now: u64, tool: Tool, args: &Value) -> Value {
        self.gateway.advance(now);
        self.gateway.call(tool, args).unwrap()["data"].clone()
    }

    fn propose(&mut self, now: u64, id: u64) {
        // No two alike, or whoever approves the second has to look at the first.
        let fee = json!({
            "kind": "fee", "currency": "EUR", "amount": format!("10.{id:02}"),
            "effective": "2026-06-02",
        });
        let args = json!({ "id": id, "reading": fee });
        let told = self.ask(now, Tool::ProposeBooking, &args);
        assert_eq!(told["status"], "reserved");
    }

    fn decide(&mut self, id: u64, post: bool) {
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER, BRANDT],
        };
        self.gateway.decide(id, &ben, true, post).unwrap();
    }
}

fn entries(archive: &[u8]) -> Vec<(Digest, Vec<u8>)> {
    let entries = frames(archive).flatten().filter_map(|(_, f)| match f {
        Frame::Entry { key, payload } => Some((key, payload.to_vec())),
        Frame::Head { .. } => None,
    });
    entries.collect()
}

/// The log a server would have signed that wrote `change`d entries.
fn rewritten(archive: &[u8], change: impl Fn(u64, &mut Value)) -> Vec<u8> {
    let (mut log, mut out) = (Log::new(notary()), Vec::new());
    for (at, (key, payload)) in (0..).zip(entries(archive)) {
        let mut said: Value = serde_json::from_slice(&payload).unwrap();
        change(at, &mut said);
        let payload = laicai_core::canon::to_string(&said).unwrap();
        log.append(key, payload.as_bytes());
        write_entry(&mut out, &key, payload.as_bytes());
    }
    write_head(&mut out, &log.sign(99));
    out
}

/// Three answers about the client's worth, one of them after a restart, with
/// other things asked and booked in between. Returns their entries too.
fn told_three_times() -> (Office, Vec<Value>) {
    let mut office = Office::open();
    let mut said = vec![office.ask(1_000, Tool::Nav, &json!({}))];
    office.ask(1_001, Tool::Nav, &json!({ "top": 1 }));
    office.propose(1_002, 7);
    office.decide(7, true);
    said.push(office.ask(1_003, Tool::Nav, &json!({})));
    let mut office = office.restarted("scribe");
    office.propose(1_004, 8);
    office.decide(8, true);
    said.push(office.ask(1_005, Tool::Nav, &json!({})));
    office.ask(1_006, Tool::Custody, &json!({}));
    office.keep();
    (office, said)
}

#[test]
fn a_history_has_every_answer_and_shows_that_none_is_missing() {
    let (office, said) = told_three_times();
    let public = notary().public();
    let written = story(&office.archive, &public, 1, 0).unwrap().to_json();
    let checked = Story::from_json(&written).unwrap().check(&public).unwrap();
    assert_eq!((checked.cell, checked.tool), (ADLER, Tool::Nav));
    assert_eq!(checked.question, "{}");
    assert_eq!(checked.begins, Begins::First);
    let told: Vec<_> = checked.told.iter().map(|t| t.answer.clone()).collect();
    assert_eq!(told, said);
    let who: Vec<_> = checked.told.iter().map(|t| (&*t.agent, t.at)).collect();
    assert_eq!(
        who,
        [("copilot", 1_000), ("copilot", 1_003), ("scribe", 1_005)]
    );

    // The same from any of its entries, and part of it by the time.
    let later = story(&office.archive, &public, checked.told[2].entry, 1_001).unwrap();
    let later = later.check(&public).unwrap();
    assert_eq!(later.told, checked.told[1..]);
    assert_eq!(later.begins, Begins::After(1));
    assert!(story(&office.archive, &public, 0, 0).is_err(), "a question");
    assert!(story(&office.archive, &public, 1, 9_999).is_err());
}

/// Whoever has the whole log and the proofs still cannot make a history that
/// leaves something out.
#[test]
fn a_history_with_something_left_out_or_changed_is_not_confirmed() {
    let (office, _) = told_three_times();
    let public = notary().public();
    let whole = story(&office.archive, &public, 1, 0).unwrap().to_json();
    let refused = |file: &Value| {
        let story = Story::from_json(file).expect("it is still a history");
        story.check(&public).expect_err("it was confirmed")
    };
    let entries = entries(&office.archive);
    let places: Vec<u64> = (whole["answers"].as_array().unwrap().iter())
        .map(|a| a["entry"].as_u64().unwrap())
        .collect();
    let key = entries[usize::try_from(places[0]).unwrap()].0;

    // Without the one in the middle, and with an honest proof of the rest.
    let mut without = whole.clone();
    without["answers"].as_array_mut().unwrap().remove(1);
    let rest = [places[0] - 1, places[0], places[2] - 1, places[2]];
    let proof = together::prove(&office.archive, &public, &key, &rest);
    let proof = proof.unwrap().unwrap();
    let hashes: Vec<_> = proof.inclusions.iter().map(Digest::to_hex).collect();
    without["inclusions"] = json!(hashes);
    assert!(refused(&without).contains("which is not here"));

    // Without the last: nobody can prove that the one before is the latest.
    let ending = together::prove(&office.archive, &public, &key, &places[..2]);
    assert_eq!(ending.unwrap(), None);
    let mut without = whole.clone();
    without["answers"].as_array_mut().unwrap().pop();
    refused(&without);
    // Not even with a proof that the rest is in the log.
    let (audit, tree) = replay(&office.archive, &public).unwrap();
    let rest = [places[0] - 1, places[0], places[1] - 1, places[1]];
    let proof = tree.inclusions(&rest, audit.entries).unwrap();
    without["inclusions"] = json!(proof.iter().map(Digest::to_hex).collect::<Vec<_>>());
    assert!(refused(&without).contains("is the latest there is"));

    // Another answer, time, agent, place or notary.
    let mut other = whole.clone();
    let answer = other["answers"][1]["answer"].as_str().unwrap();
    other["answers"][1]["answer"] = json!(answer.replace("EUR", "USD"));
    refused(&other);
    for (said, instead) in [("copilot", "nobody"), ("1003", "1004")] {
        let mut other = whole.clone();
        let asked = other["answers"][1]["asked"].as_str().unwrap();
        assert!(asked.contains(said));
        other["answers"][1]["asked"] = json!(asked.replace(said, instead));
        refused(&other);
    }
    let mut other = whole.clone();
    other["answers"][0]["entry"] = json!(2);
    refused(&other);
    let stranger = Notary::from_seed(&[9; 32]).public();
    assert!(Story::from_json(&whole).unwrap().check(&stranger).is_err());
}

#[test]
fn a_server_that_hides_an_answer_from_the_next_is_found_in_its_log() {
    let (office, _) = told_three_times();
    let agreed = entries_agree(&office.archive).unwrap();
    // Three times nav, once with an argument, two proposals and custody. The
    // question and the decision of each proposal are part of it.
    assert_eq!(
        agreed,
        Agreed {
            answers: 7,
            flows: 4
        }
    );

    let public = notary().public();
    let first = story(&office.archive, &public, 1, 0)
        .unwrap()
        .check(&public);
    let second = first.unwrap().told[1].entry;
    // What if it had never mentioned the first answer in the second?
    let lied = rewritten(&office.archive, |at, said| {
        if at + 1 == second {
            said["earlier"] = Value::Null;
        }
    });
    let why = entries_agree(&lied).unwrap_err();
    assert!(why.contains("was none, and it was entry 1"), "{why}");
}

#[test]
fn a_log_of_a_version_that_did_not_link_its_answers_is_not_said_to_be_whole() {
    let (office, said) = told_three_times();
    let older = rewritten(&office.archive, |at, said| {
        if at < 9
            && let Some(event) = said.as_object_mut()
        {
            event.remove("earlier");
            event.remove("flow");
        }
    });
    entries_agree(&older).unwrap();
    let public = notary().public();
    let since = story(&older, &public, 1, 0).unwrap();
    // Two of the older kind cannot be told apart from two that hide a third.
    let mut both = since.to_json();
    let first = both["answers"][0].clone();
    both["answers"].as_array_mut().unwrap().insert(0, first);
    let why = Story::from_json(&both).unwrap().check(&public).unwrap_err();
    assert!(why.contains("does not say which"), "{why}");
    let since = since.check(&public).unwrap();
    assert_eq!(since.begins, Begins::Unsaid);
    assert_eq!(since.told.len(), 2);
    assert_eq!(since.told[1].answer, said[2]);
}

#[test]
fn a_decision_names_what_led_to_the_booking_across_a_restart() {
    let mut office = Office::open();
    office.propose(1_000, 7);
    office.decide(7, false);
    let read = json!({ "steps": [
        { "name": "now", "tool": "nav", "arguments": {} },
        { "name": "fee", "tool": "propose_booking", "arguments": { "id": 8, "reading": {
            "kind": "fee", "currency": "EUR", "amount": "11.00", "effective": "2026-06-02",
        } } },
    ] });
    office.ask(1_001, Tool::RunPlan, &read);
    let mut office = office.restarted("copilot");
    office.decide(8, true);
    office.keep();

    let entries = entries(&office.archive);
    let events: Vec<Value> = (entries.iter())
        .map(|(_, payload)| serde_json::from_slice(payload).unwrap())
        .collect();
    let of = |kind: &str| -> Vec<usize> {
        let is_it = |at: &usize| events[*at]["event"] == kind;
        (0..events.len()).filter(is_it).collect()
    };
    let (proposed, decided) = (of("proposed"), of("decision"));
    assert_eq!(events[decided[0]]["flow"], json!(proposed[0]));
    // The second one was part of a plan, which began with a question.
    let plan = events[proposed[1]]["flow"].as_u64().unwrap();
    assert_eq!(events[usize::try_from(plan).unwrap()]["tool"], "nav");
    assert_eq!(events[decided[1]]["flow"], json!(plan));

    entries_agree(&office.archive).unwrap();
    let lied = rewritten(&office.archive, |at, said| {
        if at == decided[1] as u64 {
            said["flow"] = json!(proposed[0]);
        }
    });
    assert!(entries_agree(&lied).is_err());
}

/// `golden/history-v1.json` was written under the demo's keys by the first
/// version that could, and is not to be regenerated: people keep these files.
#[test]
fn a_history_somebody_kept_is_still_confirmed() {
    const DEMO_NOTARY: &str = "a09aa5f47a6759802ff955f8dc2d2a14a5c99d23be97f864127ff9383455a4f0";
    let key = Digest::from_hex(DEMO_NOTARY).unwrap();
    let key = VerifyingKey::from_bytes(&key.0).unwrap();
    let kept = serde_json::from_str(include_str!("golden/history-v1.json")).unwrap();
    let checked = Story::from_json(&kept).unwrap().check(&key).unwrap();
    let entries: Vec<_> = checked.told.iter().map(|t| t.entry).collect();
    assert_eq!((entries, checked.begins), (vec![2, 12, 16], Begins::First));
}

/// Says nothing where something has to be said, or files what it answered
/// where nobody looks for it: each is found.
#[test]
fn a_log_that_is_silent_about_a_link_is_refused_like_one_that_lies() {
    let (office, _) = told_three_times();
    let events: Vec<Value> = (entries(&office.archive).iter())
        .map(|(_, payload)| serde_json::from_slice(payload).unwrap())
        .collect();
    let mut links = 0;
    for (at, event) in (0_u64..).zip(&events) {
        // The first of all to have links shows that the log has them.
        for link in ["earlier", "flow"].into_iter().filter(|_| at > 0) {
            if event.get(link).is_some() {
                let silent = rewritten(&office.archive, |n, said| {
                    if n == at {
                        said.as_object_mut().unwrap().remove(link);
                    }
                });
                assert!(entries_agree(&silent).is_err(), "no `{link}` in entry {at}");
                links += 1;
            }
        }
    }
    assert!(links > 8, "{links}");

    // One call said to be part of the one before it.
    let custody = events.iter().rposition(|e| e["tool"] == "custody").unwrap() as u64;
    let mut longer = office.restarted("copilot");
    longer.ask(1_007, Tool::Custody, &json!({}));
    longer.keep();
    let office = longer;
    let lied = rewritten(&office.archive, |at, said| {
        if at == custody {
            said["flow"] = json!(custody - 2);
        }
    });
    let why = entries_agree(&lied).unwrap_err();
    assert!(why.contains("says that it is a plan"), "{why}");

    // An answer under a second secret, as if to a question never asked.
    let nav = custody - 2;
    let hidden = refiled(&office.archive, |at, said| {
        if at == nav {
            said["under"] = json!("f".repeat(32));
            said["earlier"] = Value::Null;
        }
    });
    let why = entries_agree(&hidden).unwrap_err();
    assert!(why.contains("a second secret"), "{why}");

    // An answer under a key of its own, which no question leads to.
    let (mut log, mut out) = (Log::new(notary()), Vec::new());
    for (at, (key, payload)) in (0..).zip(entries(&office.archive)) {
        let key = if at == nav + 1 { Digest([7; 32]) } else { key };
        log.append(key, &payload);
        write_entry(&mut out, &key, &payload);
    }
    write_head(&mut out, &log.sign(99));
    let why = entries_agree(&out).unwrap_err();
    assert!(why.contains("is not the answer"), "{why}");
}

fn filed(parts: &[&[u8]], salt: &Value) -> Digest {
    let salt = salt.as_str().map(str::as_bytes);
    Domain::Receipt.hash_parts(&[parts, salt.as_slice()].concat())
}

/// [`rewritten`], with every entry filed under what it then says.
fn refiled(archive: &[u8], change: impl Fn(u64, &mut Value)) -> Vec<u8> {
    let (mut log, mut out) = (Log::new(notary()), Vec::new());
    let mut answer = None;
    for (at, (key, payload)) in (0_u64..).zip(entries(archive)) {
        let mut said: Value = serde_json::from_slice(&payload).unwrap();
        change(at, &mut said);
        let cell = said["cell"]
            .as_u64()
            .map(|c| u32::try_from(c).unwrap().to_le_bytes());
        let key = match (answer.take(), cell, said["event"].as_str()) {
            (Some(key), ..) => key,
            (None, Some(cell), Some(kind)) => {
                if kind == "asked" {
                    let words = ["tool", "question"].map(|w| said[w].as_str().unwrap().as_bytes());
                    answer = Some(filed(&[&cell, words[0], words[1]], &said["under"]));
                }
                filed(&[&cell, kind.as_bytes(), &at.to_le_bytes()], &said["salt"])
            }
            _ => key,
        };
        let payload = laicai_core::canon::to_string(&said).unwrap();
        log.append(key, payload.as_bytes());
        write_entry(&mut out, &key, payload.as_bytes());
    }
    write_head(&mut out, &log.sign(99));
    out
}

/// Version 0.3.0 filed questions without a secret and named no earlier answer.
#[test]
fn what_was_answered_before_an_update_is_not_missing_from_a_history() {
    let mut office = Office::open();
    let mut said = vec![office.ask(1_000, Tool::Nav, &json!({}))];
    said.push(office.ask(1_001, Tool::Nav, &json!({})));
    office.ask(1_002, Tool::Custody, &json!({}));
    office.keep();
    office.archive = refiled(&office.archive, |_, said| {
        if let Some(event) = said.as_object_mut() {
            for new in ["salt", "under", "earlier", "flow"] {
                event.remove(new);
            }
        }
    });
    let public = notary().public();
    // As far as this log can say, somebody may have asked again since.
    let why = story(&office.archive, &public, 1, 0).unwrap_err();
    assert!(why.contains("ask the question once more"), "{why}");

    let mut office = office.restarted("copilot");
    said.push(office.ask(1_003, Tool::Nav, &json!({})));
    office.ask(1_004, Tool::Nav, &json!({ "top": 1 }));
    said.push(office.ask(1_005, Tool::Nav, &json!({})));
    office.keep();
    entries_agree(&office.archive).unwrap();
    let old = story(&office.archive, &public, 1, 0).unwrap();
    let new = story(&office.archive, &public, 7, 0).unwrap();
    assert_eq!(old, new);
    let checked = new.check(&public).unwrap();
    let told: Vec<_> = checked.told.iter().map(|t| t.answer.clone()).collect();
    assert_eq!((told, checked.begins), (said[1..].to_vec(), Begins::Unsaid));

    // The old ones alone, proven to be the latest that was filed like them.
    let mut short = new.to_json();
    short["answers"].as_array_mut().unwrap().truncate(1);
    let old = question(&json!("{}"), &Value::Null);
    let proof = together::prove(&office.archive, &public, &old, &[2, 3]);
    let proof = proof.unwrap().expect("no later one is filed there");
    let hashes = proof.inclusions.iter().map(Digest::to_hex);
    short["inclusions"] = json!(hashes.collect::<Vec<_>>());
    let steps = proof.fresh.path.iter();
    short["latest"] = json!(
        steps
            .map(|(b, h)| json!([b, h.to_hex()]))
            .collect::<Vec<_>>()
    );
    let why = Story::from_json(&short).unwrap().check(&public);
    assert!(why.unwrap_err().contains("ask the question once more"));
}

fn question(args: &Value, salt: &Value) -> Digest {
    let cell = ADLER.0.to_le_bytes();
    filed(&[&cell, b"nav", args.as_str().unwrap().as_bytes()], salt)
}

/// With another secret every question would be a new one, and the last answer
/// under the old one would look like the last there was.
#[test]
fn a_log_is_not_gone_on_with_under_another_secret() {
    let (office, _) = told_three_times();
    let (world, _) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let keys = Keys {
        pseudonyms: [3; 32],
        ..KEYS
    };
    let mut other = Gateway::new(world, grant, Policy::shipped(), &keys);
    let refused = other.resume_log(&office.archive);
    assert_eq!(refused, Err(NotResumed::OtherSecret(ADLER)));
}

/// Every entry again, each as `change` says: what it is filed under, and it.
fn again(
    archive: &[u8],
    change: impl Fn(u64, Digest, Vec<u8>) -> Option<(Digest, Vec<u8>)>,
) -> Vec<u8> {
    let (mut log, mut out) = (Log::new(notary()), Vec::new());
    for (at, (key, payload)) in (0..).zip(entries(archive)) {
        if let Some((key, payload)) = change(at, key, payload) {
            log.append(key, &payload);
            write_entry(&mut out, &key, &payload);
        }
    }
    write_head(&mut out, &log.sign(99));
    out
}

#[test]
fn an_answer_cannot_be_filed_where_nobody_looks_for_it() {
    let mut office = Office::open();
    for now in 0..3 {
        office.ask(1_000 + now, Tool::Nav, &json!({}));
    }
    office.keep();
    // As if another vendor's server had given it.
    for call in [Value::Null, json!(3)] {
        let forged = again(&office.archive, |at, key, payload| {
            let salt = json!("f".repeat(32));
            Some(if at == 4 {
                let mut said: Value = serde_json::from_slice(&payload).unwrap();
                said["earlier"] = json!("none of your business");
                (said["under"], said["call"]) = (salt, call.clone());
                (key, said.to_string().into_bytes())
            } else if at == 5 {
                let cell = ADLER.0.to_le_bytes();
                (filed(&[b"proxied", &cell, b"nav", b"{}"], &salt), payload)
            } else {
                (key, payload)
            })
        });
        entries_agree(&forged).expect_err("it is an answer of ours");
    }
    // Where the journal's position is filed, and with no question before it.
    let books = Domain::Receipt.hash_parts(&[&u32::MAX.to_le_bytes(), b"books"]);
    for books in [books, Domain::Receipt.hash_parts(&[&[0; 4], b"books"])] {
        let forged = again(&office.archive, |at, key, payload| match at {
            2 => None,
            3 => Some((books, payload)),
            _ => Some((key, payload)),
        });
        entries_agree(&forged).expect_err("it is no position");
    }
}

#[test]
fn a_booking_or_a_plan_cannot_keep_silent_about_what_led_to_it() {
    let (office, _) = told_three_times();
    let forged = rewritten(&office.archive, |_, said| {
        if said["event"] == "decision" && said["reservation"] == 8 {
            assert_eq!(said["decision"], "posted");
            said.as_object_mut().unwrap().remove("flow");
            said["reason"] = json!("no reservation 8");
        }
    });
    entries_agree(&forged).unwrap_err();

    let mut office = Office::open();
    let nav = json!({ "name": "a", "tool": "nav", "arguments": {} });
    let custody = json!({ "name": "b", "tool": "custody", "arguments": {} });
    office.ask(1_000, Tool::RunPlan, &json!({ "steps": [nav, custody] }));
    office.ask(1_001, Tool::RunPlan, &json!({ "steps": [nav] }));
    office.keep();
    entries_agree(&office.archive).unwrap();
    // The plan with one step, as if that had been a call of its own.
    let forged = rewritten(&office.archive, |at, said| {
        if at == 8 {
            assert_eq!(said["tool"], "run_plan");
            said.as_object_mut().unwrap().remove("flow");
        }
    });
    let why = entries_agree(&forged).unwrap_err();
    assert!(why.contains("the end of"), "{why}");
    // The plan with two, as if the first had been one.
    let forged = rewritten(&office.archive, |at, said| match at {
        2 => drop(said.as_object_mut().unwrap().remove("flow")),
        4 => said["flow"] = json!(2),
        _ => {}
    });
    let why = entries_agree(&forged).unwrap_err();
    assert!(why.contains("other steps than ran"), "{why}");
}

/// Everything an honest server does passes, also by itself and in a plan.
#[test]
fn an_overview_and_a_plan_with_one_in_it_agree() {
    let mut office = Office::open();
    let step = |name: &str, tool: &str| json!({ "name": name, "tool": tool, "arguments": {} });
    let plans = [
        vec!["overview"],
        vec!["nav", "overview", "custody"],
        vec!["overview", "overview"],
        vec!["nav", "custody", "exposure", "private_assets"],
    ];
    office.ask(1_000, Tool::Overview, &json!({}));
    office.keep();
    entries_agree(&office.archive).unwrap();
    office.ask(1_001, Tool::Nav, &json!({}));
    for tools in plans {
        let steps = ["a", "b", "c", "d"].into_iter().zip(tools);
        let steps: Vec<_> = steps.map(|(name, tool)| step(name, tool)).collect();
        office.ask(1_002, Tool::RunPlan, &json!({ "steps": steps }));
        office.ask(1_003, Tool::Overview, &json!({}));
        office.keep();
        entries_agree(&office.archive).unwrap();
    }
}

/// The machine can go down when half of a call is on the disk. The next start
/// says so in the log, wherever the log ends.
#[test]
fn a_call_that_a_crash_cut_short_is_said_to_be_so() {
    let mut office = Office::open();
    let nav = |name: &str| json!({ "name": name, "tool": "nav", "arguments": {} });
    office.ask(1_000, Tool::Nav, &json!({}));
    let fee = json!({ "name": "fee", "tool": "propose_booking", "arguments": {
        "id": 8, "reading": {
            "kind": "fee", "currency": "EUR", "amount": "11.00", "effective": "2026-06-02",
        },
    } });
    let plan = json!({ "steps": [nav("a"), nav("b"), fee] });
    office.ask(1_001, Tool::RunPlan, &plan);
    office.ask(1_002, Tool::Overview, &json!({}));
    office.keep();
    let all = entries(&office.archive);
    let (mut cut_short, mut whole) = (0, 0);
    for end in 0..=all.len() {
        // A head never comes between a question and its answer.
        let asks = |(_, payload): &(Digest, Vec<u8>)| {
            serde_json::from_slice::<Value>(payload).unwrap()["event"] == "asked"
        };
        if all[..end].last().is_some_and(asks) {
            continue;
        }
        let kept = again(&office.archive, |at, key, payload| {
            (usize::try_from(at).unwrap() < end).then_some((key, payload))
        });
        entries_agree(&kept).unwrap();
        let (world, _) = fixture::office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        let mut next = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        next.resume_log(&kept).unwrap();
        next.call(Tool::Nav, &json!({})).unwrap();
        let kept = [kept, next.take_archive()].concat();
        entries_agree(&kept).unwrap_or_else(|why| panic!("cut at {end}: {why}"));
        let says = has(&kept, br#""event":"cut short""#);
        *(if says { &mut cut_short } else { &mut whole }) += 1;
    }
    assert!(cut_short >= 4 && whole >= 4, "{cut_short} {whole}");
}

fn has(bytes: &[u8], word: &[u8]) -> bool {
    bytes.windows(word.len()).any(|at| at == word)
}

/// An office file can lose the security that a proposal is about. It can then
/// only be declined, and the log still says what it began with.
#[test]
fn what_nobody_can_explain_after_a_restart_still_leads_back() {
    let mut office = Office::open();
    office.ask(1_000, Tool::Nav, &json!({}));
    office.propose(1_001, 7);
    office.keep();
    office.archive = rewritten(&office.archive, |_, said| {
        if said["event"] == "proposed" {
            said["brief"]["reading"]["kind"] = json!("what there is no more");
        }
    });
    let mut office = office.restarted("copilot");
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    let why = office.gateway.decide(7, &ben, true, true).unwrap_err().0;
    assert!(why.contains("only be declined"), "{why}");
    office.decide(7, false);
    office.keep();
    entries_agree(&office.archive).unwrap();
}

/// A server that signs that one answer came before another to something else
/// gets no history of the two confirmed.
#[test]
fn a_history_is_of_one_question() {
    let mut office = Office::open();
    office.ask(1_000, Tool::Nav, &json!({}));
    office.ask(1_001, Tool::Nav, &json!({ "top": 1 }));
    office.keep();
    let lied = rewritten(&office.archive, |at, said| {
        if at == 2 {
            said["earlier"] = json!(1);
        }
    });
    let public = notary().public();
    let entries = entries(&lied);
    let proof = together::prove(&lied, &public, &entries[3].0, &[0, 1, 2, 3]);
    let proof = proof.unwrap().unwrap();
    let text = |at: usize| String::from_utf8(entries[at].1.clone()).unwrap();
    let one = |at: usize| json!({ "entry": at, "asked": text(at - 1), "answer": text(at) });
    let mut file = story(&office.archive, &public, 3, 0).unwrap().to_json();
    file["answers"] = json!([one(1), one(3)]);
    file["head"] = json!(proof.head.to_line());
    file["inclusions"] = json!([]);
    let latest = proof.fresh.path.iter();
    file["latest"] = latest
        .map(|(bit, hash)| json!([bit, hash.to_hex()]))
        .collect();
    assert_eq!(proof.inclusions, []);
    let why = Story::from_json(&file).unwrap().check(&public).unwrap_err();
    assert!(why.contains("answers another question"), "{why}");
}

/// Whoever is given a history has one client's secret with it.
#[test]
fn no_two_clients_questions_are_filed_under_one_secret() {
    let under = |cell| {
        let (world, _) = fixture::office();
        let grant = Grant::new("copilot", cell, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        gateway.call(Tool::Nav, &json!({})).unwrap();
        let asked = entries(gateway.archive()).remove(0).1;
        let asked: Value = serde_json::from_slice(&asked).unwrap();
        asked["under"].as_str().unwrap().to_owned()
    };
    assert_ne!(under(ADLER), under(BRANDT));
}

/// The answer is written with its question, so a log that is whole has both.
#[test]
fn a_log_does_not_end_with_a_question() {
    let mut office = Office::open();
    office.ask(1_000, Tool::Nav, &json!({}));
    office.ask(1_001, Tool::Custody, &json!({}));
    office.keep();
    let (mut log, mut out) = (Log::new(notary()), Vec::new());
    for (key, payload) in &entries(&office.archive)[..3] {
        log.append(*key, payload);
        write_entry(&mut out, key, payload);
    }
    write_head(&mut out, &log.sign(99));
    let why = entries_agree(&out).unwrap_err();
    assert!(why.contains("without its answer"), "{why}");
}

/// The gateway adds the documents behind a booking to the sources that the
/// agent named. It does not put one in the place of another.
#[test]
fn a_plan_that_named_one_source_is_not_said_to_have_named_another() {
    let mut office = Office::open();
    let rows = office.ask(1_000, Tool::Transactions, &json!({}));
    let rows = rows["transactions"].as_array().unwrap();
    let mut memos = rows.iter().filter_map(|row| row["memo"].as_str());
    let (one, other) = (memos.next().unwrap(), memos.next().unwrap());
    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "1.00", "effective": "2026-06-02" });
    let book = json!({ "id": 7, "reading": fee, "sources": [one] });
    let step = json!({ "name": "a", "tool": "propose_booking", "arguments": book });
    office.ask(1_001, Tool::RunPlan, &json!({ "steps": [step] }));
    office.keep();
    entries_agree(&office.archive).unwrap();
    let forged = retold(&office.archive, |_, said| {
        if said["event"] == "asked" && said["tool"] == "run_plan" {
            let question = said["question"].as_str().unwrap();
            assert!(question.contains(one));
            said["question"] = json!(question.replace(one, other));
        }
    });
    let why = entries_agree(&forged).unwrap_err();
    assert!(why.contains("other steps than ran"), "{why}");
}

/// [`refiled`], with every `earlier` made to fit what the entries now ask.
/// Only what they say about each other can give them away.
fn retold(archive: &[u8], change: impl Fn(u64, &mut Value)) -> Vec<u8> {
    let changed = refiled(archive, change);
    let mut latest = BTreeMap::new();
    let mut links = BTreeMap::new();
    for (at, (_, payload)) in (0_u64..).zip(entries(&changed)) {
        let said: Value = serde_json::from_slice(&payload).unwrap();
        if said["event"] == "asked" {
            let what = [&said["cell"], &said["tool"], &said["question"]].map(Value::to_string);
            links.insert(at, latest.insert(what, at + 1));
        }
    }
    refiled(&changed, |at, said| {
        if let Some(earlier) = links.get(&at) {
            said["earlier"] = json!(earlier);
        }
    })
}

/// What a call made of others says that it asked was asked, by the same agent
/// for the same client.
#[test]
fn a_part_of_a_call_cannot_be_passed_off_as_another_question() {
    let step = |name: &str, tool: &str| json!({ "name": name, "tool": tool, "arguments": {} });
    let plan = json!({ "steps": [step("a", "nav"), step("b", "custody")] });
    for (tool, args) in [(Tool::RunPlan, &plan), (Tool::Overview, &json!({}))] {
        let mut office = Office::open();
        office.ask(1_000, Tool::Nav, &json!({}));
        office.ask(1_001, tool, args);
        office.ask(1_002, Tool::Nav, &json!({}));
        office.keep();
        entries_agree(&retold(&office.archive, |_, _| {})).unwrap();
        for (field, instead) in [
            ("question", json!("{\"top\":200}")),
            ("cell", json!(99)),
            ("agent", json!("mallory")),
        ] {
            let forged = retold(&office.archive, |at, said| {
                if at == 2 {
                    assert_eq!(said["tool"], "nav");
                    said[field] = instead.clone();
                }
            });
            entries_agree(&forged).expect_err(field);
        }
    }
}

#[test]
fn a_booking_is_posted_once_and_not_without_a_proposal() {
    let mut office = Office::open();
    office.ask(1_000, Tool::Nav, &json!({}));
    for id in [7, 8] {
        office.propose(1_001, id);
        office.decide(id, true);
    }
    office.keep();
    entries_agree(&office.archive).unwrap();
    let mut first = Value::Null;
    for (_, payload) in entries(&office.archive) {
        let said: Value = serde_json::from_slice(&payload).unwrap();
        if said["event"] == "decision" && said["reservation"] == 7 {
            first = said["flow"].clone();
        }
    }
    let of_8 = |said: &Value| said["event"] == "decision" && said["reservation"] == 8;
    let unheard = retold(&office.archive, |_, said| {
        if of_8(said) {
            said["reservation"] = json!(77);
            said.as_object_mut().unwrap().remove("flow");
        }
    });
    entries_agree(&unheard).expect_err("nobody proposed 77");
    let twice = retold(&office.archive, |_, said| {
        if of_8(said) {
            (said["reservation"], said["flow"]) = (json!(7), first.clone());
        }
    });
    let why = entries_agree(&twice).unwrap_err();
    assert!(why.contains("decided before"), "{why}");
}

/// Version 0.3.0 could go down between a proposal and its answer, and did not
/// write that down. Its log is still an honest one after an update.
#[test]
fn what_an_older_version_left_half_done_is_not_held_against_it() {
    let mut office = Office::open();
    office.ask(1_000, Tool::Nav, &json!({}));
    office.propose(1_001, 7);
    office.keep();
    office.archive = again(&office.archive, |at, key, payload| {
        (at < 3).then_some((key, payload))
    });
    let mut office = office.restarted("copilot");
    office.decide(7, false);
    office.keep();
    let cut_short = |payload: &[u8]| has(payload, b"cut short");
    let without = again(&office.archive, |_, key, payload| {
        (!cut_short(&payload)).then_some((key, payload))
    });
    office.archive = refiled(&without, |_, said| {
        if let Some(event) = said.as_object_mut() {
            for new in ["salt", "under", "earlier", "flow"] {
                event.remove(new);
            }
        }
    });
    let mut office = office.restarted("copilot");
    office.ask(1_002, Tool::Nav, &json!({}));
    office.ask(1_003, Tool::Custody, &json!({}));
    office.keep();
    entries_agree(&office.archive).unwrap();
}
