//! `laicai net`: debts in from a file, a proposal, a person's approval, and
//! a clearing that is in the journal whole, also when a run dies halfway.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use serde_json::{Value, json};

const CIRCLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/circle.json");
const DEBTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/circle-debts.jsonl"
);

/// A directory of this test's own, emptied.
fn room(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-net-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn laicai(args: &[&str]) -> (bool, String, String) {
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (ran.status.success(), text(ran.stdout), text(ran.stderr))
}

fn token(more: &[&str]) -> String {
    let (ok, token, beside) = laicai(&[&["token", "--demo-keys"], more].concat());
    assert!(ok, "{beside}");
    token.trim().to_owned()
}

fn agent() -> String {
    token(&["--cell", "12", "--tools", "propose_booking"])
}

fn reviewer() -> String {
    token(&["--cell", "12", "--reviewer", "mara"])
}

/// Runs `laicai net` on the circle kept in `dir`.
fn net_in(circle: &str, dir: &Path, args: &[&str]) -> Result<Vec<Value>, String> {
    let (books, log) = (dir.join("journal"), dir.join("archive"));
    let kept = [
        "net",
        "--demo-keys",
        "--circle",
        circle,
        "--journal",
        books.to_str().unwrap(),
        "--archive",
        log.to_str().unwrap(),
    ];
    let (ok, out, beside) = laicai(&[&kept, args].concat());
    if !ok {
        return Err(beside);
    }
    let lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
    Ok(lines.collect())
}

fn net(dir: &Path, args: &[&str]) -> Vec<Value> {
    net_in(CIRCLE, dir, args).unwrap()
}

/// The journal without the empty space it keeps at its end.
fn journal(dir: &Path) -> Vec<u8> {
    let mut bytes = std::fs::read(dir.join("journal")).unwrap_or_default();
    let end = bytes.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
    bytes.truncate(end);
    bytes
}

fn refused(dir: &Path, args: &[&str]) -> String {
    let before = journal(dir);
    let why = net_in(CIRCLE, dir, args).expect_err("this should be refused");
    assert!(journal(dir) == before, "the journal changed: {why}");
    why
}

const APPROVE: [&str; 4] = ["--approve", "1", "--date", "2026-12-25"];

fn approve(dir: &Path) -> Vec<Value> {
    net(dir, &[&APPROVE[..], &["--token", &reviewer()]].concat())
}

#[test]
fn debts_from_a_file_are_cleared_when_a_person_says_so() {
    let dir = room("example");
    let lines = net(
        &dir,
        &["--debts", DEBTS, "--propose", "--token", &agent(), "--show"],
    );
    let [taken, proposed, shown] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    assert_eq!(*taken, json!({ "new_debts": 7 }));
    assert_eq!(proposed["proposal"], 1);
    assert_eq!(proposed["state"], "waiting for a person");
    assert_eq!(proposed["most_possible"], true);
    assert_eq!(proposed["owed"], "24550.50");
    // 5000 around 1, 2 and 3; 900 around 1, 2 and 4; 700 between 1 and 3.
    assert_eq!(proposed["cancelled"], "19100.00");
    assert_eq!(proposed["cash_needed"], "0.00");
    // Nothing has moved yet.
    assert_eq!(shown["owed"], "24550.50");
    assert_eq!(shown["waiting"], json!([1]));

    // The person reads it first, in a run of its own.
    let looked = net(&dir, &["--look", "1", "--party", "2"]);
    assert_eq!(looked[0]["draft"]["name"], "Papierhaus Sonntag");
    assert_eq!(looked[0]["draft"]["let_off"], "5900.00");
    assert_eq!(looked[0]["draft"]["net_before"], "1949.50");
    assert_eq!(looked[0]["draft"]["net_after"], "1949.50");

    let done = approve(&dir);
    assert_eq!(done[0]["state"], "booked");

    // And it is so for whoever comes next.
    let shown = net(&dir, &["--show"]);
    assert_eq!(shown[0]["owed"], "5450.50");
    assert_eq!(shown[0]["clearings"], 1);
    assert_eq!(shown[0]["waiting"], json!([]));
    assert_eq!(shown[0]["state"], net(&dir, &["--show"])[0]["state"]);

    let (ok, _, beside) = laicai(&["check-journal", dir.join("journal").to_str().unwrap()]);
    assert!(ok, "{beside}");
    // Four parties have a part in it, and Lindgrün has none.
    let statements = net(&dir, &["--look", "1"]);
    assert_eq!(statements.len(), 5);
    for s in &statements[1..] {
        let s = &s["statement"];
        assert_eq!(s["net_before"], s["net_after"]);
        assert_eq!(s["let_off"], s["lets_off"]);
    }
}

#[test]
fn a_statement_has_a_receipt_from_the_notary() {
    let dir = room("receipt");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    approve(&dir);
    let looked = net(&dir, &["--look", "1", "--party", "4"]);
    let (statement, receipt) = (&looked[0]["statement"], &looked[0]["receipt"]);
    let notary = receipt["notary"].as_str().unwrap();
    let log = dir.join("archive");
    let log = log.to_str().unwrap();
    let (ok, _, beside) = laicai(&["verify-log", log, "--notary", notary]);
    assert!(ok, "{beside}");

    let read = laicai_wire::gateway::receipt_from(receipt).unwrap();
    let key = ed25519_dalek::SigningKey::from_bytes(&[0x22; 32]).verifying_key();
    let payload = laicai_core::canon::to_string(statement).unwrap();
    assert_eq!(read.verify(payload.as_bytes(), &key), Ok(()));
    let mut forged = statement.clone();
    forged["let_off"] = json!("0.00");
    let payload = laicai_core::canon::to_string(&forged).unwrap();
    assert!(read.verify(payload.as_bytes(), &key).is_err());
}

#[test]
fn only_a_person_approves_and_only_with_a_good_token() {
    let dir = room("who");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    let try_with = |token: &str| refused(&dir, &[&APPROVE[..], &["--token", token]].concat());
    assert!(try_with(&agent()).contains("not allowed"));
    let elsewhere = token(&["--cell", "13", "--reviewer", "mara"]);
    assert!(try_with(&elsewhere).contains("cell 13"));
    let late = token(&["--cell", "12", "--reviewer", "mara", "--ttl", "0"]);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(try_with(&late).contains("its time is over"));
    assert!(try_with("lcap1.nonsense").contains("--token"));
    assert!(refused(&dir, &APPROVE).contains("in whose name"));

    let revoked = dir.join("revoked");
    let good = reviewer();
    std::fs::write(&revoked, "holder mara\n").unwrap();
    let taken_back = ["--token", &good, "--revoked", revoked.to_str().unwrap()];
    assert!(refused(&dir, &[&APPROVE[..], &taken_back].concat()).contains("taken back"));

    // An agent whose capability does not say so cannot propose.
    let other = token(&["--cell", "12", "--tools", "nav"]);
    assert!(refused(&dir, &["--propose", "--token", &other]).contains("propose_booking"));
    // Whoever was turned away by the policy is on the record.
    let looked = net(&dir, &["--look", "1"]);
    assert_eq!(looked[0]["state"], "waiting for a person");
    let log = std::fs::read(dir.join("archive")).unwrap();
    let log = String::from_utf8_lossy(&log);
    assert!(log.contains(r#""because":["agents never post""#));
    assert_eq!(net(&dir, &["--show"])[0]["clearings"], 0);
}

#[test]
fn a_person_does_not_approve_their_own_proposal() {
    let dir = room("own");
    let mara = reviewer();
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &mara]);
    let own = refused(&dir, &[&APPROVE[..], &["--token", &mara]].concat());
    assert!(own.contains("not allowed"), "{own}");
    let jonas = token(&["--cell", "12", "--reviewer", "jonas"]);
    net(&dir, &[&APPROVE[..], &["--token", &jonas]].concat());
}

#[test]
fn a_run_that_died_after_the_approval_is_finished_by_the_next() {
    let dir = room("crash");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    let before = journal(&dir);
    approve(&dir);
    let state = net(&dir, &["--show"])[0]["state"].clone();
    let whole = journal(&dir);
    // The approval is on the record; the journal has none, some or all of
    // the clearing.
    let some = before.len() + (whole.len() - before.len()) / 2;
    for cut in [before.len(), before.len() + 1, some] {
        std::fs::write(dir.join("journal"), &whole[..cut]).unwrap();
        let shown = net(&dir, &["--show"]);
        assert_eq!(shown[0]["clearings"], 1);
        assert_eq!(shown[0]["owed"], "5450.50");
    }
    std::fs::write(dir.join("journal"), &whole).unwrap();
    assert_eq!(net(&dir, &["--show"])[0]["state"], state);
}

#[test]
fn a_journal_and_an_archive_that_do_not_belong_together_are_refused() {
    let (dir, other) = (room("apart"), room("apart-other"));
    for dir in [&dir, &other] {
        net(dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    }
    approve(&dir);
    // A clearing nobody approved, as far as this archive knows.
    std::fs::copy(other.join("archive"), dir.join("archive")).unwrap();
    // The other's approval is of a proposal the first one never had.
    approve(&other);
    assert_eq!(net(&other, &["--show"])[0]["clearings"], 1);
    let shown = net_in(CIRCLE, &dir, &["--show"]);
    assert!(shown.unwrap_err().contains("approvals"));
    // Not a circle's journal at all.
    let market = dir.join("market");
    let venue = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/venue.json");
    let orders = dir.join("none");
    std::fs::write(&orders, "").unwrap();
    let (orders, market) = (orders.to_str().unwrap(), market.to_str().unwrap());
    let (ok, ..) = laicai(&[
        "market",
        "--venue",
        venue,
        "--journal",
        market,
        "--orders",
        orders,
    ]);
    assert!(ok);
    std::fs::copy(market, dir.join("journal")).unwrap();
    std::fs::remove_file(dir.join("archive")).unwrap();
    assert!(refused(&dir, &["--show"]).contains("not this circle's"));
}

#[test]
fn an_outdated_or_decided_proposal_is_not_booked() {
    let dir = room("outdated");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    let more = dir.join("more");
    let line = json!({
        "debt": 8, "from": 5, "to": 3, "amount": "40.00", "since": "2026-12-20",
    });
    std::fs::write(&more, format!("{line}\n")).unwrap();
    net(&dir, &["--debts", more.to_str().unwrap()]);
    let mara = reviewer();
    let late = refused(&dir, &[&APPROVE[..], &["--token", &mara]].concat());
    assert!(late.contains("proposed again"), "{late}");
    // It can still be turned down, and then it is done with.
    let declined = net(&dir, &["--decline", "1", "--token", &mara]);
    assert_eq!(declined[0]["state"], "declined");
    let again = refused(&dir, &["--decline", "1", "--token", &mara]);
    assert!(again.contains("has been decided"));
    let none = refused(&dir, &["--decline", "2", "--token", &mara]);
    assert!(none.contains("no proposal 2"));
}

#[test]
fn cash_is_taken_up_to_what_was_offered() {
    let dir = room("cash");
    let lines = net(
        &dir,
        &[
            "--debts",
            DEBTS,
            "--propose",
            "--cash",
            "3=1000.00",
            "--token",
            &agent(),
        ],
    );
    // Beyond the loops, 350.50 goes from 3 to 1 to 2 to 4 and shortens three
    // debts, 349.50 goes from 3 to 1 to 2, and what is left goes to 5.
    assert_eq!(lines[1]["cash_needed"], "1000.00");
    assert_eq!(lines[1]["cancelled"], "21150.50");
    approve(&dir);
    let paid = net(&dir, &["--look", "1", "--party", "5"]);
    let paid = &paid[0]["statement"];
    assert_eq!(paid["is_paid"], "300.00");
    assert_eq!(paid["net_before"], "2100.00");
    assert_eq!(paid["net_after"], "1800.00");
    assert_eq!(paid["net_after_with_cash"], "2100.00");
}

#[test]
fn a_file_of_debts_is_taken_whole_and_once() {
    let dir = room("files");
    let file = dir.join("debts");
    let good = std::fs::read_to_string(DEBTS).unwrap();
    let wrongs = [
        (
            r#"{"debt": 1, "from": 1, "to": 2, "amount": "1.00", "since": "2026-12-20"}"#,
            "twice",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 1, "amount": "1.00", "since": "2026-12-20"}"#,
            "itself",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 9, "amount": "1.00", "since": "2026-12-20"}"#,
            "no party 9",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 2, "amount": "0.00", "since": "2026-12-20"}"#,
            "`amount`",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 2, "amount": "-1.00", "since": "2026-12-20"}"#,
            "`amount`",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 2, "amount": 1.5, "since": "2026-12-20"}"#,
            "`amount`",
        ),
        (
            r#"{"debt": 8, "from": 1, "to": 2, "amount": "1.00", "since": "yesterday"}"#,
            "`since`",
        ),
        (
            r#"{"debt": 8, "from": 1, "from": 2, "to": 2, "amount": "1.00", "since": "2026-12-20"}"#,
            "twice",
        ),
    ];
    net(&dir, &["--show"]);
    for (line, why) in wrongs {
        std::fs::write(&file, format!("{good}{line}\n")).unwrap();
        let said = refused(&dir, &["--debts", file.to_str().unwrap()]);
        assert!(said.contains("line 8") && said.contains(why), "{said}");
    }
    assert_eq!(net(&dir, &["--debts", DEBTS])[0]["new_debts"], 7);
    assert_eq!(net(&dir, &["--debts", DEBTS])[0]["new_debts"], 0);
    // The same number with another amount is a mistake somewhere.
    std::fs::write(&file, good.replace("8200.00", "8200.01")).unwrap();
    let said = refused(&dir, &["--debts", file.to_str().unwrap()]);
    assert!(said.contains("debt 1"), "{said}");
}

/// Writes a file of more debts than go into the journal in one command.
fn many_debts(dir: &Path) -> String {
    let file = dir.join("debts");
    // Round and round the five, 21,000 debts of nearly the same amount.
    let lines = (0..21_000).map(|n| {
        let (from, to) = (n % 5 + 1, (n + 1) % 5 + 1);
        let number = n + 1;
        format!(
            r#"{{"debt": {number}, "from": {from}, "to": {to}, "amount": "{from}.00", "since": "2026-12-01"}}"#
        )
    });
    std::fs::write(&file, lines.collect::<Vec<_>>().join("\n")).unwrap();
    file.to_str().unwrap().to_owned()
}

#[test]
fn more_debts_than_one_command_holds_are_taken_and_cleared() {
    let dir = room("many");
    let file = many_debts(&dir);
    let file = file.as_str();
    let lines = net(&dir, &["--debts", file, "--propose", "--token", &agent()]);
    assert_eq!(lines[0]["new_debts"], 21_000);
    // Party 1 owes the least: 4,200 times one.
    assert_eq!(lines[1]["cancelled"], "21000.00");
    approve(&dir);
    assert_eq!(net(&dir, &["--debts", file])[0]["new_debts"], 0);
    assert_eq!(net(&dir, &["--show"])[0]["owed"], "42000.00");
}

#[test]
fn a_clearing_too_long_for_one_chain_is_booked_in_several_and_finished_after_a_crash() {
    let dir = room("chains");
    // Round the five, 80,000 debts of one each and one of a hundred: a
    // transfer to settle each, which is more than one chain holds.
    let file = dir.join("debts").to_str().unwrap().to_owned();
    let lines = (0..80_001).map(|n| {
        let (from, to, amount) = (n % 5 + 1, (n + 1) % 5 + 1, 1 + n / 80_000 * 99);
        let number = n + 1;
        format!(
            r#"{{"debt": {number}, "from": {from}, "to": {to}, "amount": "{amount}.00", "since": "2026-12-01"}}"#
        )
    });
    std::fs::write(&file, lines.collect::<Vec<_>>().join("\n")).unwrap();
    let lines = net(&dir, &["--debts", &file, "--propose", "--token", &agent()]);
    assert_eq!(lines[1]["cancelled"], "80000.00");
    assert_eq!(lines[1]["chains"], 2);
    let before = journal(&dir);
    assert_eq!(approve(&dir)[0]["state"], "booked");
    let whole = journal(&dir);
    let state = net(&dir, &["--show"])[0]["state"].clone();
    // The run that approved it booked all of it, and left the next nothing.
    assert_eq!(journal(&dir).len(), whole.len());
    // The approval is on the record. The journal has nothing of the
    // clearing, half of its first chain, or all but the end of its second:
    // none of its chains or one. The next run books the others.
    let half = before.len() + (whole.len() - before.len()) / 4;
    for cut in [before.len(), half, whole.len() - 1] {
        std::fs::write(dir.join("journal"), &whole[..cut]).unwrap();
        let shown = net(&dir, &["--show"]);
        assert_eq!(shown[0]["clearings"], 1);
        assert_eq!(shown[0]["owed"], "100.00");
        let again = net_in(CIRCLE, &dir, &["--propose", "--token", &agent()]);
        assert!(again.unwrap_err().contains("no debt is on a loop"));
    }
    std::fs::write(dir.join("journal"), &whole).unwrap();
    assert_eq!(net(&dir, &["--show"])[0]["state"], state);
}

#[test]
fn a_file_of_debts_cut_short_by_a_crash_is_not_taken() {
    let dir = room("half");
    net(&dir, &["--show"]);
    let before = journal(&dir).len();
    let file = many_debts(&dir);
    net(&dir, &["--debts", &file]);
    let whole = journal(&dir);
    // In the first command, between two of them, and just short of the end.
    let far = whole.len() - before;
    for cut in [
        before + 1,
        before + far / 3,
        before + far / 2,
        whole.len() - 1,
    ] {
        std::fs::write(dir.join("journal"), &whole[..cut]).unwrap();
        assert_eq!(net(&dir, &["--show"])[0]["open_debts"], 0, "cut at {cut}");
    }
    assert_eq!(net(&dir, &["--debts", &file])[0]["new_debts"], 21_000);
}

#[test]
fn a_flag_without_its_value_is_not_passed_over() {
    let dir = room("flags");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    let mara = reviewer();
    let approve = [&APPROVE[..], &["--token", &mara]].concat();
    for (asked, lost) in [
        (approve.as_slice(), "--revoked"),
        (&["--show"], "--debts"),
        (&["--look", "1"], "--party"),
        (&["--propose", "--token", "x"], "--cash"),
    ] {
        let said = refused(&dir, &[asked, &[lost]].concat());
        assert!(said.contains(&format!("{lost} wants a value")), "{said}");
        let said = refused(&dir, &[&[lost][..], asked].concat());
        assert!(said.contains(&format!("{lost} wants a value")), "{said}");
    }
    let early = ["--approve", "1", "--date", "2026-11-19", "--token", &mara];
    assert!(refused(&dir, &early).contains("before one of the debts"));
    // A later debt that the clearing leaves alone does not hold it up.
    let more = dir.join("more");
    let line = json!({
        "debt": 8, "from": 1, "to": 5, "amount": "40.00", "since": "2026-12-30",
    });
    std::fs::write(&more, line.to_string()).unwrap();
    let more = more.to_str().unwrap();
    let agent = agent();
    net(&dir, &["--debts", more, "--propose", "--token", &agent]);
    let second = ["--approve", "2", "--date", "2026-12-25", "--token", &mara];
    let both = [&["--propose"][..], &second].concat();
    assert!(refused(&dir, &both).contains("run them apart"));
    net(&dir, &second);
    let twice = ["--propose", "--cash", "3=1.00,3=2.00", "--token", &mara];
    assert!(refused(&dir, &twice).contains("party 3 twice"));
}

#[test]
fn an_edited_archive_is_refused() {
    let dir = room("edited");
    net(&dir, &["--debts", DEBTS, "--propose", "--token", &agent()]);
    let path = dir.join("archive");
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.windows(5).position(|w| w == b"agent").unwrap();
    bytes[at] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(refused(&dir, &["--show"]).contains("not a log"));
}

/// Which debts of a party a proposal cancels, and how much of each.
fn cancelled(dir: &Path, party: &str) -> Vec<(u64, String)> {
    let looked = net(dir, &["--look", "1", "--party", party]);
    let statement = looked[0].get("draft").or(looked[0].get("statement"));
    let owes = statement.unwrap()["owes"].as_array().unwrap().iter();
    let line = |l: &Value| {
        let cancelled = l["cancelled"].as_str().unwrap().to_owned();
        (l["debt"].as_u64().unwrap(), cancelled)
    };
    owes.map(line).collect()
}

#[test]
fn the_oldest_debts_go_first_when_that_is_asked_for_and_still_do_after_a_restart() {
    let dir = room("oldest");
    let debts = dir.join("debts");
    let debt = |n: u32, from: u32, to: u32, amount: &str, since: &str| {
        json!({ "debt": n, "from": from, "to": to, "amount": amount, "since": since }).to_string()
    };
    let lines = [
        debt(1, 1, 2, "100.00", "2026-10-01"),
        debt(2, 2, 1, "60.00", "2026-11-20"),
        debt(3, 2, 1, "60.00", "2026-10-03"),
        debt(4, 2, 1, "60.00", "2025-09-01"),
    ];
    std::fs::write(&debts, lines.join("\n")).unwrap();
    let debts = debts.to_str().unwrap();
    let agent = agent();
    let ask = [
        "--debts",
        debts,
        "--propose",
        "--oldest-first",
        "--token",
        &agent,
    ];
    let proposed = &net(&dir, &ask)[1];
    assert_eq!(proposed["cancelled"], "200.00");
    assert_eq!(proposed["oldest_first"], true);
    assert_eq!(proposed["most_possible"], true);
    let oldest = [(3, "40.00".to_owned()), (4, "60.00".to_owned())];
    assert_eq!(cancelled(&dir, "2"), oldest);
    // The proof is read back from the archive before a person may approve.
    assert_eq!(approve(&dir)[0]["state"], "booked");
    assert_eq!(cancelled(&dir, "2"), oldest);
    assert_eq!(net(&dir, &["--show"])[0]["owed"], "80.00");
    let said = refused(
        &dir,
        &[
            "--propose",
            "--oldest-first",
            "--cash",
            "1=5",
            "--token",
            &agent,
        ],
    );
    assert!(said.contains("says nothing beside"), "{said}");
}

#[test]
fn what_is_open_is_settled_in_few_payments_and_a_failure_is_followed() {
    let dir = room("settle");
    let lines = net(&dir, &["--debts", DEBTS, "--settle", "--if-fails", "1"]);
    let count = lines.len();
    // 1 owes 1600 and 3 owes 2800 more than they are owed; 2, 4 and 5 are
    // owed 1949.50, 350.50 and 2100. No few of these five make nought.
    let settled = json!({
        "payments": 4, "instead_of": 7, "fewest_possible": true, "at_least": 4,
    });
    assert_eq!(lines[count - 2], settled, "{lines:?}");
    let failed = &lines[count - 1];
    assert_eq!(failed["if_fails"], 1);
    assert_eq!(failed["whole"], true);
    // The paper merchant gets nothing of its 8200 and passes that on.
    assert_eq!(
        failed["cannot_pay_in_full"][0]["name"],
        "Papierhaus Sonntag"
    );
    let with = |cash: &str| net(&dir, &["--if-fails", "1", "--cash", cash])[0].clone();
    assert_eq!(with("2=10000,3=1000")["cannot_pay_in_full"], json!([]));

    // Once the loops are gone, so is most of what a failure can do.
    net(&dir, &["--propose", "--token", &agent()]);
    approve(&dir);
    let after = &net(&dir, &["--if-fails", "1"])[0];
    let amount = |v: &Value| v["lost_in_all"].as_str().unwrap().replace('.', "");
    let amount = |v: &Value| amount(v).parse::<u64>().unwrap();
    assert!(amount(after) * 3 < amount(failed), "{after} {failed}");
}

#[test]
fn a_party_that_fails_is_closed_out_against_each_of_the_others() {
    let dir = room("close-out");
    net(&dir, &["--debts", DEBTS]);
    let token = agent();
    let closed = net(&dir, &["--close-out", "1", "--token", &token]);
    assert_eq!(closed[0]["closes_out"], 1);
    // Of the seven debts two run both ways between the same two.
    assert_eq!(closed[0]["cancelled"], "1400.00", "{closed:?}");
    let looked = net(&dir, &["--look", "1", "--party", "3"]);
    assert_eq!(looked[0]["draft"]["closes_out"], 1);
    assert_eq!(
        looked[0]["draft"]["net_before"],
        looked[0]["draft"]["net_after"]
    );
    assert_eq!(approve(&dir)[0]["state"], "booked");
    let shown = net(&dir, &["--show"]);
    assert_eq!(shown[0]["owed"], "23150.50");
    // Nothing is left to set off, and it is said so.
    let why = refused(&dir, &["--close-out", "1", "--token", &token]);
    assert!(why.contains("nothing to set off"), "{why}");
    refused(&dir, &["--close-out", "9", "--token", &token]);
    refused(&dir, &["--close-out", "1"]);
}

#[test]
fn more_than_one_payment_can_be_of_is_not_called_settled() {
    let dir = room("too-much");
    let debts = dir.join("debts");
    let row = |debt: u32, to: u32| {
        json!({ "debt": debt, "from": 1, "to": to, "amount": "100000000000000000.00",
            "since": "2026-10-02" })
    };
    std::fs::write(&debts, format!("{}\n{}\n", row(1, 2), row(2, 3))).unwrap();
    let ask = ["--debts", debts.to_str().unwrap(), "--settle"];
    let said = net_in(CIRCLE, &dir, &ask).unwrap_err();
    assert!(said.contains("more in the end than one payment"), "{said}");
}

#[test]
fn it_says_whose_cash_would_cancel_how_much_and_books_nothing() {
    let dir = room("cash-helps");
    net(&dir, &["--debts", DEBTS]);
    let before = journal(&dir);
    let first = |party: u32, name: &str, debts: u32| json!({ "party": party, "name": name, "first_cent_cancels": debts });
    let whose = [
        first(3, "Spedition Vier Tore", 3),
        first(1, "Mühlbach Druckerei", 2),
        first(2, "Papierhaus Sonntag", 1),
    ];
    let lines = net(&dir, &["--cash-helps"]);
    assert_eq!(lines[..3], whose);
    assert_eq!(
        lines[3..],
        [json!({ "cancelled_without_cash": "19100.00" })]
    );

    let lines = net(&dir, &["--cash-helps", "--cash", "1=100,3=500"]);
    assert_eq!(lines[..3], whose);
    let adds = |line: &Value| (line["party"].clone(), line["it_adds"].clone());
    assert_eq!(adds(&lines[3]), (json!(1), json!("100.00")));
    assert_eq!(adds(&lines[4]), (json!(3), json!("1250.50")));
    assert_eq!(
        lines[5],
        json!({
            "cancelled_without_cash": "19100.00", "cancelled_with_it": "20550.50",
            "cash_used": "600.00", "each_cent_cancels": "2.41",
        })
    );
    assert!(journal(&dir) == before);
    // What a proposal with that cash would then say.
    let agent = agent();
    let proposed = &net(
        &dir,
        &["--propose", "--token", &agent, "--cash", "1=100,3=500"],
    )[0];
    assert_eq!(proposed["cancelled"], "20550.50");
    assert_eq!(proposed["cash_needed"], "600.00");

    let why = refused(&dir, &["--cash-helps", "--cash", "9=100"]);
    assert!(
        why.contains("there is no party 9") || why.contains("party 9"),
        "{why}"
    );
    let why = refused(&dir, &["--cash-helps", "--cash", "1=0"]);
    assert!(why.contains("offers no cash"), "{why}");
}

#[test]
fn a_sum_is_lent_where_it_cancels_the_most() {
    let dir = room("lend");
    net(&dir, &["--debts", DEBTS]);
    let before = journal(&dir);
    let lines = net(&dir, &["--cash-helps", "--lend", "2000"]);
    let lend =
        |party: u32, name: &str, sum: &str| json!({ "party": party, "name": name, "lend": sum });
    assert_eq!(lines[3], lend(1, "Mühlbach Druckerei", "1300.00"));
    assert_eq!(lines[4], lend(3, "Spedition Vier Tore", "700.00"));
    assert_eq!(lines[5]["cancelled_with_it"], "22150.50");
    // More than is of use is not lent.
    let lines = net(&dir, &["--cash-helps", "--lend", "99999"]);
    assert_eq!(lines[5]["cash_used"], "4400.00");
    assert_eq!(lines[5]["cancelled_with_it"], "24550.50");
    let more = net(&dir, &["--cash-helps", "--lend", "90000000000000000"]);
    assert_eq!(more, lines);
    let why = refused(&dir, &["--cash-helps", "--lend", "0"]);
    assert!(why.contains("nothing to lend"), "{why}");
    assert!(journal(&dir) == before);
}
