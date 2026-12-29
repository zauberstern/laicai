//! `laicai lag` through the binary, on tapes written by hand.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn laicai(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap()
}

fn file(name: &str, text: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lag-{name}"));
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

/// A day of forty rounds, one move up in each. The quotes answer after
/// 200 ms, and UP wins in `wins` rounds of every ten.
fn day(date: u32, wins: u64) -> String {
    day_of(date, wins, 10_000, 10_000)
}

/// The same, with so much offered in the rounds UP wins and in the others.
fn day_of(date: u32, wins: u64, won: u64, lost: u64) -> String {
    let mut text = format!("laicai lag tape 1\nday,{date}\n");
    for round in 1..=40_u64 {
        let moved = round * 300_000 + 100_000;
        let up = round % 10 < wins;
        let size = if up { won } else { lost };
        write!(
            text,
            "q,{},{},480,500,{size},{size}\nb,{},99999,100001\nb,{},99999,100001\nb,{moved},100059,100061\n\
             q,{},{},580,600,10000,10000\ne,{round},{}\n",
            moved - 990,
            moved - 1_000,
            moved - 9_000,
            moved - 1_500,
            moved + 210,
            moved + 200,
            u8::from(up),
        )
        .unwrap();
    }
    text
}

fn ask(tapes: &[String], more: &[&str]) -> (String, Vec<Value>) {
    let mut args = vec!["lag"];
    for tape in tapes {
        args.extend(["--tape", tape]);
    }
    args.extend(more);
    let words = laicai(&args);
    assert!(words.status.success(), "{words:?}");
    args.push("--json");
    let json = laicai(&args).stdout;
    let lines = std::str::from_utf8(&json).unwrap().lines();
    (
        String::from_utf8(words.stdout).unwrap(),
        lines.map(|l| serde_json::from_str(l).unwrap()).collect(),
    )
}

#[test]
fn a_window_is_caught_by_who_is_in_time_and_by_nobody_else() {
    let tapes: Vec<String> = (1..=8)
        .map(|n| file(&format!("caught-{n}"), &day(20_260_300 + n, 7)))
        .collect();
    let (words, json) = ask(&tapes, &["--after", "150,347"]);
    assert!(
        words.contains("320 moves of the faster market, 320 answered within 2000 ms"),
        "{words}"
    );
    assert!(
        words.contains("half of the answers came within 200 ms"),
        "{words}"
    );
    assert!(
        words.ends_with("caught on these days, if matched after 150 ms\n"),
        "{words}"
    );
    // 28 of 40 won at 48.25 dollars and 12 lost at 51.75, eight days over.
    assert_eq!(
        json[1]["made_hundred_thousandths"],
        (8_i64 * (28 * 4_825_000 - 12 * 5_175_000)).to_string()
    );
    assert_eq!(
        (&json[1]["bought"], &json[3]["bought"]),
        (&320.into(), &0.into())
    );
}

#[test]
fn matches_that_come_back_can_undo_a_window() {
    let tapes: Vec<String> = (1..=8)
        .map(|n| file(&format!("ghost-{n}"), &day(20_260_300 + n, 7)))
        .collect();
    let (words, json) = ask(&tapes, &["--after", "150", "--reverts", "600000"]);
    assert_eq!(json[1]["came_back"], 134);
    assert!(words.contains("\nnot caught:"), "{words}");
}

#[test]
fn a_tape_with_a_mistake_in_it_is_refused_where_it_stands() {
    let good = day(20_260_301, 7);
    let refused = |name: &str, text: &str, says: &str| {
        let out = laicai(&["lag", "--tape", &file(name, text)]);
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(
            !out.status.success() && said.contains(says) && out.stdout.is_empty(),
            "{name}: {said}"
        );
    };
    refused("other", "something else\n", "the first line has to be");
    refused(
        "dateless",
        "laicai lag tape 1\nq,1,1,1,1,1,1\n",
        "line 2 has to be the day",
    );
    refused("cut", good.trim_end(), "line 242: cut short");
    refused(
        "float",
        &good.replacen(",480,", ",0.48,", 1),
        "line 3: not something",
    );
    refused(
        "more",
        &good.replacen(",480,", ",480,480,", 1),
        "line 3: not something",
    );
    refused(
        "price",
        &good.replacen(",480,", ",1480,", 1),
        "has a price that is none",
    );
    let out = laicai(&["lag"]);
    assert!(!out.status.success(), "no tape is no day");
}

#[test]
fn a_gain_a_share_that_lost_money_is_not_caught() {
    // Six rounds of ten are won with a hundredth of a share, four lost with
    // a hundred shares: ahead for each share, and behind in the book.
    let tapes: Vec<String> = (1..=8)
        .map(|n| file(&format!("small-{n}"), &day_of(20_260_300 + n, 6, 1, 10_000)))
        .collect();
    let (words, json) = ask(&tapes, &["--after", "150"]);
    assert!(
        json[1]["made_hundred_thousandths"]
            .as_str()
            .unwrap()
            .starts_with('-')
    );
    assert!(words.contains("\nnot caught:"), "{words}");
}

#[test]
fn a_day_counts_once_and_every_delay_asked_about_is_paid_for() {
    let tape = file("once", &day(20_260_301, 7));
    let twice = laicai(&["lag", "--tape", &tape, "--tape", &tape]);
    let said = String::from_utf8(twice.stderr).unwrap();
    assert!(
        !twice.status.success() && said.contains("day 20260301 was already given"),
        "{said}"
    );
    // Eight days all up are luck once in 256: enough for two delays, and
    // not for three.
    let tapes: Vec<String> = (1..=8)
        .map(|n| file(&format!("paid-{n}"), &day(20_260_300 + n, 7)))
        .collect();
    assert!(
        ask(&tapes, &["--after", "150,151"])
            .0
            .contains("\ncaught on these days")
    );
    assert!(
        ask(&tapes, &["--after", "150,151,152"])
            .0
            .contains("\nnot caught:")
    );
}
