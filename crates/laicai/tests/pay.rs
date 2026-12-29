//! `laicai pay`: payments in from files, answers out, and a journal that is
//! all there is between one run and the next.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use serde_json::{Value, json};

const HOUSE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/house.json");
const ORDERS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/house-orders.jsonl"
);

/// A directory of this test's own, emptied.
fn room(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-pay-{name}-{}", std::process::id()));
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

/// Runs orders through the house kept in `dir`: what it answered, and what
/// it said if it stopped.
fn pay_in(house: &str, dir: &Path, orders: &str, more: &[&str]) -> (Vec<Value>, Option<String>) {
    let (journal, file) = (dir.join("journal"), dir.join("orders"));
    std::fs::write(&file, orders).unwrap();
    let args = [
        "pay",
        "--house",
        house,
        "--journal",
        journal.to_str().unwrap(),
        "--orders",
        file.to_str().unwrap(),
    ];
    let (ok, out, beside) = laicai(&[&args, more].concat());
    let answers = out.lines().map(|l| serde_json::from_str(l).unwrap());
    (answers.collect(), (!ok).then_some(beside))
}

fn pay(dir: &Path, orders: &str) -> Vec<Value> {
    let (answers, failed) = pay_in(HOUSE, dir, orders, &[]);
    assert_eq!(failed, None);
    answers
}

fn example() -> String {
    std::fs::read_to_string(ORDERS).unwrap()
}

/// What `--show` says a party has of an asset.
fn has(shown: &Value, party: u64, asset: &str) -> String {
    let parties = shown["parties"].as_array().unwrap();
    let place = parties
        .iter()
        .find(|p| p["party"] == party && p["asset"] == asset);
    place.unwrap()["has"].as_str().unwrap().to_owned()
}

fn show(dir: &Path) -> Value {
    let (mut answers, failed) = pay_in(HOUSE, dir, "", &["--show"]);
    assert_eq!(failed, None);
    answers.pop().unwrap()
}

#[test]
fn the_example_settles_a_loop_and_a_trade_and_closes_its_day() {
    let dir = room("example");
    let answers = pay(&dir, &example());
    let looped = json!({
        "payment": [1, 3], "standing": "settled", "settled": [[2, 1], [3, 1]],
    });
    assert!(answers.contains(&looped), "{answers:?}");
    let traded = json!({ "brought": [1, 2], "settled": [[1, 4], [4, 1]] });
    assert!(answers.contains(&traded), "{answers:?}");
    let close = answers.last().unwrap();
    assert_eq!(close["closed"], "2026-12-23");
    assert_eq!(close["let_go"], json!([[3, 3]]));

    let shown = show(&dir);
    assert_eq!(has(&shown, 1, "units:7001"), "500.000000");
    assert_eq!(has(&shown, 4, "EUR"), "40000.00");
    let all = shown["parties"].as_array().unwrap();
    assert!(all.iter().all(|p| p["waiting"] == json!([])));
}

#[test]
fn the_same_lines_write_the_same_journal_and_cut_into_runs_the_same_book() {
    let (once, often) = (room("once"), room("often"));
    let answers = pay(&once, &example());
    let mut each = Vec::new();
    for line in example().lines() {
        each.extend(pay(&often, line));
    }
    assert_eq!(each, answers);
    let again = room("again");
    pay(&again, &example());
    let bytes = |dir: &Path| std::fs::read(dir.join("journal")).unwrap();
    assert!(bytes(&once) == bytes(&again));
    // Opening a journal cuts off the space zeroed ahead in it, so after many
    // runs the file is another, and the book is the same.
    assert_eq!(show(&once), show(&often));
}

#[test]
fn a_journal_cut_anywhere_goes_on_when_the_lines_are_given_again() {
    let whole = room("whole");
    pay(&whole, &example());
    let bytes = std::fs::read(whole.join("journal")).unwrap();
    let end = bytes.iter().rposition(|b| *b != 0).unwrap() + 1;
    let state = show(&whole);
    for part in 1..12 {
        let dir = room("cut");
        std::fs::write(dir.join("journal"), &bytes[..end * part / 12]).unwrap();
        // Every key is taken once, so that nothing happens twice. What has
        // no key is the time, which does not go back, and is refused then.
        let (_, failed) = pay_in(HOUSE, &dir, &example(), &[]);
        assert_eq!(failed, None, "cut at {part}/12");
        let again = show(&dir);
        for party in 1..=4 {
            for asset in ["EUR", "USD", "units:7001"] {
                let had = has(&state, party, asset);
                assert_eq!(has(&again, party, asset), had, "cut at {part}/12");
            }
        }
    }
}

#[test]
fn everybody_can_check_that_their_balance_is_in_the_total() {
    let dir = room("statements");
    pay(&dir, &example());
    let statements = dir.join("statements");
    let path = statements.to_str().unwrap();
    let (answers, failed) = pay_in(HOUSE, &dir, "", &["--demo-keys", "--statements", path]);
    assert_eq!((answers, failed), (vec![json!({ "statements": 12 })], None));
    // The demo notary's key, from the seed `serve --demo-keys` signs with.
    let seed = ed25519_dalek::SigningKey::from_bytes(&[0x22; 32]);
    let notary = laicai_core::hex::encode(seed.verifying_key().as_bytes());
    let check = |path: &Path| {
        laicai(&[
            "verify-balance",
            path.to_str().unwrap(),
            "--notary",
            &notary,
        ])
    };
    let (ok, said, _) = check(&statements);
    assert!(ok);
    assert!(
        said.contains(
            "party 4 has 40000.00 EUR at 2026-12-23 18:00:00, in a total of 110000.00 for 4 parties"
        ),
        "{said}"
    );

    let text = std::fs::read_to_string(&statements).unwrap();
    let mine = text
        .lines()
        .find(|l| l.contains("\"balance\":\"40000.00\""))
        .unwrap();
    let one = dir.join("one");
    for (from, to) in [
        ("\"balance\":\"40000.00\"", "\"balance\":\"40000.01\""),
        ("\"at\":\"2026-12-23 18", "\"at\":\"2026-12-23 19"),
        ("\"sum\":\"110000.00\"", "\"sum\":\"110001.00\""),
    ] {
        assert!(mine.contains(from), "{mine}");
        std::fs::write(&one, mine.replace(from, to)).unwrap();
        assert!(!check(&one).0, "{to}");
    }
    std::fs::write(&one, "").unwrap();
    assert!(!check(&one).0, "nothing is no proof");
}

#[test]
fn a_plan_says_how_much_money_a_day_takes() {
    let (ok, out, beside) = laicai(&["pay", "--house", HOUSE, "--plan", ORDERS]);
    assert!(ok, "{beside}");
    let lines: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let euros: Vec<&Value> = lines.iter().filter(|l| l["asset"] == "EUR").collect();
    let (least, most) = (euros[0], euros[euros.len() - 1]);
    assert_eq!(
        (&least["percent"], &most["percent"]),
        (&json!(0), &json!(100))
    );
    assert_eq!(least["brought"], least["money"]["least"]);
    assert_eq!(most["brought"], most["money"]["most"]);
    assert!(euros.iter().all(|l| l["waiting"] == 0));
    assert_eq!(most["waited_seconds"]["average"], 0);
    let refused = laicai(&["pay", "--house", HOUSE, "--plan", ORDERS, "--journal", "x"]);
    assert!(!refused.0);
}

#[test]
fn a_line_that_cannot_be_read_stops_the_run_and_keeps_what_came_before() {
    let dir = room("lines");
    let good = r#"{"bring": {"party": 1, "key": 1, "asset": "EUR", "amount": "5.00"}}"#;
    for bad in [
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": 5}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "-5.00"}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "5.001"}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 9, "asset": "EUR", "amount": "5.00"}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "GBP", "amount": "5.00"}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "5.00", "soon": 1}}"#,
        r#"{"pay": {"party": 1, "party": 2, "key": 1, "to": 2, "asset": "EUR", "amount": "5.00"}}"#,
        r#"{"cancel": {"party": 1, "key": 1}, "needs": true}"#,
        r#"{"time": "2026-02-30 09:00"}"#,
        r#"{"close": false}"#,
        r#"{"refund": {"party": 1, "key": 1}}"#,
        "[]",
        "{",
    ] {
        let (answers, failed) = pay_in(HOUSE, &dir, &format!("{good}\n{bad}\n{good}"), &[]);
        assert_eq!(answers.len(), 1, "{bad}");
        assert!(failed.unwrap().contains("line 2: "), "{bad}");
    }
    assert_eq!(has(&show(&dir), 1, "EUR"), "5.00");
}

#[test]
fn a_journal_is_one_houses_and_stays_untouched_by_another() {
    let dir = room("others");
    pay(&dir, &example());
    let before = std::fs::read(dir.join("journal")).unwrap();
    let house = std::fs::read_to_string(HOUSE).unwrap();
    let other = dir.join("house.json");
    for (from, to) in [
        ("\"cell\": 7", "\"cell\": 8"),
        ("{ \"id\": 1, ", "{ \"id\": 9, "),
        ("\"USD\", ", ""),
    ] {
        assert!(house.contains(from));
        std::fs::write(&other, house.replace(from, to)).unwrap();
        let (_, failed) = pay_in(other.to_str().unwrap(), &dir, "", &["--show"]);
        assert!(failed.unwrap().contains("not this house's"), "{to}");
        assert_eq!(std::fs::read(dir.join("journal")).unwrap(), before);
    }
    // Somebody may join.
    let joined = house.replace(
        "{ \"id\": 1, ",
        "{ \"id\": 9, \"name\": \"New\" }, { \"id\": 1, ",
    );
    std::fs::write(&other, joined).unwrap();
    let pays = r#"{"time": "2026-12-24 09:00"}
{"bring": {"party": 9, "key": 1, "asset": "EUR", "amount": "5.00"}}
{"pay": {"party": 9, "key": 1, "to": 1, "asset": "EUR", "amount": "5.00"}}"#;
    let (answers, failed) = pay_in(other.to_str().unwrap(), &dir, pays, &[]);
    assert_eq!(failed, None);
    assert_eq!(answers[2]["standing"], "settled");
}

#[test]
fn a_house_file_with_a_mistake_in_it_opens_nothing() {
    let dir = room("mistakes");
    let house = std::fs::read_to_string(HOUSE).unwrap();
    let wrong = dir.join("house.json");
    for (from, to) in [
        ("\"laicai_house\": 1", "\"laicai_house\": 2"),
        ("\"EUR\", \"USD\"", "\"EUR\", \"EUR\""),
        ("\"EUR\", \"USD\"", "\"EUR\", \"Dollars\""),
        ("\"id\": 2", "\"id\": 1"),
        ("\"id\": 2", "\"id\": 0"),
        ("2026-12-23", "2026-13-23"),
        ("\"cell\": 7", "\"cell\": 7, \"sell\": 7"),
    ] {
        std::fs::write(&wrong, house.replacen(from, to, 1)).unwrap();
        let (_, failed) = pay_in(wrong.to_str().unwrap(), &dir, "", &[]);
        assert!(failed.is_some(), "{to}");
        assert!(!dir.join("journal").exists(), "{to}");
    }
}

#[test]
fn the_journal_passes_the_checker_and_holds_the_same_state() {
    let dir = room("checker");
    pay(&dir, &example());
    let journal = dir.join("journal");
    let (ok, said, beside) = laicai(&["check-journal", journal.to_str().unwrap()]);
    assert!(ok, "{beside}");
    let state = show(&dir)["state"].as_str().unwrap().to_owned();
    assert!(said.contains(&state), "{said}");
}
