//! `laicai replay` through the binary, on tapes written by hand.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn laicai(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap()
}

fn path(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("replay-{name}"));
    let _ = std::fs::remove_file(&path);
    path.to_str().unwrap().to_owned()
}

fn file(name: &str, text: &str) -> String {
    let path = path(name);
    std::fs::write(&path, text).unwrap();
    path
}

const DOLLAR: &str = "1000000000";

/// Short everything in a coin that then stands at `close`, and falls back.
fn squeeze(close: u64) -> String {
    let at = close * 1_000_000_000;
    format!(
        "laicai replay tape 1\nday,20251231\np,7,{DOLLAR},{DOLLAR},{DOLLAR},0\nw,7,-1000000\n\
         day,20260101\np,7,{at},{DOLLAR},{at},0\nday,20260102\np,7,{at},{DOLLAR},{DOLLAR},0\n"
    )
}

#[test]
fn it_says_whether_the_account_lived() {
    let calm = file("calm", &squeeze(1));
    let out = laicai(&["replay", "--tape", &calm, "--fee", "0"]);
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(
        said.ends_with("survived: the margin was there every day\n"),
        "{said}"
    );
    let wild = file("wild", &squeeze(5));
    let out = laicai(&["replay", "--tape", &wild, "--json"]);
    let said = String::from_utf8(out.stdout).unwrap();
    let last: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    assert_eq!(
        (&last["ruined"], &last["ended"]),
        (&20_260_101.into(), &0.into())
    );
    // Of a million: a thousand to sell, four million lost, five thousand to
    // buy back.
    assert_eq!(last["unpaid"], "3006000000000");
    let out = laicai(&["replay", "--tape", &wild]);
    let said = String::from_utf8(out.stdout).unwrap();
    let owed = "unpaid: 3006000.00 USD more was lost than the account had\n";
    assert!(said.ends_with(owed), "{said}");
}

#[test]
fn its_journal_is_a_book_like_any_other_and_is_not_written_over() {
    let (tape, journal) = (file("kept", &squeeze(1)), path("kept.journal"));
    let args = ["replay", "--tape", &tape, "--journal", &journal];
    assert!(laicai(&args).status.success());
    let checked = laicai(&["check-journal", &journal]);
    assert!(checked.status.success(), "{checked:?}");
    let again = laicai(&args);
    let said = String::from_utf8(again.stderr).unwrap();
    assert!(
        !again.status.success() && said.contains("holds a book already"),
        "{said}"
    );
    let after = laicai(&["check-journal", &journal]);
    assert_eq!(after.stdout, checked.stdout);
}

#[test]
fn a_tape_that_is_none_is_refused_where_it_goes_wrong() {
    let good = squeeze(1);
    for (name, text, place) in [
        ("first", good.replace("tape 1", "tape 2"), "the first line"),
        ("date", good.replace("20260101", "20261301"), "line 5"),
        ("leap", good.replace("20260101", "20260229"), "line 5"),
        (
            "twice",
            good.replace("w,7,-1000000", "w,7,1\nw,7,1"),
            "line 5",
        ),
        ("float", good.replace("w,7,-1000000", "w,7,0.5"), "line 4"),
        (
            "order",
            good.replace("20260102", "20260101"),
            "day 20260101",
        ),
        ("other", good.replace("w,7", "w,8"), "contract 8"),
    ] {
        let out = laicai(&["replay", "--tape", &file(name, &text)]);
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(
            !out.status.success() && said.contains(place),
            "{name}: {said}"
        );
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "");
    }
}
