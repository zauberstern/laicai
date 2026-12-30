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
struct Office(PathBuf, &'static str);

impl Office {
    fn new(name: &str) -> Office {
        Office::of(name, OFFICE)
    }

    fn of(name: &str, file: &'static str) -> Office {
        let dir = std::env::temp_dir().join(format!("laicai-inbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inbox")).unwrap();
        Office(dir, file)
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
        self.start(self.1, &["--journal", &self.path("books.journal")])
    }

    fn start(&self, office: &str, more: &[&str]) -> Server {
        let (_, token) = run(&["token", "--cell", "1", "--demo-keys"]);
        let mut child = Command::new(LAICAI)
            .args(["serve", "--demo-keys", "--office", office])
            .args(["--token", token.lines().next().unwrap()])
            .args(["--archive", &self.path("answers.log")])
            .args(more)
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

    /// How many entries of the log say a bank's file was received.
    fn received(&self, notary: &str) -> usize {
        self.logged(notary, "received")
    }

    /// How many entries of the log record this kind of event.
    fn logged(&self, notary: &str, event: &str) -> usize {
        let (read, said) = run(&["read-log", &self.path("answers.log"), "--notary", notary]);
        assert!(read, "{said}");
        said.matches(&format!(r#""event":"{event}""#)).count()
    }

    /// Asks the books again what entry `entry` of the log answered.
    fn reproduce(&self, notary: &str, entry: &str) -> (bool, String) {
        run(&[
            "reproduce",
            &self.path("answers.log"),
            "--entry",
            entry,
            "--notary",
            notary,
            "--journal",
            &self.path("books.journal"),
            "--office",
            self.1,
        ])
    }

    /// The log's numbers for the answers `tool` gave, in order.
    fn entries(&self, notary: &str, tool: &str) -> Vec<String> {
        let archive = self.path("answers.log");
        let (read, said) = run(&["read-log", &archive, "--notary", notary, "--tool", tool]);
        assert!(read, "{said}");
        said.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .map(|line| line["entry"].to_string())
            .collect()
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
    // The second it was asked in is no figure of the file's, and for ten
    // seconds in every thousand it has these digits in it.
    let mut figures = report.clone();
    figures["as_of"].take();
    assert!(!figures.to_string().contains("920"), "{report}");
    let movements = server.handle("movements_statement");
    let first = server.propose(1, &movements);
    assert_eq!(first["status"], "reserved", "{first}");
    let (said, notary) = server.stop();
    assert_eq!(said.matches("laicai: inbox: ").count(), 6, "{said}");
    assert!(said.contains("holdings_statement of 20261223 for client 1 at custodian 2"));
    assert!(said.contains(
        "kurse-20261223.csv: prices taken: 4, of them in place of another: 0; lines for securities the office does not have: 1"
    ));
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

#[test]
fn a_statement_in_iso_20022_is_held_against_the_book_as_the_one_in_swift_is() {
    let swift = std::fs::read(format!("{DAY}/nordsee-20261223-cash.fin")).unwrap();
    let iso = std::fs::read(format!("{DAY}/../iso20022/nordsee-20261223-cash.xml")).unwrap();
    let report = |name: &str, file: &str, text: &[u8]| {
        let office = Office::new(name);
        office.drop_in(file, text);
        let mut server = office.serve();
        let cash = server.handle("cash_statement");
        let mut report = server.call("reconcile", &json!({ "document": cash }));
        report["as_of"].take();
        let (said, _) = server.stop();
        assert!(
            said.contains("cash_statement of 20261223 for client 1 at custodian 2"),
            "{said}"
        );
        // A restart reads the file again and logs it no second time.
        let mut server = office.serve();
        assert_eq!(server.handle("cash_statement"), cash);
        let (_, notary) = server.stop();
        assert!(office.audit(&notary).0);
        assert_eq!(office.received(&notary), 1);
        report
    };
    let one = report("swift", "cash.fin", &swift);
    // The bank has paid for a purchase that the book does not have yet.
    assert_eq!(one["clean"], false, "{one}");
    assert_eq!(one, report("iso", "cash.xml", &iso));
}

#[test]
fn prices_from_the_folder_value_the_office_and_outlast_the_file() {
    let office = Office::new("prices");
    let mut server = office.serve();
    let before = server.call("nav", &json!({}));
    // 133,300.00 in cash, and 1,033.333 Rheinwerk, 900 Alpenbank, 150
    // Atlas and 1,200 of the fund at the prices the office file opens
    // with.
    assert_eq!(before["nav"], "447229.96", "{before}");
    let day = std::fs::read(format!("{DAY}/kurse-20261223.csv")).unwrap();
    office.drop_in("kurse-20261223.csv", &day);
    let after = server.call("nav", &json!({}));
    assert_eq!(after["nav"], "465776.76", "{after}");
    // The day before is worth what it was, and the day itself is worth
    // what the office is worth now.
    let eve = server.call("nav", &json!({ "on": "2026-12-22" }));
    assert_eq!(
        (&eve["nav"], &eve["oldest_price"]),
        (&before["nav"], &json!("2025-01-02"))
    );
    assert_eq!(
        server.call("nav", &json!({ "on": "2026-12-23" }))["nav"],
        after["nav"]
    );
    // A correction comes as another file, and the first one is cleared
    // away, as a folder is now and then.
    office.drop_in(
        "kurse-20261223-korrektur.csv",
        b"date;isin;currency;price\n2026-12-23;DE000RHW0017;EUR;131,90\n",
    );
    let corrected = server.call("nav", &json!({}));
    assert_eq!(corrected["nav"], "466293.42", "{corrected}");
    let year = json!({ "flows_at": "close", "values": true });
    let measured = server.call("performance", &year);
    assert_eq!(measured["to"], "2026-12-23", "{measured}");
    let (said, notary) = server.stop();
    assert!(
        said.contains(
            "kurse-20261223-korrektur.csv: prices taken: 1, of them in place of another: 1"
        ),
        "{said}"
    );
    assert_eq!(office.logged(&notary, "prices"), 2);
    std::fs::remove_file(office.path("inbox/kurse-20261223-korrektur.csv")).unwrap();

    // The first file is read again at the start and undoes nothing.
    let mut server = office.serve();
    let again = server.call("nav", &json!({}));
    assert_eq!(again["nav"], corrected["nav"]);
    assert_eq!(server.call("performance", &year), measured);
    let (said, notary) = server.stop();
    assert!(
        said.contains("kurse-20261223.csv: the same as a file already filed"),
        "{said}"
    );
    assert_eq!(office.logged(&notary, "prices"), 2);
    let (audits, why) = office.audit(&notary);
    assert!(audits, "{why}");

    // Each answer is the books' and the prices' of its moment: the one
    // from before any file, the one after the first, and the one after
    // the correction.
    let navs = office.entries(&notary, "nav");
    assert_eq!(navs.len(), 6, "{navs:?}");
    for entry in &navs {
        let (same, said) = office.reproduce(&notary, entry);
        assert!(same && said.contains("reproduced"), "entry {entry}: {said}");
    }
}

#[test]
fn a_fund_that_files_anew_is_looked_through_anew_and_after_a_restart() {
    const TWO_FUNDS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/office.json");
    let office = Office::of("funds", TWO_FUNDS);
    let mut server = office.serve();
    let before = server.call("exposure", &json!({}));
    assert!(before.get("funds_holding_each_other").is_none(), "{before}");
    // The fund now holds half of the ETF, which holds a fifth of it.
    let filing = b"date;fund;isin;weight\n\
        2025-09-30;DE000EUF1003;IE00WQETF011;0,50\n\
        2025-09-30;DE000EUF1003;DE000ALP0012;0,25\n\
        2025-09-30;DE000EUF1003;LU0000000017;0,05\n";
    office.drop_in("funds-2025-09-30.csv", filing);
    let after = server.call("exposure", &json!({}));
    assert_eq!(
        after["funds_holding_each_other"],
        json!([["Europa Substanz Fonds", "Welt Qualität ETF"]]),
        "{after}"
    );
    assert_eq!(after["total"], before["total"]);
    let value = |answer: &Value, issuer: &str| -> i64 {
        let lines = answer["issuers"].as_array().unwrap();
        let line = lines.iter().find(|line| line["issuer"] == issuer);
        let value = line.map_or("0.00", |line| line["value"].as_str().unwrap());
        value.replace('.', "").parse().unwrap()
    };
    // Europa = 0.5 Welt + 0.25 Alpenbank + 0.25 of nothing known, and
    // Welt = 0.2 Europa + 0.4 Atlas + 0.2 Rheinwerk + 0.2 Kontor, so of
    // each euro in Europa 2/9 is Atlas and 5/18 is Alpenbank.
    let nav = server.call("nav", &json!({}));
    let held = |isin: &str| -> i64 {
        let lines = nav["positions"].as_array().unwrap();
        let line = lines.iter().find(|line| line["isin"] == isin);
        let value = line.map_or("0.00", |line| line["value"].as_str().unwrap());
        value.replace('.', "").parse().unwrap()
    };
    let (europa, welt) = (held("DE000EUF1003"), held("IE00WQETF011"));
    assert!(europa > 0 && welt > 0, "{nav}");
    let atlas = held("US00ATLAS005") + (europa * 4 + welt * 8) / 18;
    assert!(
        (value(&after, "Atlas Robotics Inc.") - atlas).abs() <= 1,
        "{after}"
    );
    let bank = held("DE000ALP0012") + (europa * 5 + welt) / 18;
    assert!((value(&after, "Alpenbank AG") - bank).abs() <= 1, "{after}");
    for (tool, args) in [
        ("breakdown", json!({ "by": "country" })),
        (
            "check_trade",
            json!({ "isin": "IE00WQETF011", "amount": "100.00" }),
        ),
    ] {
        let answer = server.call(tool, &args);
        assert_eq!(
            answer["funds_holding_each_other"], after["funds_holding_each_other"],
            "{answer}"
        );
    }
    // An older filing changes nothing, and neither does one that leaves
    // the two holding nothing but each other.
    office.drop_in(
        "funds-2025-06-30.csv",
        b"date;fund;isin;weight\n2025-06-30;DE000EUF1003;DE000RHW0017;1\n",
    );
    office.drop_in(
        "funds-2025-12-31.csv",
        b"date;fund;isin;weight\n2025-12-31;DE000EUF1003;IE00WQETF011;1\n2025-12-31;IE00WQETF011;DE000EUF1003;1\n",
    );
    let still = server.call("exposure", &json!({}));
    assert_eq!(still["issuers"], after["issuers"]);
    let (said, notary) = server.stop();
    for line in [
        "funds-2025-09-30.csv: funds that hold something else now: 1, funds looked through again: 2; funds that have said something for a later day: 0; lines for funds or securities the office does not have: 1",
        "funds-2025-06-30.csv: funds that hold something else now: 0, funds looked through again: 0; funds that have said something for a later day: 1;",
        "funds-2025-12-31.csv: these hold nothing but each other or themselves, so there is nothing to look through to: Europa Substanz Fonds, Welt Qualität ETF",
    ] {
        assert!(said.contains(line), "{line}\n{said}");
    }
    assert_eq!(office.logged(&notary, "filings"), 3);

    // Without the file the log still has what it said, and with it there
    // is nothing new.
    std::fs::remove_file(office.path("inbox/funds-2025-06-30.csv")).unwrap();
    let mut server = office.serve();
    let again = server.call("exposure", &json!({}));
    assert_eq!(again["issuers"], after["issuers"]);
    // It also knows for which day that was: one for a day before it is
    // still too old.
    office.drop_in(
        "funds-2025-08-31.csv",
        b"date;fund;isin;weight\n2025-08-31;DE000EUF1003;DE000RHW0017;1\n",
    );
    let still = server.call("exposure", &json!({}));
    assert_eq!(still["issuers"], after["issuers"]);
    let (_, notary) = server.stop();
    assert_eq!(office.logged(&notary, "filings"), 4);
    let (audits, why) = office.audit(&notary);
    assert!(audits, "{why}");
    let asked = office.entries(&notary, "exposure");
    assert_eq!(asked.len(), 5, "{asked:?}");
    for entry in &asked {
        let (same, said) = office.reproduce(&notary, entry);
        assert!(same && said.contains("reproduced"), "entry {entry}: {said}");
    }
}

const FIRST: &str = "date;fund;isin;weight\n";

#[test]
fn a_filing_that_was_refused_is_not_taken_at_the_next_start() {
    const TWO_FUNDS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/office.json");
    let office = Office::of("refused", TWO_FUNDS);
    let mut server = office.serve();
    // The second closes a ring, the third corrects it, and after the
    // fourth the second would close nothing any more.
    for (name, lines) in [
        ("a.csv", "2025-06-30;IE00WQETF011;DE000EUF1003;1\n"),
        ("b.csv", "2025-09-30;DE000EUF1003;IE00WQETF011;1\n"),
        (
            "c.csv",
            "2025-09-30;DE000EUF1003;IE00WQETF011;0.5\n2025-09-30;DE000EUF1003;DE000ALP0012;0.5\n",
        ),
        ("d.csv", "2025-12-31;IE00WQETF011;US00ATLAS005;1\n"),
    ] {
        office.drop_in(name, format!("{FIRST}{lines}").as_bytes());
        server.call("nav", &json!({}));
    }
    let before = server.call("exposure", &json!({}));
    let (said, _) = server.stop();
    assert!(said.contains("b.csv: these hold nothing but"), "{said}");
    let mut server = office.serve();
    let after = server.call("exposure", &json!({}));
    let (said, notary) = server.stop();
    assert_eq!(before["issuers"], after["issuers"], "{said}");
    assert_eq!(office.logged(&notary, "filings"), 4);
}

/// `examples/office.json` as of `day`, with `fund` holding only `held`.
fn office_file(at: &str, day: &str, fund: &str, held: &str) {
    const TWO_FUNDS: &str = include_str!("../../../examples/office.json");
    let mut file: Value = serde_json::from_str(TWO_FUNDS).unwrap();
    file["as_of"] = json!(day);
    let instruments = file["instruments"].as_array_mut().unwrap();
    let of = instruments.iter_mut().find(|i| i["isin"] == fund).unwrap();
    of["holds"] = json!([{ "isin": held, "weight": "1" }]);
    std::fs::write(at, file.to_string()).unwrap();
}

#[test]
fn a_logged_filing_gives_way_to_a_newer_office_file_and_not_to_one_it_does_not_fit() {
    let (europa, welt, bank) = ("DE000EUF1003", "IE00WQETF011", "DE000ALP0012");
    let filing = |day: &str, held: &str| format!("{FIRST}{day};{europa};{held};1\n");
    let office = Office::of("newer", OFFICE);
    let file = office.path("office.json");
    let issuers = |server: &mut Server| server.call("exposure", &json!({}))["issuers"].clone();

    office_file(&file, "2025-01-02", europa, bank);
    let mut server = office.start(&file, &[]);
    let first = issuers(&mut server);
    office.drop_in("a.csv", filing("2025-01-15", "US00ATLAS005").as_bytes());
    assert_ne!(issuers(&mut server), first);
    server.stop();
    // The office file is brought up to a later day than the filing's.
    office_file(&file, "2025-02-03", europa, bank);
    let mut server = office.start(&file, &[]);
    assert_eq!(issuers(&mut server), first);

    // Now it is filed that the one fund holds the other, and then the
    // office file says that the other holds nothing but the one.
    office.drop_in("b.csv", filing("2025-09-30", welt).as_bytes());
    assert_ne!(issuers(&mut server), first);
    server.stop();
    office_file(&file, "2025-02-03", welt, europa);
    let mut refused = office.start(&file, &[]);
    let mut said = String::new();
    let mut stderr = refused.child.stderr.take().unwrap();
    stderr.read_to_string(&mut said).unwrap();
    assert!(!refused.child.wait().unwrap().success(), "{said}");
    assert!(
        said.contains("what funds have filed cannot stand")
            && said.contains("Europa Substanz Fonds, Welt Qualität ETF"),
        "{said}"
    );
    // With the change taken back it starts again, and has the filing.
    office_file(&file, "2025-02-03", europa, bank);
    let mut server = office.start(&file, &[]);
    assert_ne!(issuers(&mut server), first);
    server.stop();
}

#[test]
fn a_line_for_a_security_the_office_gets_later_counts_from_then_on() {
    const TWO_FUNDS: &str = include_str!("../../../examples/office.json");
    let office = Office::of("later", OFFICE);
    let file = office.path("office.json");
    let mut without: Value = serde_json::from_str(TWO_FUNDS).unwrap();
    std::fs::write(&file, without.to_string()).unwrap();
    let mut server = office.start(&file, &[]);
    let filing = format!("{FIRST}2025-09-30;DE000EUF1003;DE000NEW0001;1\n");
    office.drop_in("a.csv", filing.as_bytes());
    let before = server.call("exposure", &json!({}));
    assert_ne!(before["unmapped"], "0.00", "{before}");
    server.stop();
    let instruments = without["instruments"].as_array_mut().unwrap();
    let mut new = instruments
        .iter()
        .find(|i| i["isin"] == "DE000ALP0012")
        .unwrap()
        .clone();
    new["id"] = json!(999);
    new["isin"] = json!("DE000NEW0001");
    instruments.push(new);
    std::fs::write(&file, without.to_string()).unwrap();
    let mut server = office.start(&file, &[]);
    let after = server.call("exposure", &json!({}));
    server.stop();
    assert_eq!(after["unmapped"], "0.00", "{after}");
}

#[test]
fn an_office_file_that_gains_funds_costs_no_other_fund_its_filing() {
    let (europa, one, other) = ("DE000EUF1003", "DE000NEWF001", "DE000NEWG001");
    let office = Office::of("gains", OFFICE);
    let file = office.path("office.json");
    let mut said: Value =
        serde_json::from_str(include_str!("../../../examples/office.json")).unwrap();
    std::fs::write(&file, said.to_string()).unwrap();
    let mut server = office.start(&file, &[]);
    // Of two funds the office does not have yet, one holds the other, and
    // later the other says what it holds.
    let june = format!("{FIRST}2025-06-30;{europa};US00ATLAS005;1\n2025-06-30;{one};{other};1\n");
    office.drop_in("a.csv", june.as_bytes());
    server.call("nav", &json!({}));
    let september = format!("{FIRST}2025-09-30;{other};DE000ALP0012;1\n");
    office.drop_in("b.csv", september.as_bytes());
    let before = server.call("exposure", &json!({}));
    server.stop();
    // The office gets both. By its file the other holds the one, so what
    // was filed in June would close a ring, and what stands now does not.
    let instruments = said["instruments"].as_array_mut().unwrap();
    for (id, isin, holds) in [(998, one, "DE000ALP0012"), (999, other, one)] {
        let like = instruments.iter().find(|i| i["isin"] == europa).unwrap();
        let mut new = like.clone();
        new["id"] = json!(id);
        new["isin"] = json!(isin);
        new["holds"] = json!([{ "isin": holds, "weight": "1" }]);
        instruments.push(new);
    }
    std::fs::write(&file, said.to_string()).unwrap();
    let mut server = office.start(&file, &[]);
    let after = server.call("exposure", &json!({}));
    let (told, _) = server.stop();
    assert_eq!(before["issuers"], after["issuers"], "{told}");
}

/// A folder nobody clears. It is not looked through before every request,
/// and what comes is found all the same.
#[test]
fn a_file_dropped_among_hundreds_is_found_a_moment_later() {
    let office = Office::new("crowd");
    for n in 0..400 {
        office.drop_in(&format!("old-{n:03}.txt"), b"nothing laicai reads");
    }
    let mut server = office.serve();
    assert_eq!(server.documents().len(), 0);
    office.the_days_files();
    let dropped = std::time::Instant::now();
    while server.documents().len() < 5 {
        assert!(dropped.elapsed() < Duration::from_secs(20), "never found");
        std::thread::sleep(Duration::from_millis(5));
    }
    let (_, notary) = server.stop();
    assert_eq!(office.received(&notary), 5);
}
