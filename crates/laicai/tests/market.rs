//! `laicai market`: orders in from files, answers out, and a journal that
//! is all there is between one run and the next.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

use laicai_book::{Command, Journal, MemStorage, Position};
use serde_json::Value;

const VENUE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/venue.json");
const ORDERS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/venue-orders.jsonl"
);

/// A directory of this test's own, emptied.
fn room(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-market-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs the market on `orders` and returns whether it finished, its
/// answers line by line, and what it said beside them.
fn market(venue: &str, journal: &PathBuf, orders: &str) -> (bool, Vec<Value>, String) {
    let file = journal.with_extension("orders");
    std::fs::write(&file, orders).unwrap();
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(["market", "--venue", venue, "--book", "--journal"])
        .arg(journal)
        .arg("--orders")
        .arg(&file)
        .output()
        .unwrap();
    let answers = String::from_utf8(ran.stdout).unwrap();
    let answers = answers.lines().map(|l| serde_json::from_str(l).unwrap());
    let beside = String::from_utf8_lossy(&ran.stderr).into_owned();
    (ran.status.success(), answers.collect(), beside)
}

/// What a journal holds, whichever orders shared a flush: its commands, and
/// the digest they are chained to. And in how many batches they came.
fn written(journal: &Path) -> ((Vec<Command>, Position), usize) {
    let bytes = std::fs::read(journal).unwrap();
    let (journal, found) = Journal::open(MemStorage { bytes }).unwrap();
    ((found.commands, journal.position()), found.ends.len())
}

fn example() -> String {
    std::fs::read_to_string(ORDERS).unwrap()
}

#[test]
fn the_example_trades_as_its_orders_say() {
    let dir = room("example");
    let (ok, answers, beside) = market(VENUE, &dir.join("journal"), &example());
    assert!(ok, "{beside}");
    let [.., crossing, uncovered, sweep, cancel, book] = answers.as_slice() else {
        panic!("{answers:?}");
    };
    // Alpenblick bids 101.40 and pays the 101.25 that was waiting, first
    // to the offer that came first.
    let trades = crossing["trades"].as_array().unwrap();
    assert_eq!(trades.len(), 2);
    assert_eq!(trades[0]["price"], "101.25");
    assert_eq!(trades[0]["quantity"], 100);
    assert_eq!(trades[1]["quantity"], 20);
    assert!(
        uncovered["refused"]
            .as_str()
            .unwrap()
            .contains("not enough")
    );
    assert_eq!(sweep["trades"][0]["price"], "100.50");
    assert_eq!(cancel["quantity"], 30);
    assert_eq!(book["asks"], serde_json::json!([]));
    assert_eq!(book["bids"][0]["quantity"], 170);
    // 120 units at 101.25 left Alpenblick's 40,000.00.
    assert_eq!(book["traders"][2]["cash"], "27850.00");
    assert_eq!(book["traders"][2]["units"], "120");
}

#[test]
fn orders_wait_through_a_restart_and_trade_after_it() {
    let dir = room("restart");
    let (whole, split) = (dir.join("whole"), dir.join("split"));
    let orders = example();
    let (ok, at_once, beside) = market(VENUE, &whole, &orders);
    assert!(ok, "{beside}");

    // The same orders, with the process ending after every one of them.
    let mut one_by_one = Vec::new();
    for line in orders.lines() {
        let (ok, mut answers, beside) = market(VENUE, &split, line);
        assert!(ok, "{beside}");
        assert_eq!(answers.len(), 2, "{answers:?}");
        let book = answers.pop().unwrap();
        one_by_one.extend(answers);
        one_by_one.push(book);
    }
    // Every answer is the same, trades against orders from earlier runs
    // among them, and so is the book at the end, to its digest.
    let last = one_by_one.pop().unwrap();
    let answers: Vec<Value> = one_by_one.into_iter().step_by(2).collect();
    assert_eq!(answers[..], at_once[..at_once.len() - 1]);
    assert_eq!(&last, at_once.last().unwrap());
    assert_eq!(last["state"].as_str().unwrap().len(), 64);
}

#[test]
fn the_same_orders_write_the_same_commands_however_they_are_sent() {
    let dir = room("same");
    let (a, b) = (dir.join("a"), dir.join("b"));
    let (ok, together, _) = market(VENUE, &a, &example());
    assert!(ok);
    // One at a time, each answered before the next is sent.
    let mut child = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(["market", "--venue", VENUE, "--book", "--journal"])
        .arg(&b)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    let mut from = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut apart: Vec<Value> = Vec::new();
    for line in example().lines() {
        writeln!(to, "{line}").unwrap();
        apart.push(serde_json::from_str(&from.next().unwrap().unwrap()).unwrap());
    }
    drop(to);
    apart.extend(from.map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap()));
    assert!(child.wait().unwrap().success());
    assert_eq!(together, apart);

    let ((commands, end), batches) = written(&a);
    let (one_by_one, flushes) = written(&b);
    assert_eq!((&commands, end), (&one_by_one.0, one_by_one.1));
    // Two commands open the venue. The rest came at once, or one by one.
    assert_eq!(batches, 3);
    assert_eq!(flushes, commands.len());
    assert!(commands.len() > 5);
}

/// Orders that shared a flush are found together or not at all, wherever
/// the disk stopped, and sent again they come out as if nothing had been.
#[test]
fn a_crash_in_a_shared_flush_leaves_none_of_its_orders() {
    let dir = room("torn-flush");
    let whole = dir.join("whole");
    let (ok, answers, _) = market(VENUE, &whole, &example());
    assert!(ok);
    let bytes = std::fs::read(&whole).unwrap();
    let ends = Journal::open(MemStorage { bytes }).unwrap().1.ends;
    let (opened, end) = (ends[1].offset, ends[2].offset);
    let bytes = std::fs::read(&whole).unwrap();
    let journal = dir.join("torn");
    for cut in (opened..end).step_by(97).chain([end - 1]) {
        std::fs::write(&journal, &bytes[..usize::try_from(cut).unwrap()]).unwrap();
        let (ok, shown, beside) = market(VENUE, &journal, "");
        assert!(ok, "{cut}: {beside}");
        assert_eq!(shown[0]["bids"], serde_json::json!([]), "{cut}");
        assert_eq!(shown[0]["asks"], serde_json::json!([]), "{cut}");
        let (ok, again, beside) = market(VENUE, &journal, &example());
        assert!(ok, "{cut}: {beside}");
        assert_eq!(again, answers, "{cut}");
        assert_eq!(written(&journal), written(&whole), "{cut}");
    }
}

#[test]
fn orders_sent_twice_happen_once() {
    let dir = room("twice");
    let journal = dir.join("journal");
    let (_, first, _) = market(VENUE, &journal, &example());
    let (ok, second, beside) = market(VENUE, &journal, &example());
    assert!(ok, "{beside}");
    for (again, before) in second.iter().zip(&first) {
        if before.get("order").is_some() {
            assert!(again["refused"].as_str().unwrap().contains("used before"));
            assert_eq!(again["order"], before["order"]);
        }
    }
    // Nobody's cash or units moved, and the same orders wait.
    let (was, is) = (first.last().unwrap(), second.last().unwrap());
    for part in ["bids", "asks", "traders"] {
        assert_eq!(is[part], was[part]);
    }
}

#[test]
fn the_journal_passes_the_checker_and_holds_the_same_state() {
    let dir = room("checked");
    let journal = dir.join("journal");
    let (_, answers, _) = market(VENUE, &journal, &example());
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .arg("check-journal")
        .arg(&journal)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(ran.status.success(), "{said}");
    assert!(said.contains("every invariant holds"), "{said}");
    let state = answers.last().unwrap()["state"].as_str().unwrap();
    assert!(said.contains(&format!("state {state}")), "{said}");
}

#[test]
fn a_journal_cut_short_loses_only_the_order_that_was_never_answered() {
    let dir = room("torn");
    let journal = dir.join("journal");
    let orders = example();
    let lines: Vec<&str> = orders.lines().collect();
    let (_, before, _) = market(VENUE, &journal, &lines[..2].join("\n"));
    // Where the commands end. The file itself is longer: space is laid
    // out ahead of them.
    let end = |bytes: &[u8]| laicai_book::journal::whole_len(bytes, None).unwrap();
    let kept = end(&std::fs::read(&journal).unwrap());
    let (_, with_third, _) = market(VENUE, &journal, lines[2]);

    // The machine dies part of the way through writing the third order.
    let full = std::fs::read(&journal).unwrap();
    let written = end(&full);
    assert!(written > kept + 2);
    for cut in [kept + 1, kept.midpoint(written), written - 1] {
        std::fs::write(&journal, &full[..cut]).unwrap();
        let (ok, after, beside) = market(VENUE, &journal, "");
        assert!(ok, "{beside}");
        assert!(beside.contains("torn tail"), "cut at {cut}: {beside}");
        assert_eq!(after.last(), before.last(), "cut at {cut}");
    }
    // Sent again under its key, it is taken as if for the first time.
    let (_, again, _) = market(VENUE, &journal, lines[2]);
    assert_eq!(again, with_third);
}

#[test]
fn a_journal_is_one_venues_and_stays_untouched_by_another() {
    let dir = room("other");
    let journal = dir.join("journal");
    assert!(market(VENUE, &journal, &example()).0);
    let before = std::fs::read(&journal).unwrap();

    let venue = std::fs::read_to_string(VENUE).unwrap();
    let richer = dir.join("venue.json");
    std::fs::write(&richer, venue.replace("40000.00", "90000.00")).unwrap();
    let (ok, answers, beside) = market(richer.to_str().unwrap(), &journal, &example());
    assert!(!ok);
    assert_eq!(answers.len(), 0);
    assert!(
        beside.contains("not opened with this venue file"),
        "{beside}"
    );
    assert_eq!(std::fs::read(&journal).unwrap(), before);
}

#[test]
fn a_line_that_cannot_be_read_stops_the_run_and_keeps_what_came_before() {
    let dir = room("bad");
    let journal = dir.join("journal");
    let orders = example();
    let mut lines: Vec<&str> = orders.lines().collect();
    let good = lines[0];
    for bad in [
        r#"{"place": {"trader": 2, "key": 9, "side": "sell", "price": 101.25, "quantity": 5}}"#,
        r#"{"place": {"trader": 2, "key": 9, "side": "sell", "price": "101.255", "quantity": 5}}"#,
        r#"{"place": {"trader": 2, "key": 9, "side": "sell", "price": "101.25", "quantity": 2.5}}"#,
        r#"{"place": {"trader": 2, "key": 9, "side": "sell", "price": "101.25", "quantity": 5, "note": "x"}}"#,
        r#"{"place": {"trader": 2, "key": 9, "side": "hold", "price": "101.25", "quantity": 5}}"#,
        r#"{"cancel": {"trader": 2}}"#,
        r#"{"amend": {}}"#,
        r#"{"place": {"trader": 2, "key": 9, "side": "sell", "price": "101.25", "quantity": 5, "quantity": 500}}"#,
        r#"{"cancel": {"trader": 2, "order": 16}, "cancel": {"trader": 1, "order": 16}}"#,
        "sell 5",
    ] {
        let _ = std::fs::remove_file(&journal);
        lines[1] = bad;
        let (ok, answers, beside) = market(VENUE, &journal, &lines.join("\n"));
        assert!(!ok, "{bad}");
        assert!(beside.contains("line 2"), "{bad}: {beside}");
        // The first line was answered, and nothing after the bad one ran.
        assert_eq!(answers.len(), 1, "{bad}");
        let (ok, answers, _) = market(VENUE, &journal, good);
        assert!(ok);
        assert!(
            answers[0]["refused"]
                .as_str()
                .unwrap()
                .contains("used before")
        );
        assert_eq!(answers[1]["asks"].as_array().unwrap().len(), 1, "{bad}");
    }
}

#[test]
fn a_venue_file_with_a_mistake_in_it_opens_nothing() {
    let dir = room("venue");
    let good = std::fs::read_to_string(VENUE).unwrap();
    for (from, to, says) in [
        ("\"laicai_venue\": 1", "\"laicai_venue\": 2", "laicai_venue"),
        ("\"EUR\"", "\"EUX\"", "not a currency"),
        ("\"2026-01-05\"", "\"2026-02-30\"", "yyyy-mm-dd"),
        ("\"id\": 2", "\"id\": 1", "listed twice"),
        ("\"id\": 2", "\"id\": 0", "ids run from 1"),
        ("\"250000.00\"", "\"250000.001\"", "amount in EUR"),
        ("\"250000.00\"", "\"-5.00\"", "amount in EUR"),
        (
            "\"units\": 500",
            "\"units\": 500, \"credit\": 1",
            "means nothing here",
        ),
        ("\"cell\": 9", "\"cell\": 0", "run from 1"),
        ("\"units\": 500", "\"units\": 500, \"units\": 5", "twice"),
        ("\"cell\": 9", "\"cell\": 9, \"cell\": 8", "twice"),
        (
            "\"250000.00\"",
            "\"1701411834604692317316873037158841057.00\"",
            "more than the books can count",
        ),
    ] {
        assert!(good.contains(from), "{from}");
        let venue = dir.join("venue.json");
        std::fs::write(&venue, good.replacen(from, to, 1)).unwrap();
        let journal = dir.join("journal");
        let (ok, _, beside) = market(venue.to_str().unwrap(), &journal, &example());
        assert!(!ok, "{to}");
        assert!(beside.contains(says), "{to}: {beside}");
        assert!(!journal.exists(), "{to}");
    }
}

#[test]
fn a_venue_where_nobody_brings_anything_is_not_opened() {
    let dir = room("empty");
    let venue = std::fs::read_to_string(VENUE).unwrap();
    let venue = venue
        .replace("\"250000.00\"", "\"0.00\"")
        .replace("\"40000.00\"", "\"0.00\"")
        .replace("\"units\": 500", "\"units\": 0");
    let file = dir.join("venue.json");
    std::fs::write(&file, venue).unwrap();
    let journal = dir.join("journal");
    let (ok, _, beside) = market(file.to_str().unwrap(), &journal, "");
    assert!(!ok);
    assert!(beside.contains("nobody brings anything"), "{beside}");
    assert!(!journal.exists());
}

#[test]
fn nothing_is_dated_before_the_venue_opened() {
    let dir = room("dated");
    let journal = dir.join("journal");
    let orders = journal.with_extension("orders");
    std::fs::write(&orders, example()).unwrap();
    let run = |date: &str| {
        Process::new(env!("CARGO_BIN_EXE_laicai"))
            .args(["market", "--venue", VENUE, "--date", date, "--journal"])
            .arg(&journal)
            .arg("--orders")
            .arg(&orders)
            .output()
            .unwrap()
    };
    let early = run("2026-01-04");
    assert!(!early.status.success());
    let said = String::from_utf8_lossy(&early.stderr).into_owned();
    assert!(said.contains("before the venue opened"), "{said}");
    assert!(!journal.exists());
    assert!(run("2026-01-05").status.success());
}

/// Three venues of the example's traders, in instruments 7, 8 and 9.
fn three(dir: &Path) -> Vec<PathBuf> {
    let example = std::fs::read_to_string(VENUE).unwrap();
    let venue = |instrument: u32| {
        let file = dir.join(format!("venue-{instrument}.json"));
        let said = format!("\"instrument\": {instrument}");
        std::fs::write(&file, example.replace("\"instrument\": 7", &said)).unwrap();
        file
    };
    [7, 8, 9].map(venue).to_vec()
}

/// The example's orders for an instrument, each line saying which.
fn orders_for(instrument: u32) -> Vec<String> {
    let said = format!("{{\"instrument\": {instrument}, ");
    let lines = example();
    lines.lines().map(|l| l.replacen('{', &said, 1)).collect()
}

/// `laicai market` over several venues, each with a journal in `dir`.
fn floor(dir: &Path, venues: &[PathBuf], more: &[&str]) -> Process {
    std::fs::create_dir_all(dir).unwrap();
    let mut run = Process::new(env!("CARGO_BIN_EXE_laicai"));
    run.arg("market").args(more);
    for (at, venue) in venues.iter().enumerate() {
        run.arg("--venue").arg(venue);
        run.arg("--journal").arg(dir.join(format!("journal-{at}")));
    }
    run
}

fn journals(dir: &Path) -> Vec<(Vec<Command>, Position)> {
    let journal = |at| written(&dir.join(format!("journal-{at}"))).0;
    (0..3).map(journal).collect()
}

#[test]
fn several_instruments_on_any_number_of_threads_are_each_the_market_they_are_alone() {
    let dir = room("floor");
    let venues = three(&dir);
    // Eight is busy: its orders come three times, under keys it has seen.
    let mut lines = Vec::new();
    for ((seven, eight), nine) in orders_for(7).iter().zip(orders_for(8)).zip(orders_for(9)) {
        lines.extend([eight.clone(), seven.clone(), eight.clone(), nine, eight]);
    }
    let orders = dir.join("orders");
    std::fs::write(&orders, lines.join("\n")).unwrap();

    let run = |room: &str, writers: &str| {
        let ran = floor(&dir.join(room), &venues, &["--book", "--writers", writers])
            .arg("--orders")
            .arg(&orders)
            .output()
            .unwrap();
        let beside = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert!(ran.status.success(), "{beside}");
        String::from_utf8(ran.stdout).unwrap()
    };
    let answers = run("one", "1");
    assert_eq!(answers, run("four", "4"));
    assert_eq!(journals(&dir.join("one")), journals(&dir.join("four")));

    // And each is what its own orders make of its venue by itself, down to
    // the state of the book.
    let answers: Vec<Value> = answers
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let (answers, books) = answers.split_at(lines.len());
    for (at, venue) in venues.iter().enumerate() {
        let wanted = format!("\"instrument\": {}", at + 7);
        let is_its = |line: &&String| line.contains(&wanted);
        let its: Vec<&str> = lines.iter().filter(is_its).map(String::as_str).collect();
        let journal = dir.join(format!("alone-{at}"));
        let (ok, alone, beside) = market(venue.to_str().unwrap(), &journal, &its.join("\n"));
        assert!(ok, "{beside}");
        let pairs = lines.iter().zip(answers);
        let together = pairs.filter(|(line, _)| is_its(line)).map(|(_, a)| a);
        assert!(together.chain([&books[at]]).eq(&alone), "{wanted}");
        assert_eq!(written(&journal).0, journals(&dir.join("four"))[at]);
    }

    // Started again, every venue has its own orders waiting.
    let again = floor(&dir.join("four"), &venues, &["--book"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let again = String::from_utf8(again.stdout).unwrap();
    let again: Vec<Value> = again
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(again, books);
}

#[test]
fn an_order_is_answered_without_waiting_for_the_next() {
    let dir = room("asked");
    let venues = three(&dir);
    let mut child = floor(&dir, &venues, &["--writers", "4"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    let mut from = BufReader::new(child.stdout.take().unwrap()).lines();
    for line in [&orders_for(9)[0], &orders_for(7)[0], &orders_for(9)[1]] {
        writeln!(to, "{line}").unwrap();
        let answer = from.next().unwrap().unwrap();
        assert!(answer.contains("\"resting\""), "{answer}");
    }
    drop(to);
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_bad_line_stops_every_desk_there_and_nothing_after_it_runs() {
    let dir = room("floor-bad");
    let venues = three(&dir);
    let (seven, eight) = (orders_for(7), orders_for(8));
    let unsaid = example().lines().next().unwrap().to_owned();
    for (at, bad) in [unsaid, orders_for(6)[0].clone(), "sell 5".into()]
        .iter()
        .enumerate()
    {
        let dir = dir.join(at.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let orders = dir.join("orders");
        let lines = [&seven[0], &eight[0], bad, &seven[1], &eight[1]];
        std::fs::write(&orders, lines.map(String::as_str).join("\n")).unwrap();
        let ran = floor(&dir, &venues, &[])
            .arg("--orders")
            .arg(&orders)
            .output()
            .unwrap();
        assert!(!ran.status.success(), "{bad}");
        let beside = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert!(beside.contains("line 3"), "{bad}: {beside}");
        assert_eq!(String::from_utf8(ran.stdout).unwrap().lines().count(), 2);
        // The second offers were never made.
        let shown = floor(&dir, &venues, &["--book"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        for (line, waiting) in String::from_utf8(shown.stdout)
            .unwrap()
            .lines()
            .zip([1, 1, 0])
        {
            let book: Value = serde_json::from_str(line).unwrap();
            assert_eq!(book["asks"].as_array().unwrap().len(), waiting, "{bad}");
        }
    }
}

#[test]
fn venues_that_could_be_taken_for_each_other_are_not_opened_together() {
    let dir = room("floor-same");
    let venues = three(&dir);
    let said = |run: &mut Process| {
        let ran = run.stdin(Stdio::null()).output().unwrap();
        assert!(!ran.status.success());
        String::from_utf8_lossy(&ran.stderr).into_owned()
    };
    // One instrument twice, before any journal is made.
    let twice = [venues[0].clone(), venues[1].clone(), venues[0].clone()];
    let beside = said(&mut floor(&dir, &twice, &[]));
    assert!(beside.contains("has a venue already"), "{beside}");
    assert!(!dir.join("journal-0").exists());
    // A venue without a journal.
    let beside = said(
        floor(&dir, &venues[..1], &[])
            .arg("--venue")
            .arg(&venues[1]),
    );
    assert!(beside.contains("2 venues and 1 journals"), "{beside}");
    assert!(!dir.join("journal-0").exists());
    let beside = said(&mut floor(&dir, &venues, &["--writers", "0"]));
    assert!(beside.contains("--writers"), "{beside}");
    let beside = said(floor(&dir, &venues[..1], &[]).arg("--venue"));
    assert!(beside.contains("--venue wants a value"), "{beside}");
    // One that cannot be opened, after one that can.
    let rich = std::fs::read_to_string(&venues[1]).unwrap();
    let rich = rich.replacen("250000.00", "1701411834604692317316873037158841057.00", 1);
    let too_rich = dir.join("rich.json");
    std::fs::write(&too_rich, rich).unwrap();
    let beside = said(&mut floor(&dir, &[venues[0].clone(), too_rich], &[]));
    assert!(beside.contains("rich.json") && beside.contains("more than the books can count"));
    assert!(!dir.join("journal-0").exists());
    // One journal for two venues, under two names.
    std::os::unix::fs::symlink(dir.join("journal-0"), dir.join("journal-1")).unwrap();
    let beside = said(&mut floor(&dir, &venues[..2], &[]));
    assert!(
        beside.contains("not opened with this venue file"),
        "{beside}"
    );
}

#[test]
fn a_journal_that_fails_ends_the_run_and_takes_no_answer_from_the_others() {
    // Offers that all wait: nine of ten for venue 7, the rest for venue 8.
    // No file may grow past where venue 7's journal soon has to.
    let dir = room("full");
    let venues = three(&dir);
    let offer = |key: usize| {
        let instrument = if key.is_multiple_of(10) { 8 } else { 7 };
        format!(
            r#"{{"instrument": {instrument}, "place": {{"trader": 1, "key": {key}, "side": "buy", "price": "0.01", "quantity": 1}}}}"#
        )
    };
    let orders = dir.join("orders");
    let lines: Vec<String> = (1..=40_000).map(offer).collect();
    std::fs::write(&orders, lines.join("\n")).unwrap();
    let limited = |run: &Process| {
        let mut shell = Process::new("bash");
        shell
            .args(["-c", "trap '' XFSZ; ulimit -f 4100; exec \"$0\" \"$@\""])
            .arg(run.get_program())
            .args(run.get_args())
            .arg("--orders")
            .arg(&orders);
        let ran = shell.output().unwrap();
        assert!(!ran.status.success());
        let beside = String::from_utf8_lossy(&ran.stderr).into_owned();
        let answers = String::from_utf8(ran.stdout).unwrap();
        let answers = answers.lines().map(|l| serde_json::from_str(l).unwrap());
        (answers.collect::<Vec<Value>>(), beside)
    };
    let unanswered = |a: &Value| a.get("unanswered").is_some();
    let (answers, beside) = limited(&floor(&dir, &venues[..2], &["--writers", "2"]));
    let first = answers.iter().position(unanswered).unwrap();
    assert!(
        beside.contains(&format!("line {}: ", first + 1)),
        "{beside}"
    );
    // Venue 7 did nothing after its journal failed, and venue 8 answered
    // for every order in its book.
    let (mut seven, mut eight) = (0, 0);
    for (at, answer) in answers.iter().enumerate() {
        let of_eight = (at + 1).is_multiple_of(10);
        assert_eq!(unanswered(answer), at >= first && !of_eight, "{answer}");
        if !unanswered(answer) {
            *(if of_eight { &mut eight } else { &mut seven }) += 1;
        }
    }
    assert!(answers[first..].iter().any(|a| !unanswered(a)));
    let shown = floor(&dir, &venues[..2], &["--book"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let shown = String::from_utf8(shown.stdout).unwrap();
    let waiting: Vec<usize> = shown
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["bids"]
                .as_array()
                .unwrap()
                .len()
        })
        .collect();
    assert_eq!(waiting[1], eight);
    // The flush the journal failed on may have reached it whole or not at
    // all. No flush is of more than 256, and what the flushes before it in
    // the round took has its answers.
    assert!((seven..=seven + 256).contains(&waiting[0]), "{waiting:?}");

    // One venue by itself: from the flush that failed on, nothing in the
    // round is answered, and no round follows. Cancels of what is not there
    // write nothing. With 1,200 of them the flush that fails is not the first
    // of its round, and what the one before it did stays answered.
    let of_seven = |line: &&String| line.contains(r#""instrument": 7"#);
    let lines: Vec<&str> = lines.iter().filter(of_seven).map(String::as_str).collect();
    let nothing = r#"{"cancel": {"trader": 1, "order": 7}}"#;
    for idle in [0, 1_200] {
        let dir = room(&format!("full-{idle}"));
        let idly = [vec![nothing; idle], lines.clone()].concat();
        std::fs::write(&orders, idly.join("\n")).unwrap();
        let (answers, _) = limited(&floor(&dir, &venues[..1], &[]));
        let first = answers.iter().position(unanswered).unwrap();
        assert!(answers[first..].iter().all(unanswered));
        assert!(answers.len() - first <= 1_024, "{first}, {}", answers.len());
        let shown = floor(&dir, &venues[..1], &["--book"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let shown: Value = serde_json::from_slice(&shown.stdout).unwrap();
        let waiting = idle + shown["bids"].as_array().unwrap().len();
        assert!(
            (first..=first + 256).contains(&waiting),
            "{waiting}, {first}"
        );
    }
}

/// Each of these opening commands would be taken by a book. The journal has a
/// longest one, and half an opening in it would be a venue nobody can open.
#[test]
fn a_venue_with_too_many_traders_leaves_no_journal() {
    let dir = room("crowd");
    let crowd: Vec<String> = (1..=40_000)
        .map(|id| format!(r#"{{"id":{id},"name":"T{id}","cash":"1.00","units":1}}"#))
        .collect();
    let mut venue: Value = serde_json::from_str(&std::fs::read_to_string(VENUE).unwrap()).unwrap();
    venue["traders"] = serde_json::from_str(&format!("[{}]", crowd.join(","))).unwrap();
    let file = dir.join("venue.json");
    std::fs::write(&file, venue.to_string()).unwrap();
    let journal = dir.join("journal");
    let (ok, _, beside) = market(file.to_str().unwrap(), &journal, "");
    assert!(!ok && beside.contains("too many traders"), "{beside}");
    assert!(!journal.exists());
}
