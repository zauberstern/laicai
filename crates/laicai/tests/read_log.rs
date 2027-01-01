//! What an auditor can read in an archive: who was told what.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

fn laicai(args: &[&str], stdin: &str) -> (bool, String, String) {
    let mut child = Command::new(LAICAI)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let done = child.wait_with_output().unwrap();
    (
        done.status.success(),
        String::from_utf8(done.stdout).unwrap(),
        String::from_utf8(done.stderr).unwrap(),
    )
}

#[test]
fn the_archive_says_who_asked_what_and_what_they_were_told() {
    let dir = std::env::temp_dir().join(format!("laicai-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("answers.log");
    let _ = std::fs::remove_file(&archive);
    let archive = archive.to_str().unwrap();

    // Two agents, for two clients, one after the other on one log.
    let mut notary = String::new();
    for (agent, cell, tools) in [("copilot", "1", "nav,transactions"), ("scribe", "2", "nav")] {
        let (_, token, _) = laicai(
            &[
                "token",
                "--demo-keys",
                "--cell",
                cell,
                "--agent",
                agent,
                "--tools",
                tools,
            ],
            "",
        );
        let ask = |name: &str, args: &Value| {
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": { "name": name, "arguments": args } })
            .to_string()
                + "\n"
        };
        let asked = ask("nav", &json!({})) + &ask("transactions", &json!({ "limit": 1 }));
        let (ok, _, said) = laicai(
            &[
                "serve",
                "--demo-keys",
                "--token",
                token.trim(),
                "--archive",
                archive,
            ],
            &asked,
        );
        assert!(ok, "{said}");
        notary = said
            .lines()
            .find_map(|l| l.split("notary ").nth(1))
            .unwrap()
            .to_owned();
    }

    let read = |more: &[&str]| -> Vec<Value> {
        let args = [&["read-log", archive, "--notary", &notary], more].concat();
        let (ok, out, said) = laicai(&args, "");
        assert!(ok, "{said}");
        out.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let all = read(&[]);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0]["agent"], "copilot");
    assert_eq!(all[0]["cell"], 1);
    assert_eq!(all[0]["tool"], "nav");
    assert_eq!(all[0]["answer"]["nav"], "408952.96");
    assert_eq!(all[1]["question"], r#"{"limit":1}"#);

    // What was refused names its asker as well.
    let scribe = read(&["--agent", "scribe"]);
    assert_eq!(scribe.len(), 2);
    assert_eq!(scribe[1]["event"], "refused");
    assert_eq!(scribe[1]["tool"], "transactions");
    assert_eq!(scribe[1]["question"], r#"{"limit":1}"#);
    assert_eq!(read(&["--cell", "1", "--tool", "nav"]).len(), 1);

    // Nothing is shown from a log the notary did not sign as it stands.
    let mut bytes = std::fs::read(archive).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(archive, bytes).unwrap();
    let (ok, out, _) = laicai(&["read-log", archive, "--notary", &notary], "");
    assert!(!ok && out.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// The office of `examples/`, served twice, then its log read by someone who
/// has the public key.
#[test]
fn a_booking_and_a_history_can_be_read_out_of_the_log() {
    let dir = std::env::temp_dir().join(format!("laicai-story-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (archive, journal, story) = (file("log"), file("journal"), file("story"));
    let office = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/office.json");
    let ask = |name: &str, args: &Value| {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": args } })
        .to_string()
            + "\n"
    };
    let serve = |asked: &str| {
        let token = ["token", "--demo-keys", "--cell", "1"];
        let (_, token, _) = laicai(&token, "");
        let mut args = vec!["serve", "--demo-keys", "--office", office];
        args.extend(["--token", token.trim()]);
        args.extend(["--archive", &archive, "--journal", &journal]);
        let (ok, _, said) = laicai(&args, asked);
        assert!(ok, "{said}");
        let notary = said.lines().find_map(|l| l.split("notary ").nth(1));
        notary.unwrap().to_owned()
    };
    let nav = ask("nav", &json!({}));
    let fee = json!({ "id": 7, "reading": { "kind": "fee", "amount": "10.00",
                      "currency": "EUR", "effective": "2026-05-15" } });
    serve(&(nav.clone() + &ask("propose_booking", &fee) + &nav));
    let notary = serve(&nav);
    let read = |command: &str, path: &str, more: &[&str]| {
        let (ok, out, said) = laicai(&[&[command, path, "--notary", &notary], more].concat(), "");
        let lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
        (ok, lines.collect::<Vec<Value>>(), said)
    };

    let (_, all, _) = read("read-log", &archive, &[]);
    let number = |line: &Value| line["entry"].as_u64().unwrap().to_string();
    let proposed = all.iter().find(|l| l["event"] == "proposed").unwrap();
    let answered = all.iter().find(|l| l["tool"] == "propose_booking");
    let answered = answered.unwrap();
    for from in [proposed, answered] {
        let (ok, flow, said) = read("read-log", &archive, &["--flow", &number(from)]);
        assert!(ok, "{said}");
        assert_eq!(flow, [proposed.clone(), answered.clone()]);
    }
    let (ok, _, said) = read("read-log", &archive, &["--flow", "999"]);
    assert!(!ok && said.contains("no entry 999"), "{said}");

    let worth: Vec<_> = all.iter().filter(|l| l["tool"] == "nav").collect();
    assert_eq!(worth.len(), 3);
    let (ok, history, said) = read("history", &archive, &["--entry", &number(worth[1])]);
    assert!(ok, "{said}");
    let mut history = history[0].clone();
    std::fs::write(&story, history.to_string()).unwrap();
    let (ok, told, said) = read("check-history", &story, &[]);
    assert!(ok && said.contains("these are all there were"), "{said}");
    assert!(
        told.iter()
            .map(|t| &t["answer"])
            .eq(worth.iter().map(|w| &w["answer"]))
    );

    // One answer fewer, and it is not a history any more.
    history["answers"].as_array_mut().unwrap().remove(1);
    std::fs::write(&story, history.to_string()).unwrap();
    let (ok, told, said) = read("check-history", &story, &[]);
    assert!(
        !ok && told.is_empty() && said.contains("which is not here"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_proposal_that_gave_way_at_the_start_is_on_the_record_unasked() {
    gives_way(false);
    gives_way(true);
}

/// With settled history on the disk, or without.
fn gives_way(paged: bool) {
    let dir = std::env::temp_dir().join(format!("laicai-gave-way-{paged}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (office, archive, journal) = (file("office"), file("log"), file("journal"));
    let history = file("history");
    let example = include_str!("../../../examples/office.json");
    std::fs::write(&office, example).unwrap();
    let serve = |tools: &str, asked: &str| {
        let (_, token, _) = laicai(
            &["token", "--demo-keys", "--cell", "1", "--tools", tools],
            "",
        );
        let files = ["--archive", &archive, "--journal", &journal];
        let mut args = vec!["serve", "--demo-keys", "--office", &office];
        args.extend(["--token", token.trim()]);
        args.extend(files);
        if paged {
            args.extend(["--history", &history]);
        }
        let (ok, answered, said) = laicai(&args, asked);
        assert!(ok, "{said}");
        answered
    };
    let propose = |id: u64, amount: &str| {
        let fee = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "propose_booking", "arguments": { "id": id, "reading": {
                "kind": "fee", "amount": amount, "currency": "EUR",
                "effective": "2026-05-15" } } } });
        let answered = serve("propose_booking", &format!("{fee}\n"));
        assert!(answered.contains("reserved"), "{answered}");
    };
    propose(7, "200000.00");

    // The bank has since paid out more than the proposal leaves.
    let mut grown: Value = serde_json::from_str(example).unwrap();
    let lines = grown["clients"][0]["transactions"].as_array_mut().unwrap();
    lines.push(json!({ "date": "2026-05-18", "paid": "100000.00" }));
    std::fs::write(&office, grown.to_string()).unwrap();
    // Nobody asks this one anything.
    serve("nav", "");
    // The hold stays gone after the next start too, which leaves room for
    // this one, and is not let go twice.
    propose(8, "140000.00");
    let log = std::fs::read(&archive).unwrap();
    let log = String::from_utf8_lossy(&log);
    assert_eq!(log.matches("gave way").count(), 1);
    assert!(!log.contains(r#""at":0"#));
    let _ = std::fs::remove_dir_all(dir);
}
