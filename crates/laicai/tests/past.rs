//! `laicai report` and `laicai reproduce`, on files a real server wrote.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const OFFICE: &str = include_str!("../../../examples/office.json");

/// Runs the binary; whether it passed, and all it said.
fn laicai(args: &[&str], stdin: &str) -> (bool, String) {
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
    let ran = child.wait_with_output().unwrap();
    let said =
        String::from_utf8_lossy(&ran.stdout).into_owned() + &String::from_utf8_lossy(&ran.stderr);
    (ran.status.success(), said)
}

/// What a server left behind after one session.
struct Left {
    dir: PathBuf,
    notary: String,
}

impl Left {
    /// An office served over stdio, asked `calls` in order.
    fn after(name: &str, calls: &[(&str, Value)]) -> Left {
        let dir = std::env::temp_dir().join(format!("laicai-past-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("office.json"), OFFICE).unwrap();
        let mut left = Left {
            dir,
            notary: String::new(),
        };
        let (_, token) = laicai(&["token", "--cell", "1", "--demo-keys"], "");
        let token = token.lines().next().unwrap().to_owned();
        let requests: Vec<String> = calls
            .iter()
            .map(|(tool, arguments)| {
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": { "name": tool, "arguments": arguments } })
                .to_string()
            })
            .collect();
        let requests = requests.join("\n") + "\n";
        let (served, said) = laicai(
            &[
                "serve",
                "--demo-keys",
                "--token",
                &token,
                "--office",
                &left.path("office.json"),
                "--archive",
                &left.path("answers.log"),
                "--journal",
                &left.path("books.journal"),
            ],
            &requests,
        );
        assert!(served, "{said}");
        said.split_once("notary ").unwrap().1[..64].clone_into(&mut left.notary);
        left
    }

    fn path(&self, file: &str) -> String {
        self.dir.join(file).to_str().unwrap().to_owned()
    }

    /// The log's number for the answer `tool` gave.
    fn entry(&self, tool: &str) -> String {
        let archive = self.path("answers.log");
        let (read, said) = laicai(
            &[
                "read-log",
                &archive,
                "--notary",
                &self.notary,
                "--tool",
                tool,
            ],
            "",
        );
        assert!(read, "{said}");
        let line: Value = serde_json::from_str(said.lines().next().unwrap()).unwrap();
        line["entry"].to_string()
    }

    fn reproduce(&self, entry: &str, more: &[&str]) -> (bool, String) {
        let (archive, journal, office) = (
            self.path("answers.log"),
            self.path("books.journal"),
            self.path("office.json"),
        );
        let mut args = vec![
            "reproduce",
            &archive,
            "--entry",
            entry,
            "--notary",
            &self.notary,
            "--journal",
            &journal,
            "--office",
            &office,
        ];
        args.extend(more);
        laicai(&args, "")
    }
}

impl Drop for Left {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_archived_answer_is_reproduced_or_the_difference_is_shown() {
    let left = Left::after(
        "answers",
        &[
            ("nav", json!({})),
            ("exposure", json!({ "top": 3 })),
            ("transactions", json!({ "limit": 5 })),
            ("verify_claims", json!({ "text": "250.000 Euro" })),
            ("no_such_tool", json!({})),
        ],
    );
    let nav = left.entry("nav");
    let (same, said) = left.reproduce(&nav, &[]);
    assert!(same, "{said}");
    assert!(said.contains("`nav` for client 1"), "{said}");
    assert!(said.contains("give the same answer"), "{said}");

    // The log says what was asked, arguments and all.
    let (same, said) = left.reproduce(&left.entry("exposure"), &[]);
    assert!(same && said.contains("but for `refresh`"), "{said}");
    let (same, said) = left.reproduce(&left.entry("transactions"), &["--demo-keys"]);
    assert!(
        same && said.contains("but for `memo` and `documents`"),
        "{said}"
    );
    let (same, said) = left.reproduce(&left.entry("verify_claims"), &[]);
    assert!(!same && said.contains("not from the books alone"), "{said}");
    let (found, said) = left.reproduce("99", &[]);
    assert!(!found && said.contains("numbered from 0"), "{said}");

    // Another latest price in the office file, and the answer is another
    // answer.
    let priced = OFFICE.replacen(
        r#""date": "2025-12-31", "price": ""#,
        r#""date": "2025-12-31", "price": "1"#,
        1,
    );
    assert_ne!(priced, OFFICE);
    std::fs::write(left.path("office.json"), priced).unwrap();
    let (same, said) = left.reproduce(&nav, &[]);
    assert!(!same && said.contains("does NOT reproduce"), "{said}");
}

#[test]
fn a_report_reads_the_journal_at_a_day_and_a_moment() {
    let left = Left::after("report", &[("nav", json!({}))]);
    let (journal, office) = (left.path("books.journal"), left.path("office.json"));
    let before = std::fs::read(&journal).unwrap();
    let report = |more: &[&str]| {
        let mut args = vec![
            "report",
            "--journal",
            &journal,
            "--office",
            &office,
            "--cell",
            "1",
        ];
        args.extend(more);
        laicai(&args, "")
    };
    let (good, said) = report(&[]);
    assert!(good && said.contains("250252.96 EUR"), "{said}");
    // Nothing had happened yet, and nothing was yet known.
    let (good, said) = report(&["--on", "2024-12-31"]);
    assert!(good && said.contains("nothing"), "{said}");
    let (good, said) = report(&["--known-at", "0"]);
    assert!(good && said.contains("now: 250252.96 EUR"), "{said}");
    // The book has not been to the year 2100, so what it will know then
    // can still change, and the statement may not claim otherwise.
    let (good, said) = report(&["--known-at", "2100-01-01"]);
    assert!(good && said.contains("may still change"), "{said}");
    assert!(!said.contains("as known when"), "{said}");
    let (good, said) = report(&["--known-at", "2026-02-30"]);
    assert!(!good && said.contains("yyyy-mm-dd"), "{said}");
    let args = [
        "report",
        "--journal",
        &journal,
        "--office",
        &office,
        "--cell",
        "9",
    ];
    let (good, said) = laicai(&args, "");
    assert!(!good && said.contains("no client 9"), "{said}");
    assert_eq!(std::fs::read(&journal).unwrap(), before);
}

/// All clients from one reading say what each says alone.
#[test]
fn every_client_is_reported_as_it_is_alone() {
    let left = Left::after("everyone", &[("nav", json!({}))]);
    let (journal, office) = (left.path("books.journal"), left.path("office.json"));
    let from = ["report", "--journal", &journal, "--office", &office];
    let clients: Value = serde_json::from_str(OFFICE).unwrap();
    let clients = clients["clients"].as_array().unwrap();
    assert!(clients.len() > 1);
    for more in [
        &[][..],
        &["--on", "2025-06-30"],
        &["--on", "2025-06-30", "--known-at", "0"],
    ] {
        let of = |whose: &[&str]| {
            let (good, said) = laicai(&[&from, whose, more].concat(), "");
            assert!(good, "{said}");
            said
        };
        let mut cells: Vec<u64> = clients
            .iter()
            .map(|c| c["cell"].as_u64().unwrap())
            .collect();
        cells.sort_unstable();
        let alone = cells.iter().map(|cell| of(&["--cell", &cell.to_string()]));
        assert_eq!(of(&["--every-client"]), alone.collect::<String>());
    }
    // One or the other, and not neither.
    for whose in [&[][..], &["--cell", "1", "--every-client"]] {
        let (good, said) = laicai(&[&from, whose].concat(), "");
        assert!(!good && said.contains("--every-client"), "{said}");
    }
}

#[test]
fn an_office_that_has_grown_can_still_be_asked_about_before() {
    let left = Left::after("grown", &[("nav", json!({}))]);
    let mut office: Value = serde_json::from_str(OFFICE).unwrap();
    let lines = office["clients"][0]["transactions"].as_array_mut().unwrap();
    let line = lines[0].clone();
    lines.push(line);
    std::fs::write(left.path("office.json"), office.to_string()).unwrap();
    let (same, said) = left.reproduce(&left.entry("nav"), &[]);
    assert!(same, "{said}");
}
