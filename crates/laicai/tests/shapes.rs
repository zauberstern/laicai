//! `laicai shapes`, run as somebody with a file of payments runs it.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

fn shapes(args: &[&str], file: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_laicai"))
        .arg("shapes")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It may stop at a bad line before it has read the rest.
    let _ = child.stdin.take().unwrap().write_all(file.as_bytes());
    child.wait_with_output().unwrap()
}

fn rows(out: &Output) -> Vec<Value> {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const ROUND: &str = "time,from,to,currency,amount
10,A,B,EUR,900
20,B,C,EUR,900
30,C,A,EUR,900
40,D,A,EUR,900
";

#[test]
fn a_payment_that_closes_a_loop_is_printed_with_the_lines_that_make_it() {
    let row = json!({
        "line": 4, "loops": { "3": 1 }, "spreads": 0, "whole": true,
        "shapes": [{ "shape": "loop", "lines": [2, 3] }],
    });
    assert_eq!(rows(&shapes(&[], ROUND)), [row]);
    // Twenty seconds back from the third payment the first still counts.
    assert_eq!(rows(&shapes(&["--within", "20"], ROUND)).len(), 1);
    assert_eq!(rows(&shapes(&["--within", "19"], ROUND)).len(), 0);
    assert_eq!(rows(&shapes(&["--longest-loop", "2"], ROUND)).len(), 0);
}

#[test]
fn figures_are_printed_for_every_payment() {
    let out = shapes(&["--figures"], ROUND);
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split(',').collect()).collect();
    assert_eq!(lines.len(), 5);
    assert!(lines.iter().all(|l| l.len() == lines[0].len()));
    let of = |line: usize, name: &str| {
        let column = lines[0].iter().position(|n| *n == name).unwrap();
        lines[line][column]
    };
    assert_eq!((of(3, "line"), of(3, "loops_3")), ("4", "1"));
    assert_eq!((of(4, "payee_received"), of(4, "payee_paid")), ("1", "1"));
    assert_eq!(
        (of(4, "payee_paid_total"), of(4, "payee_paid_last_ago")),
        ("900", "30")
    );
    assert_eq!(
        (of(4, "payer_paid"), of(4, "payer_paid_last_ago")),
        ("0", "")
    );
    assert_eq!(of(4, "last_paid_ago"), "");
}

#[test]
fn a_line_that_cannot_be_read_is_named_and_nothing_after_it_is_answered() {
    for (file, why) in [
        ("from,to\n", "the first line has to be"),
        (
            "time,from,to,currency,amount\n10,A,B,EUR,1\n9,B,A,EUR,1\n",
            "line 3",
        ),
        ("time,from,to,currency,amount\n10,A,B,EUR,1.5\n", "line 2"),
    ] {
        let out = shapes(&[], file);
        assert!(!out.status.success());
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_line_in_another_encoding_is_named() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_laicai"))
        .arg("shapes")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let file = b"time,from,to,currency,amount\n10,A,B,EUR,1\n11,M\xfcller,B,EUR,1\n";
    let _ = child.stdin.take().unwrap().write_all(file);
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 3: not UTF-8"));
}

#[test]
fn a_line_without_end_is_not_read_to_its_end() {
    let file = format!(
        "time,from,to,currency,amount\n10,A,B,EUR,1\n{}",
        "9".repeat(5_000)
    );
    let out = shapes(&[], &file);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(said.contains("line 3: too long"), "{said}");
    // The last line needs no end of its own.
    assert_eq!(rows(&shapes(&[], ROUND.trim_end())).len(), 1);
}

#[test]
fn rules_that_make_no_sense_are_refused() {
    for args in [
        &["--longest-loop", "1"][..],
        &["--longest-loop", "9"],
        &["--within", "10", "--spread-within", "11"],
    ] {
        let out = shapes(args, ROUND);
        assert!(!out.status.success(), "{args:?}");
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(said.contains(args[args.len() - 2]), "{said}");
    }
    assert!(shapes(&["--longest-loop", "8"], ROUND).status.success());
}

#[test]
fn only_as_many_payments_as_asked_are_timed() {
    for (asked, lines) in [("0", 0), ("3", 3), ("9", 4)] {
        let out = shapes(&["--timed", asked], ROUND);
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.lines().count(), lines);
        let row = |l: &str| {
            l.strip_suffix(" 1")
                .is_some_and(|n| n.parse::<u64>().is_ok())
        };
        assert!(text.lines().all(row), "{text}");
    }
}
