//! `serve --inbox`: the real server, files in a real folder, and a
//! restart on the same files.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const OFFICE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/three-banks.json"
);
const DAY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/inbox");

fn run(args: &[&str]) -> (bool, String) {
    let out = Command::new(LAICAI).args(args).output().unwrap();
    let said =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), said)
}

/// A deployment: its two files and the folder the banks' files go in.
struct Office(PathBuf);

impl Office {
    fn new(name: &str) -> Office {
        let dir = std::env::temp_dir().join(format!("laicai-inbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inbox")).unwrap();
        Office(dir)
    }

    fn path(&self, file: &str) -> String {
        self.0.join(file).to_str().unwrap().to_owned()
    }

    /// Puts `text` in the inbox as `name`, as if it had lain there a
    /// minute.
    fn drop_in(&self, name: &str, text: &[u8]) {
        let path = self.0.join("inbox").join(name);
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
    }

    fn the_days_files(&self) {
        for entry in std::fs::read_dir(DAY).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            self.drop_in(&name, &std::fs::read(entry.path()).unwrap());
        }
    }

    fn serve(&self) -> Server {
        let (_, token) = run(&["token", "--cell", "1", "--demo-keys"]);
        let mut child = Command::new(LAICAI)
            .args(["serve", "--demo-keys", "--office", OFFICE])
            .args(["--token", token.lines().next().unwrap()])
            .args(["--archive", &self.path("answers.log")])
            .args(["--journal", &self.path("books.journal")])
            .args(["--inbox", &self.path("inbox")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Server {
            stdin: child.stdin.take(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }

    /// Whether the log audits, and what the auditor said.
    fn audit(&self, notary: &str) -> (bool, String) {
        run(&["verify-log", &self.path("answers.log"), "--notary", notary])
    }

    /// How many entries of the log say a file was received.
    fn received(&self, notary: &str) -> usize {
        let (read, said) = run(&["read-log", &self.path("answers.log"), "--notary", notary]);
        assert!(read, "{said}");
        said.matches(r#""event":"received""#).count()
    }
}

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments } });
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        let result = &reply["result"];
        let answer = result.get("structuredContent").unwrap_or(result);
        answer.get("data").unwrap_or(answer).clone()
    }

    /// The handles of the documents dated the day of the files, newest
    /// first, each with what `read_document` says it is.
    fn documents(&mut self) -> Vec<(String, String)> {
        let listed = self.call("transactions", &json!({ "limit": 50 }));
        let handles: Vec<String> = listed["documents"]
            .as_array()
            .unwrap_or_else(|| panic!("{listed}"))
            .iter()
            .filter(|d| d["date"] == "2026-12-23")
            .map(|d| d["document"].as_str().unwrap().to_owned())
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                let read = self.call("read_document", &json!({ "document": handle }));
                (handle, read["kind"].as_str().unwrap_or_default().to_owned())
            })
            .collect()
    }

    fn handle(&mut self, kind: &str) -> String {
        let found = self.documents();
        let (handle, _) = found
            .iter()
            .find(|(_, is)| is == kind)
            .unwrap_or_else(|| panic!("no {kind} among {found:?}"));
        handle.clone()
    }

    fn propose(&mut self, id: u64, movements: &str) -> Value {
        let plan = json!({
            "steps": [
                { "name": "file", "tool": "read_document",
                  "arguments": { "document": movements, "movement": 1 } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": 2,
                    "reading": { "$from": "file", "at": "/reading" },
                    "evidence": { "$from": "file", "at": "/evidence" } } },
            ],
            "return": ["booking"],
        });
        self.call("run_plan", &plan)["results"][0]["data"].clone()
    }

    /// Closes its input and waits; what it said on standard error, and
    /// the notary's key from there.
    fn stop(mut self) -> (String, String) {
        drop(self.stdin.take());
        let mut said = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut said)
            .unwrap();
        assert!(self.child.wait().unwrap().success(), "{said}");
        let notary = said.split_once("notary ").unwrap().1[..64].to_owned();
        (said, notary)
    }
}

fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

#[test]
fn a_days_files_are_taken_from_the_folder_and_a_restart_changes_nothing() {
    let office = Office::new("day");
    office.the_days_files();
    let mut server = office.serve();
    let found = server.documents();
    assert_eq!(found.len(), 5, "{found:?}");
    let holdings = server.handle("holdings_statement");
    let report = server.call("reconcile", &json!({ "document": holdings }));
    assert_eq!(report["clean"], false, "{report}");
    // Which line, and the book's side of it: none of the file's figures.
    assert_eq!(report["breaks"][0]["book"], "900.000000", "{report}");
    assert!(!report.to_string().contains("920"), "{report}");
    let movements = server.handle("movements_statement");
    let first = server.propose(1, &movements);
    assert_eq!(first["status"], "reserved", "{first}");
    let (said, notary) = server.stop();
    assert_eq!(said.matches("laicai: inbox: ").count(), 5, "{said}");
    assert!(said.contains("holdings_statement of 20261223 for client 1 at custodian 2"));
    let (audits, why) = office.audit(&notary);
    assert!(audits, "{why}");
    assert_eq!(office.received(&notary), 5);

    // The files are still there, and so is the proposal.
    assert!(exists(&office.path("inbox/nordsee-20261223-cash.fin")));
    let mut server = office.serve();
    assert_eq!(server.documents().len(), 5);
    let movements = server.handle("movements_statement");
    let again = server.propose(2, &movements);
    assert_eq!(again["status"], "refused", "{again}");
    assert!(again.to_string().contains("proposal 1 is of it"), "{again}");
    let (_, notary) = server.stop();
    let (audits, why) = office.audit(&notary);
    assert!(audits, "{why}");
    assert_eq!(office.received(&notary), 5);
}

#[test]
fn a_log_that_ends_with_a_file_coming_in_still_audits() {
    let office = Office::new("quiet");
    office.the_days_files();
    // Started, and stopped before anybody asked anything.
    let (_, notary) = office.serve().stop();
    let (audits, why) = office.audit(&notary);
    assert!(audits, "{why}");
    assert_eq!(office.received(&notary), 5);
}

#[test]
fn a_file_finished_later_under_the_same_name_is_read_then() {
    let office = Office::new("late");
    let whole = std::fs::read(format!("{DAY}/nordsee-20261223-holdings.fin")).unwrap();
    office.drop_in("holdings.fin", &whole[..whole.len() / 2]);
    let mut server = office.serve();
    assert_eq!(server.documents().len(), 0);
    office.drop_in("holdings.fin", &whole);
    // And a file that is not text all through: the bank's free text in
    // an older encoding.
    let cash = std::fs::read(format!("{DAY}/nordsee-20261223-cash.fin")).unwrap();
    let mut latin = Vec::new();
    for line in cash.split_inclusive(|b| *b == b'\n') {
        latin.extend_from_slice(line);
        if line.starts_with(b":25:") {
            latin.extend_from_slice(b":86:GEB\xdcHR\n");
        }
    }
    office.drop_in("cash.fin", &latin);
    let found = server.documents();
    assert_eq!(found.len(), 2, "{found:?}");
    let (said, _) = server.stop();
    assert!(said.contains("holdings.fin: not a statement"), "{said}");
    assert!(said.contains("holdings.fin: holdings_statement"), "{said}");
    assert!(said.contains("cash.fin: cash_statement"), "{said}");
}
