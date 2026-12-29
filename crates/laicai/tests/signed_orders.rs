//! `laicai pay` where every order is signed by who gives it, and
//! `laicai sign-orders`, which signs them.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use ed25519_dalek::{Signer, SigningKey};
use laicai_core::{Domain, hex};
use serde_json::{Value, json};

const HOUSE: &str = include_str!("../../../examples/house-signed.json");
const SIGNED: &str = include_str!("../../../examples/house-signed-orders.jsonl");
const UNSIGNED: &str = include_str!("../../../examples/house-orders.jsonl");

/// A house of a test's own, in an empty directory.
struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Room {
        let dir = std::env::temp_dir().join(format!("laicai-signed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("house"), HOUSE).unwrap();
        Room(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }

    /// Runs orders through the house: what it answered, and what it said
    /// beside that if it stopped.
    fn pay(&self, orders: &str, more: &[&str]) -> (Vec<Value>, Result<(), String>) {
        let (house, journal, file) = (self.path("house"), self.path("journal"), self.path("file"));
        std::fs::write(&file, orders).unwrap();
        let args = [
            "pay",
            "--house",
            &house,
            "--journal",
            &journal,
            "--orders",
            &file,
        ];
        let (ok, out, beside) = laicai(&[&args, more].concat());
        let answers = out.lines().map(|l| serde_json::from_str(l).unwrap());
        (answers.collect(), if ok { Ok(()) } else { Err(beside) })
    }

    fn all_done(&self, orders: &str) -> Vec<Value> {
        let (answers, stopped) = self.pay(orders, &[]);
        assert_eq!(stopped, Ok(()));
        answers
    }

    /// What everybody has, waits for and has said, without the digest of
    /// how it came to be.
    fn shown(&self) -> Value {
        let (mut answers, stopped) = self.pay("", &["--show"]);
        assert_eq!(stopped, Ok(()));
        let mut shown = answers.pop().unwrap();
        shown.as_object_mut().unwrap().remove("state");
        shown
    }

    /// Everything that was written, without the room kept free behind it.
    fn journal(&self) -> Vec<u8> {
        let mut bytes = std::fs::read(self.path("journal")).unwrap();
        let end = bytes.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
        bytes.truncate(end);
        bytes
    }
}

fn laicai(args: &[&str]) -> (bool, String, String) {
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (ran.status.success(), text(ran.stdout), text(ran.stderr))
}

/// The key the demo gives `by`, where nought is the house.
fn key(by: u32) -> SigningKey {
    let mut seed = [0x55; 32];
    seed[..4].copy_from_slice(&by.to_le_bytes());
    SigningKey::from_bytes(&seed)
}

/// Signs whatever it is told to, as a dishonest signer would, for the house
/// in `cell` whose key is `house`'s.
fn forge_for(cell: u32, house: u32, by: u32, with: u32, number: u64, order: &str) -> String {
    forge_on(20_261_223, cell, house, by, with, number, order)
}

/// The same for a house that opened on another day.
fn forge_on(
    opened: u32,
    cell: u32,
    house: u32,
    by: u32,
    with: u32,
    number: u64,
    order: &str,
) -> String {
    let message = Domain::SignedOrder.hash_parts(&[
        &cell.to_le_bytes(),
        &opened.to_le_bytes(),
        key(house).verifying_key().as_bytes(),
        &by.to_le_bytes(),
        &number.to_le_bytes(),
        order.as_bytes(),
    ]);
    let who = if by == 0 { json!("house") } else { json!(by) };
    let signature = hex::encode(&key(with).sign(&message.0).to_bytes());
    json!({ "by": who, "number": number, "order": order, "signature": signature }).to_string()
}

/// An order that `by` signed for the house of the example.
fn signed(by: u32, number: u64, order: &str) -> String {
    forge_for(7, 0, by, by, number, order)
}

fn refused(answer: &Value) -> &str {
    answer["refused"].as_str().unwrap_or_default()
}

fn pay(party: u32, key: u64, to: u32, amount: &str) -> String {
    json!({ "pay": { "party": party, "key": key, "to": to, "asset": "EUR", "amount": amount } })
        .to_string()
}

fn bring(party: u32, key: u64, amount: &str) -> String {
    json!({ "bring": { "party": party, "key": key, "asset": "EUR", "amount": amount } }).to_string()
}

#[test]
fn a_signed_day_goes_like_the_same_day_unsigned_and_only_once() {
    let room = Room::new("day");
    let answers = room.all_done(SIGNED);
    let plain = Room::new("day-plain");
    std::fs::write(
        plain.path("house"),
        include_str!("../../../examples/house.json"),
    )
    .unwrap();
    assert_eq!(answers, plain.all_done(UNSIGNED));

    // Line by line and in any sequence: it was all heard.
    let before = room.journal();
    for line in SIGNED.lines().rev() {
        let answer = room.all_done(line).remove(0);
        // What everybody has to bring may be asked again: it does nothing.
        let asks = line.contains("needs");
        assert!(asks || answer["again"] == true, "{answer}");
    }
    assert!(room.journal() == before);
    let heard = json!({ "house": 11, "1": 4, "2": 2, "3": 4, "4": 1 });
    assert_eq!(room.shown()["heard"], heard);
}

#[test]
fn an_order_that_is_not_as_it_was_signed_does_nothing() {
    let room = Room::new("changed");
    room.all_done(&signed(0, 1, &bring(1, 1, "500.00")));
    let (before, whole) = (room.journal(), signed(1, 1, &pay(1, 1, 2, "100.00")));
    let mut lines = Vec::new();
    let mut with = |field: &str, value: Value| {
        let mut line: Value = serde_json::from_str(&whole).unwrap();
        line[field] = value;
        lines.push(line.to_string());
    };
    with("by", json!(2));
    with("by", json!("house"));
    with("by", json!(9));
    with("by", json!("Alpenbank"));
    with("number", json!(2));
    with("order", json!(pay(1, 1, 2, "100.01")));
    with("order", json!(pay(1, 1, 3, "100.00")));
    // It reads the same, and it is not what was signed.
    with(
        "order",
        json!(format!("{} ", pay(1, 1, 2, "100.00")).as_str()),
    );
    with("signature", json!("00".repeat(64)));
    with("signature", json!("not hex"));
    with("signature", json!("ab"));
    // Signed, and for another house, or by another one's key.
    let order = pay(1, 1, 2, "100.00");
    lines.push(forge_for(8, 0, 1, 1, 1, &order));
    lines.push(forge_for(7, 3, 1, 1, 1, &order));
    lines.push(forge_for(7, 0, 1, 2, 1, &order));
    lines.push(forge_on(20_261_222, 7, 0, 1, 1, 1, &order));
    let count = lines.len();
    let answers = room.all_done(&lines.join("\n"));
    assert_eq!(answers.len(), count);
    for (line, answer) in lines.iter().zip(&answers) {
        assert!(!refused(answer).is_empty(), "{line}: {answer}");
    }
    assert!(room.journal() == before, "a forged order left a trace");
    // And the honest one is as good as ever.
    assert_eq!(room.all_done(&whole)[0]["standing"], "settled");
}

#[test]
fn nobody_gives_an_order_that_is_anothers_to_give() {
    let room = Room::new("whose");
    room.all_done(&signed(0, 1, &bring(1, 1, "500.00")));
    let before = room.journal();
    let sum = r#""asset": "EUR", "amount": "1.00""#;
    let of_one = [
        pay(1, 1, 2, "1.00"),
        format!(r#"{{"take": {{"party": 1, "key": 2, {sum}}}}}"#),
        r#"{"cancel": {"party": 1, "key": 1}}"#.into(),
        r#"{"change": {"party": 1, "key": 1, "priority": 1}}"#.into(),
        format!(r#"{{"keep": {{"party": 1, {sum}}}}}"#),
        format!(r#"{{"limit": {{"party": 1, {sum}}}}}"#),
    ];
    let of_the_house = [
        r#"{"time": "2026-12-23 12:00"}"#.into(),
        bring(2, 3, "1000000.00"),
        r#"{"suspend": {"party": 1}}"#.into(),
        r#"{"readmit": {"party": 1}}"#.into(),
        r#"{"needs": true}"#.into(),
        r#"{"close": true}"#.into(),
    ];
    let mut lines = String::new();
    for order in &of_one {
        // Not another party, and not the house either.
        let _ = writeln!(lines, "{}", signed(2, 1, order));
        let _ = writeln!(lines, "{}", signed(0, 2, order));
    }
    for order in &of_the_house {
        let _ = writeln!(lines, "{}", signed(2, 1, order));
    }
    let answers = room.all_done(&lines);
    assert_eq!(answers.len(), 18);
    for answer in &answers {
        assert!(refused(answer).contains("to say, and"), "{answer}");
    }
    assert!(room.journal() == before);
}

#[test]
fn a_signed_order_that_was_refused_is_not_done_by_whoever_kept_it() {
    let room = Room::new("kept");
    let take = r#"{"take": {"party": 1, "key": 9, "asset": "EUR", "amount": "50.00"}}"#;
    let take = signed(1, 1, take);
    assert!(refused(&room.all_done(&take)[0]).contains("does not have that much"));
    room.all_done(&signed(0, 1, &bring(1, 1, "500.00")));
    // Now there is the money for it. Party 1 did not ask again.
    let before = room.journal();
    assert_eq!(room.all_done(&take)[0]["again"], true);
    assert!(room.journal() == before);
    // A lower number than the last does not come back either.
    room.all_done(&signed(1, 7, &pay(1, 1, 2, "1.00")));
    let late = room.all_done(&signed(1, 6, &pay(1, 2, 2, "1.00")));
    assert_eq!(late[0]["heard"], 7);
    assert!(room.shown().to_string().contains(r#""has":"499.00""#));
}

#[test]
fn a_signed_order_that_is_in_a_file_twice_is_done_once() {
    let room = Room::new("twice");
    let line = signed(0, 1, &bring(1, 1, "500.00"));
    let answers = room.all_done(&format!("{line}\n{line}\n"));
    assert_eq!(answers[0]["brought"], json!([1, 1]));
    assert_eq!(answers[1]["again"], true);
    assert!(room.shown().to_string().contains(r#""has":"500.00""#));
}

#[test]
fn a_signed_order_that_was_refused_for_an_old_key_is_done_when_its_file_comes_again() {
    let room = Room::new("new-key");
    let file = [
        signed(0, 1, r#"{"time": "2026-12-23 09:00"}"#),
        signed(0, 2, &bring(4, 1, "100.00")),
        // Party 4 signs with a key that the house file does not have yet.
        forge_for(7, 0, 4, 40, 1, &pay(4, 1, 1, "30.00")),
        signed(0, 3, r#"{"time": "2026-12-23 10:00"}"#),
    ]
    .join("\n");
    let answers = room.all_done(&file);
    assert!(refused(&answers[2]).contains("not signed by party 4"));
    let mut house: Value = serde_json::from_str(HOUSE).unwrap();
    house["parties"][3]["key"] = json!(hex::encode(key(40).verifying_key().as_bytes()));
    std::fs::write(room.path("house"), house.to_string()).unwrap();
    let answers = room.all_done(&file);
    for done in [0, 1, 3] {
        assert_eq!(answers[done]["again"], true, "{answers:?}");
    }
    assert_eq!(answers[2]["standing"], "settled", "{answers:?}");
}

#[test]
fn an_order_that_broke_off_is_not_lost_to_a_line_that_has_become_good() {
    let room = Room::new("displaced");
    let first = [
        signed(0, 1, r#"{"time": "2026-12-23 09:00"}"#),
        signed(0, 2, &bring(4, 1, "100.00")),
        forge_for(7, 0, 4, 40, 1, &pay(4, 1, 1, "30.00")),
    ]
    .join("\n");
    let whole = format!("{first}\n{}", signed(0, 3, &bring(1, 1, "500.00")));
    room.all_done(&first);
    let before = room.journal().len();
    room.all_done(&whole);
    let journal = room.journal();
    let mut house: Value = serde_json::from_str(HOUSE).unwrap();
    house["parties"][3]["key"] = json!(hex::encode(key(40).verifying_key().as_bytes()));
    std::fs::write(room.path("house"), house.to_string()).unwrap();
    let mut broke_off = 0;
    for (n, cut) in (before..=journal.len()).step_by(13).enumerate() {
        std::fs::write(room.path("journal"), &journal[..cut]).unwrap();
        // Told where to begin, it still finishes that one first.
        let more: &[&str] = if n % 2 == 0 { &[] } else { &["--from", "3"] };
        let (mut answers, stopped) = room.pay(&whole, more);
        assert_eq!(stopped, Ok(()), "cut at {cut}");
        if answers.len() == 5 {
            broke_off += 1;
            let first = answers.remove(0);
            assert_eq!(first, json!({ "brought": [1, 1], "line": 4 }));
            assert_eq!(answers[3]["again"], true, "cut at {cut}: {answers:?}");
        }
        assert_eq!(answers.len(), 4, "cut at {cut}: {answers:?}");
        assert_eq!(answers[2]["standing"], "settled", "cut at {cut}");
        assert_eq!(refused(&answers[3]), "", "cut at {cut}: {answers:?}");
        let shown = room.shown().to_string();
        assert!(shown.contains(r#""has":"530.00""#), "cut at {cut}: {shown}");
    }
    assert!(broke_off > 5, "{broke_off}");
}

#[test]
fn the_answer_to_an_order_that_broke_off_comes_before_a_line_that_stops_the_run() {
    let room = Room::new("told");
    room.all_done(&signed(0, 1, &bring(2, 1, "100.00")));
    let take = r#"{"take": {"party": 2, "key": 2, "asset": "EUR", "amount": "900.00"}}"#;
    let take = signed(2, 1, take);
    room.all_done(&take);
    let journal = room.journal();
    std::fs::write(room.path("journal"), &journal[..journal.len() - 8]).unwrap();
    let (answers, stopped) = room.pay(&format!("no order\n{take}"), &[]);
    assert!(stopped.unwrap_err().contains("line 1"));
    assert_eq!(answers.len(), 1);
    assert!(refused(&answers[0]).contains("does not have that much"));
    assert_eq!(answers[0]["line"], 2);
}

#[test]
fn no_number_is_so_high_that_its_signer_can_give_no_other_order() {
    let room = Room::new("highest");
    room.all_done(&signed(0, 1, &bring(1, 1, "500.00")));
    let before = room.journal();
    let order = |number| signed(1, number, &pay(1, 1, 2, "1.00"));
    let furthest = 10_000_000_000_000;
    for number in [u64::MAX, furthest + 1] {
        let answer = room.all_done(&order(number)).remove(0);
        assert!(refused(&answer).contains("above 0, the last"), "{answer}");
    }
    assert!(room.journal() == before);
    assert_eq!(room.all_done(&order(furthest))[0]["standing"], "settled");
    let next = signed(1, furthest * 2, &pay(1, 2, 2, "1.00"));
    assert_eq!(room.all_done(&next)[0]["standing"], "settled");
}

#[test]
fn a_signed_order_nobody_can_read_does_not_stop_the_day() {
    let room = Room::new("unread");
    let lines = [
        signed(1, 1, "this is no order"),
        signed(1, 2, &pay(1, 1, 99, "1.00")),
        signed(1, 3, &pay(1, 1, 2, "-1.00")),
        signed(0, 1, &bring(1, 1, "500.00")),
    ];
    let answers = room.all_done(&lines.join("\n"));
    assert!(answers[..3].iter().all(|a| !refused(a).is_empty()));
    assert_eq!(answers[3]["brought"], json!([1, 1]));
}

#[test]
fn a_house_has_a_key_for_everybody_or_for_nobody() {
    let whole = Room::new("keys");
    // An unsigned line stops the run: this is not the file it should be.
    let (answers, stopped) = whole.pay(UNSIGNED, &[]);
    assert_eq!(answers, Vec::<Value>::new());
    assert!(stopped.unwrap_err().contains("orders are signed here"));

    let plain = Room::new("keys-plain");
    let house = include_str!("../../../examples/house.json");
    std::fs::write(plain.path("house"), house).unwrap();
    let stopped = plain.pay(SIGNED, &[]).1.unwrap_err();
    assert!(
        stopped.contains("has no keys to check it with"),
        "{stopped}"
    );

    // An all-zero key is one under which anybody can sign.
    let some = Room::new("keys-some");
    let read: Value = serde_json::from_str(HOUSE).unwrap();
    let (mut without, mut without_house, mut weak) = (read.clone(), read.clone(), read);
    without["parties"][2].as_object_mut().unwrap().remove("key");
    without_house.as_object_mut().unwrap().remove("key");
    weak["parties"][0]["key"] = json!("00".repeat(32));
    for (house, why) in [
        (without, "or nobody has"),
        (without_house, "or nobody has"),
        (weak, "ed25519 public key"),
    ] {
        std::fs::write(some.path("house"), house.to_string()).unwrap();
        let stopped = some.pay(SIGNED, &[]).1.unwrap_err();
        assert!(stopped.contains(why), "{stopped}");
    }
    assert!(!Path::new(&some.path("journal")).exists());
}

#[test]
fn a_signed_day_that_crashed_anywhere_goes_on_with_the_same_file() {
    let whole = Room::new("crash-whole");
    whole.all_done(SIGNED);
    let (journal, shown) = (whole.journal(), whole.shown());
    let broken = Room::new("crash");
    let mut broke_off = 0;
    for cut in (0..journal.len()).step_by(97) {
        std::fs::write(broken.path("journal"), &journal[..cut]).unwrap();
        let answers = broken.all_done(SIGNED);
        // A day that closed, and whose closing nobody heard of, is closed.
        let refusals = answers.iter().map(refused);
        let refusals = refusals.filter(|why| !why.is_empty() && *why != "the day is closed");
        assert_eq!(refusals.count(), 0, "cut at {cut}: {answers:?}");
        assert_eq!(broken.shown(), shown, "cut at {cut}");
        broke_off += 1;
    }
    assert!(broke_off > 50, "{broke_off}");
}

#[test]
fn an_order_that_broke_off_is_done_once_more_and_only_until_another_comes() {
    let room = Room::new("broke");
    let keep = r#"{"keep": {"party": 1, "asset": "EUR", "amount": "80.00"}}"#;
    let (first, keep) = (signed(0, 1, &bring(1, 1, "100.00")), signed(1, 1, keep));
    room.all_done(&first);
    room.all_done(&keep);
    // The run died before it had written down that the order was done.
    let journal = room.journal();
    std::fs::write(room.path("journal"), &journal[..journal.len() - 8]).unwrap();
    let (_, _, beside) = {
        let (house, journal) = (room.path("house"), room.path("journal"));
        laicai(&["pay", "--house", &house, "--journal", &journal, "--show"])
    };
    assert!(
        beside.contains("broke off in order 1 of party 1"),
        "{beside}"
    );
    let broken = room.journal();
    let answers = room.all_done(&keep);
    assert_eq!(answers[0], json!({ "keeps": 1, "line": 1 }));
    assert_eq!(answers[1], json!({ "again": true, "line": 1 }));

    // The same, with an order of somebody else's before it is given again.
    std::fs::write(room.path("journal"), &broken).unwrap();
    room.all_done(&signed(2, 1, &pay(2, 1, 1, "5.00")));
    let again = room.all_done(&keep);
    assert!(refused(&again[0]).contains("is done twice"), "{again:?}");
}

#[test]
fn orders_are_signed_all_or_none_and_only_ones_the_house_would_take() {
    let room = Room::new("sign");
    let (house, orders) = (room.path("house"), room.path("orders"));
    let sign = |text: &str, by: &str, number: &str| {
        std::fs::write(&orders, text).unwrap();
        laicai(&[
            "sign-orders",
            "--house",
            &house,
            "--by",
            by,
            "--number",
            number,
            "--orders",
            &orders,
            "--demo-keys",
        ])
    };
    let two = format!("{}\n\n{}\n", pay(1, 1, 2, "1.00"), pay(1, 2, 2, "2.00"));
    let (ok, out, _) = sign(&two, "1", "41");
    assert!(ok);
    let numbers = out
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["number"].clone());
    assert_eq!(numbers.collect::<Vec<_>>(), [41, 42]);
    assert!(
        room.all_done(&out)
            .iter()
            .all(|a| a["standing"] == "waiting")
    );

    for (text, by, number, why) in [
        (two.as_str(), "2", "1", "line 1: this is for party 1 to say"),
        (two.as_str(), "house", "1", "line 1: this is for party 1"),
        (two.as_str(), "9", "1", "not the key the house file has"),
        (two.as_str(), "0", "1", "--by wants"),
        (two.as_str(), "1", "0", "numbers run from 1"),
        (
            two.as_str(),
            "1",
            "18446744073709551615",
            "no higher number",
        ),
        (&two.replace("2.00", "2.001"), "1", "1", "line 3"),
    ] {
        let (ok, out, beside) = sign(text, by, number);
        assert!(!ok && out.is_empty(), "{out}");
        assert!(beside.contains(why), "{beside}");
    }
}

#[test]
fn a_plan_reads_signed_orders_and_believes_no_others() {
    let room = Room::new("plan");
    let (house, file) = (room.path("house"), room.path("file"));
    std::fs::write(&file, SIGNED).unwrap();
    let args = ["pay", "--house", &house, "--plan", &file];
    let (ok, signed, _) = laicai(&args);
    assert!(ok);
    let plain = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/house.json");
    let orders = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/house-orders.jsonl"
    );
    let (_, unsigned, _) = laicai(&["pay", "--house", plain, "--plan", orders]);
    assert_eq!(signed, unsigned);
    std::fs::write(&file, SIGNED.replace("60000.00", "60000.01")).unwrap();
    let (ok, _, beside) = laicai(&args);
    assert!(!ok);
    assert!(
        beside.contains("line 4: this is not signed by party 1"),
        "{beside}"
    );
}
