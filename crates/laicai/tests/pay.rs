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
fn the_same_lines_write_the_same_journal_and_cut_into_runs_the_same_balances() {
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
    // Which orders of which file were done last is in the book too, and that
    // is all in which the two differ.
    let without_state = |dir: &Path| {
        let mut shown = show(dir);
        shown.as_object_mut().unwrap().remove("state");
        shown
    };
    assert_eq!(without_state(&once), without_state(&often));
}

/// Two days with everything in them that has no key: said twice, each of
/// these would do something else than said once.
const NO_KEYS: &str = r#"{"time": "2026-12-23 09:00"}
{"take": {"party": 1, "key": 50, "asset": "EUR", "amount": "40.00"}}
{"bring": {"party": 1, "key": 51, "asset": "EUR", "amount": "100.00"}}
{"keep": {"party": 1, "asset": "EUR", "amount": "0.00"}}
{"keep": {"party": 1, "asset": "EUR", "amount": "80.00"}}
{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "50.00"}}
{"limit": {"party": 3, "to": 4, "asset": "EUR", "amount": "100.00"}}
{"limit": {"party": 3, "to": 4, "asset": "EUR", "amount": "5.00"}}
{"bring": {"party": 3, "key": 52, "asset": "EUR", "amount": "30.00"}}
{"pay": {"party": 3, "key": 2, "to": 4, "asset": "EUR", "amount": "20.00"}}
{"suspend": {"party": 2}}
{"readmit": {"party": 2}}
{"needs": true}
{"close": true}
{"time": "2026-12-24 09:00"}
{"bring": {"party": 1, "key": 53, "asset": "EUR", "amount": "7.00"}}
{"pay": {"party": 1, "key": 3, "to": 2, "asset": "EUR", "amount": "200.00"}}
{"suspend": {"party": 4}}
{"readmit": {"party": 4}}
{"pay": {"party": 3, "key": 4, "to": 4, "asset": "EUR", "amount": "3.00"}}
"#;

#[test]
fn a_file_of_orders_given_again_does_nothing_again() {
    for (name, orders) in [("example", example()), ("no-keys", NO_KEYS.to_owned())] {
        let dir = room(&format!("again-{name}"));
        pay(&dir, &orders);
        let before = show(&dir);
        let answers = pay(&dir, &orders);
        let did = answers.iter().filter(|a| a["again"] != true).count();
        assert_eq!(did, 0, "{name}");
        assert_eq!(show(&dir), before, "{name}");
        // What is put after it is done, and only that.
        let more = r#"{"bring": {"party": 1, "key": 99, "asset": "EUR", "amount": "1.00"}}"#;
        let answers = pay(&dir, &format!("{orders}{more}"));
        let did = answers.iter().filter(|a| a["again"] != true).count();
        assert_eq!(did, 1, "{name}");
    }
}

/// Its limit was lifted and its day is over, so doing it again would put the
/// limit back and close the next day.
#[test]
fn a_file_given_again_after_other_orders_is_asked_about() {
    let dir = room("since");
    let file = r#"{"time": "2026-12-23 09:00"}
{"bring": {"party": 1, "key": 1, "asset": "EUR", "amount": "100.00"}}
{"limit": {"party": 1, "asset": "EUR", "amount": "10.00"}}
{"close": true}
"#;
    pay(&dir, file);
    let since = r#"{"time": "2026-12-24 09:00"}
{"limit": {"party": 1, "asset": "EUR"}}
{"pay": {"party": 2, "key": 1, "to": 3, "asset": "EUR", "amount": "60.00"}}
"#;
    pay(&dir, since);
    let before = show(&dir);
    let (answers, failed) = pay_in(HOUSE, &dir, file, &[]);
    let said = failed.unwrap();
    assert!(
        said.contains("lines 1 to 4") && said.contains("--from 5"),
        "{said}"
    );
    assert_eq!((answers, show(&dir)), (vec![], before.clone()));
    // Going on is told where, and does only what is new.
    let more = format!("{file}{}", r#"{"suspend": {"party": 4}}"#);
    let (answers, failed) = pay_in(HOUSE, &dir, &more, &["--from", "5"]);
    assert_eq!(failed, None);
    let did = answers.iter().filter(|a| a["again"] != true).count();
    assert_eq!(did, 1);
    let (answers, failed) = pay_in(HOUSE, &dir, file, &["--from", "1"]);
    assert_eq!(failed, None);
    assert_eq!(answers[3]["let_go"], json!([[2, 1]]));

    // What happens once however often it is given needs no question.
    let dir = room("since-keys");
    let file = file.lines().take(2).collect::<Vec<_>>().join("\n");
    pay(&dir, &file);
    pay(&dir, since);
    let answers = pay(&dir, &file);
    assert_eq!(answers[0]["refused"], "the time does not go back");
    assert_eq!(has(&show(&dir), 1, "EUR"), "100.00");
}

#[test]
fn an_order_that_was_refused_is_not_done_later_unasked() {
    let dir = room("refused");
    let take = r#"{"time": "2026-12-23 09:00"}
{"take": {"party": 1, "key": 1, "asset": "EUR", "amount": "5.00"}}"#;
    let bring = r#"{"bring": {"party": 1, "key": 1, "asset": "EUR", "amount": "5.00"}}"#;
    assert!(pay(&dir, take)[1]["refused"].is_string());
    pay(&dir, bring);
    let (answers, failed) = pay_in(HOUSE, &dir, take, &[]);
    assert!(failed.unwrap().contains("--from 3"));
    assert_eq!(answers, Vec::<Value>::new());
    assert_eq!(has(&show(&dir), 1, "EUR"), "5.00");
}

const NINE: &str = r#"{"time": "2026-12-23 09:00"}"#;

fn limit(amount: &str) -> String {
    format!(r#"{{"limit": {{"party": 1, "to": 2, "asset": "EUR", "amount": "{amount}"}}}}"#)
}

/// The lines after it were done once too, but before those that were done
/// over. Nobody but the giver knows whether they are still to come.
#[test]
fn a_file_done_over_that_breaks_off_is_asked_about() {
    let dir = room("over");
    let file = [NINE, &limit("10.00"), &limit("20.00")].join("\n");
    pay(&dir, &file);
    pay(&dir, &limit("99.00"));
    // It breaks off at a third line that cannot be read.
    let broken = [NINE, &limit("10.00"), "{"].join("\n");
    let (answers, failed) = pay_in(HOUSE, &dir, &broken, &["--from", "1"]);
    assert_eq!((answers.len(), failed.is_some()), (2, true));
    let (_, failed) = pay_in(HOUSE, &dir, &file, &[]);
    assert!(
        failed
            .unwrap()
            .contains("--from 3 to go on where the last run stopped")
    );
}

/// Files often begin with the same line. The last one done says nothing of
/// how far another came.
#[test]
fn a_file_that_begins_like_the_last_one_is_not_taken_for_it() {
    let dir = room("begins");
    let first = [NINE, &limit("900.00"), r#"{"close": true}"#].join("\n");
    pay(&dir, &first);
    pay(
        &dir,
        &format!("{}\n{}", NINE.replace("23", "24"), limit("10.00")),
    );
    pay(&dir, &format!("{NINE}\n{}", r#"{"needs": true}"#));
    let before = show(&dir);
    let (answers, failed) = pay_in(HOUSE, &dir, &first, &[]);
    assert!(failed.unwrap().contains("--from 4 to go on behind them"));
    assert_eq!((answers, show(&dir)), (vec![], before));
}

/// How many marks a journal that was cut off has, and whether the limit.
fn left_in(journal: &[u8]) -> (usize, bool) {
    let bytes = journal.to_vec();
    let (books, _) = laicai_book::DurableBook::open(laicai_book::MemStorage { bytes }).unwrap();
    let book = books.book();
    let all = book.postings().filter_map(|p| book.transfer(p.transfer));
    let (mut marks, mut limited) = (0, false);
    for t in all {
        marks += usize::from(t.code == 78);
        limited |= t.amount == 90_002;
    }
    (marks, limited)
}

/// Cut off anywhere, then something else, then the file again: a limit that
/// may have been set is never put back unasked, and one that was not set is
/// never said to have been.
#[test]
fn a_file_that_a_crash_broke_off_is_asked_about_after_other_orders() {
    let whole = room("torn-whole");
    let file = [NINE, &limit("900.00")].join("\n");
    pay(&whole, &file);
    let bytes = std::fs::read(whole.join("journal")).unwrap();
    let end = bytes.iter().rposition(|b| *b != 0).unwrap() + 1;
    let dir = room("torn");
    let mut said = [0; 3];
    for cut in (0..end).step_by(17).chain([end - 1, end]) {
        std::fs::write(dir.join("journal"), &bytes[..cut]).unwrap();
        let (_, limited) = left_in(&bytes[..cut]);
        pay(&dir, &limit("10.00"));
        let (_, failed) = pay_in(HOUSE, &dir, &file, &[]);
        let which = match failed {
            None => 0,
            Some(why) if why.contains("broke off at line 2") => 1,
            Some(why) if why.contains("lines 1 to 2 were done") => 2,
            Some(why) => panic!("{why}"),
        };
        // Not begun, begun and nobody knows, and done.
        assert!(if limited { which > 0 } else { which < 2 }, "cut at {cut}");
        said[which] += 1;
    }
    assert!(said.iter().all(|n| *n > 0), "{said:?}");
}

/// Two runs broke off, each between an order and its answer: the second
/// moved the clock, so the first file's `close` would close another day.
#[test]
fn an_order_that_broke_off_counts_as_one_that_came_since() {
    let dir = room("two-breaks");
    let close = format!("{NINE}\n{}", r#"{"close": true}"#);
    pay(&dir, NINE);
    break_off(&dir, &close);
    break_off(&dir, &NINE.replace("23", "24"));
    let before = show(&dir);
    let (_, failed) = pay_in(HOUSE, &dir, &close, &[]);
    assert!(failed.unwrap().contains("a run broke off at line 2"));
    assert_eq!(show(&dir), before);

    // One that was refused, where nobody knows it, is not done later.
    let dir = room("refused-break");
    let take = r#"{"take": {"party": 1, "key": 1, "asset": "EUR", "amount": "5.00"}}"#;
    break_off(&dir, take);
    pay(&dir, &take.replace("take", "bring"));
    assert!(pay_in(HOUSE, &dir, take, &[]).1.is_some());
}

/// Runs orders and is cut off just before the last is marked as done.
fn break_off(dir: &Path, orders: &str) {
    pay(dir, orders);
    cut_last_mark(dir);
}

fn cut_last_mark(dir: &Path) {
    let journal = dir.join("journal");
    let bytes = std::fs::read(&journal).unwrap();
    let mut end = bytes.iter().rposition(|b| *b != 0).unwrap() + 1;
    let marks = left_in(&bytes[..end]).0;
    while left_in(&bytes[..end]).0 == marks {
        end -= 1;
    }
    std::fs::write(&journal, &bytes[..end]).unwrap();
}

#[cfg(unix)]
#[test]
fn an_answer_nobody_heard_is_given_again() {
    let dir = room("unheard");
    let file = dir.join("orders");
    let take = r#"{"take": {"party": 1, "key": 1, "asset": "EUR", "amount": "5.00"}}"#;
    std::fs::write(&file, take).unwrap();
    let (reads, writes) = std::io::pipe().unwrap();
    drop(reads);
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(["pay", "--house", HOUSE, "--orders"])
        .arg(&file)
        .arg("--journal")
        .arg(dir.join("journal"))
        .stdout(writes)
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!ran.success());
    assert!(pay(&dir, take)[0]["refused"].is_string());
}

#[cfg(unix)]
#[test]
fn orders_through_a_pipe_are_all_done() {
    let dir = room("pipe");
    let journal = dir.join("journal");
    let mut run = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args([
            "pay",
            "--house",
            HOUSE,
            "--orders",
            "/dev/stdin",
            "--journal",
        ])
        .arg(&journal)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut into = run.stdin.take().unwrap();
    std::io::Write::write_all(&mut into, example().as_bytes()).unwrap();
    drop(into);
    let out = run.wait_with_output().unwrap();
    assert!(out.status.success());
    let other = room("no-pipe");
    let answers: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(answers, pay(&other, &example()));
}

#[test]
fn a_file_with_a_mistake_in_it_goes_on_from_there_once_it_is_mended() {
    let whole = room("unmistaken");
    pay(&whole, NO_KEYS);
    let lines: Vec<&str> = NO_KEYS.lines().collect();
    let dir = room("mended");
    for at in 0..lines.len() {
        let _ = std::fs::remove_file(dir.join("journal"));
        let mut wrong = lines.clone();
        wrong[at] = r#"{"keeep": 1}"#;
        let (_, failed) = pay_in(HOUSE, &dir, &wrong.join("\n"), &[]);
        assert!(failed.unwrap().contains(&format!("line {}: ", at + 1)));
        pay(&dir, NO_KEYS);
        assert_eq!(
            show(&dir)["parties"],
            show(&whole)["parties"],
            "line {}",
            at + 1
        );
    }
}

#[test]
fn a_journal_cut_anywhere_goes_on_when_the_file_is_given_again() {
    for (name, orders, cuts) in [("example", example(), 12), ("no-keys", NO_KEYS.into(), 150)] {
        let whole = room(&format!("whole-{name}"));
        pay(&whole, &orders);
        let bytes = std::fs::read(whole.join("journal")).unwrap();
        let end = bytes.iter().rposition(|b| *b != 0).unwrap() + 1;
        let state = show(&whole);
        let dir = room(&format!("cut-{name}"));
        for part in 1..cuts {
            std::fs::write(dir.join("journal"), &bytes[..end * part / cuts]).unwrap();
            pay(&dir, &orders);
            assert_eq!(
                show(&dir)["parties"],
                state["parties"],
                "{name}: {part}/{cuts}"
            );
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

    // More happens in the same second. The two totals differ, and say of
    // themselves that they are of two moments, or the notary would seem to
    // have signed two answers to one question.
    let more = r#"{"bring": {"party": 4, "key": 90, "asset": "EUR", "amount": "1.00"}}"#;
    let (_, failed) = pay_in(HOUSE, &dir, more, &["--demo-keys", "--statements", path]);
    assert_eq!(failed, None);
    let later = std::fs::read_to_string(&statements).unwrap();
    let signed = |text: &str, balance: &str| {
        let line = text.lines().find(|l| l.contains(balance)).unwrap();
        serde_json::from_str::<Value>(line).unwrap()
    };
    let (before, after) = (signed(&text, "40000.00"), signed(&later, "40001.00"));
    assert_eq!(before["second"], after["second"]);
    assert_ne!(before["count"], after["count"]);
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
fn a_plan_is_of_money_and_not_of_time() {
    let dir = room("plan");
    let file = dir.join("orders");
    let plan = |orders: &str| {
        std::fs::write(&file, orders).unwrap();
        let (ok, out, beside) =
            laicai(&["pay", "--house", HOUSE, "--plan", file.to_str().unwrap()]);
        if !ok {
            return Err(beside);
        }
        let lines = out.lines().map(|l| serde_json::from_str(l).unwrap());
        Ok(lines.collect::<Vec<Value>>())
    };
    let pay = |party, key, to, amount: &str, more: &str| {
        format!(
            r#"{{"pay": {{"party": {party}, "key": {key}, "to": {to}, "asset": "EUR", "amount": "{amount}"{more}}}}}
"#
        )
    };
    let nine = "{\"time\": \"2026-12-23 09:00\"}\n";
    let settled = |lines: &[Value], asset: &str| {
        let of = lines.iter().filter(|l| l["asset"] == asset);
        of.map(|l| (l["settled"].clone(), l["waiting"].clone()))
            .collect::<Vec<_>>()
    };

    // Due at ten and at four, and given at nine: they never meet.
    let from = |at: &str| format!(r#", "from": "2026-12-23 {at}""#);
    let due = nine.to_owned()
        + &pay(1, 1, 2, "10.00", &from("10:00"))
        + &pay(2, 1, 1, "10.00", &from("16:00"));
    let lines = plan(&due).unwrap();
    assert!(
        settled(&lines, "EUR")
            .iter()
            .all(|s| *s == (json!(2), json!(0)))
    );
    assert_eq!(lines[0]["waited_seconds"]["longest"], 6 * 3600);

    // It would be let go at ten, before the money for it comes at four.
    let till = r#", "till": "2026-12-23 10:00""#;
    let four = "{\"time\": \"2026-12-23 16:00\"}\n";
    let brief = nine.to_owned() + &pay(1, 1, 2, "10.00", till) + four + &pay(2, 1, 1, "10.00", "");
    let lines = plan(&brief).unwrap();
    assert!(
        settled(&lines, "EUR")
            .iter()
            .all(|s| *s == (json!(2), json!(0)))
    );

    // Said twice is given once, unless it is not the same.
    let twice = nine.to_owned() + &pay(1, 1, 2, "10.00", "") + &pay(1, 1, 2, "10.00", "");
    let lines = plan(&twice).unwrap();
    assert!(
        settled(&lines, "EUR")
            .iter()
            .all(|s| *s == (json!(1), json!(0)))
    );
    let other = nine.to_owned() + &pay(1, 1, 2, "10.00", "") + &pay(1, 1, 2, "11.00", "");
    assert!(plan(&other).unwrap_err().contains("line 3: "));

    // Half of a trade waits for the other half, whatever the money.
    let half = |asset: &str, amount: &str| {
        format!(r#", "against": {{"asset": "{asset}", "amount": "{amount}"}}"#)
    };
    let first = nine.to_owned() + &pay(1, 1, 2, "10.00", &half("USD", "11.00"));
    assert!(plan(&first).unwrap_err().contains("line 2: the other half"));
    let second = pay(2, 1, 1, "11.00", &half("EUR", "10.00")).replacen(
        r#""asset": "EUR""#,
        r#""asset": "USD""#,
        1,
    );
    let lines = plan(&(first + four + &second)).unwrap();
    for asset in ["EUR", "USD"] {
        assert!(
            settled(&lines, asset)
                .iter()
                .all(|s| *s == (json!(1), json!(0)))
        );
    }
    assert!(lines.iter().all(|l| l["waited_seconds"]["longest"] == 0));

    let back = nine.to_owned() + four + nine;
    assert!(
        plan(&back)
            .unwrap_err()
            .contains("line 3: the time does not go back")
    );

    // Three payments, each near the most that one can be.
    let units = |key| {
        pay(1, key, 2, "10000000000000", "").replacen(
            r#""asset": "EUR""#,
            r#""asset": "units:7001""#,
            1,
        )
    };
    let lines = plan(&(nine.to_owned() + &units(1) + &units(2) + &units(3))).unwrap();
    for line in lines.iter().filter(|l| l["asset"] == "units:7001") {
        assert_eq!((&line["settled"], &line["waiting"]), (&json!(3), &json!(0)));
        assert_eq!(line["brought"], "30000000000000.000000");
    }

    let tomorrow = r#", "from": "2026-12-24 09:00""#;
    let over = nine.to_owned() + &pay(1, 1, 2, "10.00", "") + &pay(2, 1, 1, "10.00", tomorrow);
    assert!(
        plan(&over)
            .unwrap_err()
            .contains("line 3: a plan is of one day")
    );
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

#[test]
fn figures_and_what_waits_are_read_back_from_the_journal() {
    let dir = room("figures");
    // Lines with nothing on them are no orders.
    let orders = format!(
        "\n{NINE}\n\n{}\n{}\n{}\n",
        r#"{"bring": {"party": 1, "key": 1, "asset": "EUR", "amount": "9.00"}}"#,
        r#"{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "9.00"}}"#,
        r#"{"pay": {"party": 1, "key": 2, "to": 2, "asset": "EUR", "amount": "1.00", "from": "2026-12-23 15:00", "till": "2026-12-23 16:00"}}"#,
    );
    assert_eq!(pay(&dir, &orders).len(), 4);
    let state = show(&dir)["state"].clone();
    let needs = pay(&dir, &format!("{orders}{}", r#"{"needs": true}"#));
    assert_eq!(needs[4], json!({ "bring": [], "held": [[1, 2]] }));
    assert_eq!(show(&dir)["state"], state, "a question changes nothing");

    let (figures, failed) = pay_in(HOUSE, &dir, "", &["--figures"]);
    assert_eq!(failed, None);
    let euros = figures.iter().find(|f| f["asset"] == "EUR").unwrap();
    assert_eq!(euros["day"], "2026-12-23");
    assert_eq!(
        (&euros["value"], &euros["settled"]),
        (&json!("9.00"), &json!(1))
    );
    // The euro that waits for three o'clock could have been paid if party 1
    // had one; it has none left.
    assert_eq!(euros["at_most_by_hour"], json!({ "09": "9.00" }));
    let shown = show(&dir);
    let parties = shown["parties"].as_array().unwrap();
    let waiting: Vec<&Value> = parties
        .iter()
        .flat_map(|p| p["waiting"].as_array().unwrap())
        .collect();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["from"], "2026-12-23 15:00:00");
    assert_eq!(waiting[0]["till"], "2026-12-23 16:00:00");
}

/// An order without a key leaves nothing else to tell whether it was done.
#[test]
fn what_was_said_without_a_key_can_be_seen() {
    let dir = room("told");
    let orders = r#"{"time": "2026-12-23 09:00"}
{"keep": {"party": 1, "asset": "EUR", "amount": "80.00"}}
{"limit": {"party": 1, "asset": "EUR", "amount": "9.00"}}
{"limit": {"party": 1, "to": 2, "asset": "EUR", "amount": "5.00"}}
{"suspend": {"party": 4}}
{"close": true}"#;
    pay(&dir, orders);
    let shown = show(&dir);
    assert_eq!(shown["closed"], "2026-12-23");
    let of = |party: u64, asset: &str| {
        let parties = shown["parties"].as_array().unwrap();
        let mut found = parties.iter();
        let line = found.find(|p| p["party"] == party && p["asset"] == asset);
        line.unwrap().clone()
    };
    let one = of(1, "EUR");
    assert_eq!(
        (&one["keeps"], &one["limit"]),
        (&json!("80.00"), &json!("9.00"))
    );
    assert_eq!(one["limits"], json!({ "2": "5.00" }));
    assert_eq!(of(4, "USD")["suspended"], true);
    for nothing in ["keeps", "limit", "limits", "suspended"] {
        assert_eq!(of(2, "EUR").get(nothing), None);
    }

    // And a file that is done does not even make the journal longer.
    let written = || {
        let bytes = std::fs::read(dir.join("journal")).unwrap();
        bytes.iter().rposition(|b| *b != 0)
    };
    let before = written();
    pay(&dir, orders);
    assert_eq!(written(), before);
}

#[test]
fn a_run_that_broke_off_while_doing_a_file_over_is_named() {
    let dir = room("over-broken");
    let file = format!("{NINE}\n{}", limit("10.00"));
    pay(&dir, &file);
    pay(&dir, &limit("99.00"));
    let (_, failed) = pay_in(HOUSE, &dir, &file, &["--from", "1"]);
    assert_eq!(failed, None);
    cut_last_mark(&dir);
    pay(
        &dir,
        r#"{"bring": {"party": 2, "key": 1, "asset": "EUR", "amount": "1.00"}}"#,
    );
    let (_, failed) = pay_in(HOUSE, &dir, &file, &[]);
    assert!(failed.unwrap().contains("a run broke off at line 2"));
}
