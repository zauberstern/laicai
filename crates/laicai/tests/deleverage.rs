//! `laicai deleverage` through the binary, on files written by hand.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

/// The lines it printed, or what it complained of.
fn laicai(args: &[&str]) -> Result<Vec<Value>, String> {
    let ran = Command::new(env!("CARGO_BIN_EXE_laicai"))
        .arg("deleverage")
        .args(args)
        .output()
        .unwrap();
    if !ran.status.success() {
        return Err(String::from_utf8(ran.stderr).unwrap());
    }
    let said = String::from_utf8(ran.stdout).unwrap();
    Ok(said
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect())
}

fn file(name: &str, text: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("deleverage-{name}"));
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

/// Ten, five, two and one times what they are worth, at a price of one.
const FOUR: &str = r#"{"account":"ann","units":"1000","worth":"100.00"}
{"account":"ben","units":"500","worth":"100.00"}
{"account":"cat","units":"200","worth":"100.00"}

{"account":"dan","units":"100","worth":"100.00"}
"#;

fn cuts(rows: &[Value]) -> Vec<(&str, &str)> {
    let text = |row: &'_ Value, key: &str| row[key].as_str().unwrap().to_owned().leak() as &str;
    let accounts = rows.iter().filter(|row| row.get("account").is_some());
    accounts
        .map(|row| (text(row, "account"), text(row, "cut")))
        .collect()
}

#[test]
fn it_says_who_gives_up_how_much_and_holds_a_venue_to_it() {
    let four = file("four", FOUR);
    let asked = [&four, "--cut", "700", "--price", "1", "--against", "0.4"];
    let by_leverage = laicai(&asked).unwrap();
    assert_eq!(
        cuts(&by_leverage),
        [
            ("ann", "600.000000"),
            ("ben", "100.000000"),
            ("cat", "0.000000"),
            ("dan", "0.000000")
        ]
    );
    // Two of them hold four times what they are worth. A price that goes
    // four tenths against them takes 160 of 100 from each.
    let last = &by_leverage[4];
    assert_eq!(
        (
            &last["highest_leverage_before"],
            &last["highest_leverage_after"]
        ),
        (&json!("10.00"), &json!("4.00"))
    );
    assert_eq!(last["unpaid_if_it_goes_against"], "120.00 USD");
    assert_eq!(last["least_there_could_be"], "120.00 USD");

    let evenly = laicai(&[&asked[..], &["--even"]].concat()).unwrap();
    assert_eq!(evenly[4]["least_there_could_be"], "120.00 USD");
    assert_eq!(evenly[4]["unpaid_if_it_goes_against"], "120.00 USD");
    assert_ne!(cuts(&evenly), cuts(&by_leverage));

    // What it wrote is a plan, and a plan is held against the rule.
    let lines = |rows: &[Value]| {
        let lines: Vec<String> = rows.iter().map(Value::to_string).collect();
        lines.join("\n")
    };
    let ours = file("ours", &lines(&by_leverage));
    let said = laicai(&[&asked[..], &["--check", &ours]].concat()).unwrap();
    assert_eq!(said[0]["is_the_rule"], true);
    let theirs = file(
        "theirs",
        "{\"account\":\"dan\",\"cut\":\"100\"}\n{\"account\":\"ann\",\"cut\":\"600\"}\n",
    );
    let said = laicai(&[&asked[..], &["--check", &theirs]].concat()).unwrap();
    assert_eq!(
        said[0],
        json!({
            "by": "theirs", "cut": "700.000000", "accounts": 4, "touched": 2, "largest_cut": "100.00%",
            "highest_leverage_before": "10.00", "highest_leverage_after": "5.00",
            "unpaid_if_it_goes_against": "160.00 USD", "least_there_could_be": "120.00 USD",
            "is_the_rule": false, "keeps_too_much": "ben", "before": "dan",
        })
    );
    assert_eq!(said[1], *last);
}

#[test]
fn an_even_plan_is_held_to_the_rule_and_to_the_sum() {
    let four = file("evenly", FOUR);
    let asked = [
        &four,
        "--cut",
        "700",
        "--price",
        "1",
        "--against",
        "0.4",
        "--even",
    ];
    let check = |name: &str, plan: &str| {
        let plan = file(name, plan);
        laicai(&[&asked[..], &["--check", &plan]].concat())
    };
    // More than ann can hold if she is to pay, and another sum.
    let wrong = check("other-sum", "{\"account\":\"ann\",\"cut\":\"1\"}\n");
    assert!(
        wrong
            .unwrap_err()
            .contains("does not cut 700.000000 in all")
    );
    let twice = "{\"account\":\"ann\",\"cut\":\"350\"}\n".repeat(2);
    assert!(
        check("twice-cut", &twice)
            .unwrap_err()
            .contains("line 2: `ann` is cut twice")
    );
    // The sum is right. By the rule ann keeps more, and dan too, and ben less.
    let plan = "{\"account\":\"ann\",\"cut\":\"600\"}\n{\"account\":\"dan\",\"cut\":\"100\"}\n";
    let said = check("not-even", plan).unwrap();
    assert_eq!(said[0]["is_the_rule"], false);
    assert_eq!(
        (&said[0]["keeps_too_much"], &said[0]["before"]),
        (&json!("ben"), &json!("ann"))
    );
}

#[test]
fn a_leverage_is_rounded_up_once() {
    // A third of a cent for half a cent's worth of nothing: 0.0034 of 0.01.
    let one = file(
        "small",
        "{\"account\":\"ann\",\"units\":\"1\",\"worth\":\"0.01\"}\n",
    );
    let said = laicai(&[&one, "--cut", "0", "--price", "0.0034"]).unwrap();
    assert_eq!(said[1]["highest_leverage_before"], "0.34");
}

#[test]
fn a_question_that_is_none_is_refused_where_it_goes_wrong() {
    let four = file("again", FOUR);
    let plain = [&four[..], "--cut", "700", "--price", "1"];
    for (name, text, says) in [
        ("empty", String::new(), "nobody holds anything"),
        (
            "twice",
            FOUR.replace("dan", "ann"),
            "line 5: `ann` is on line 1 already",
        ),
        (
            "nothing",
            FOUR.replace("\"200\"", "\"0\""),
            "line 3: `cat` holds nothing",
        ),
        (
            "below",
            FOUR.replace("\"200\"", "\"-200\""),
            "line 3: `units`",
        ),
        ("poor", FOUR.replacen("100.00", "0", 1), "line 1: `ann`"),
        (
            "fine",
            FOUR.replace("\"200\"", "\"0.0000001\""),
            "line 3: `units`",
        ),
        (
            "number",
            FOUR.replace("\"200\"", "200"),
            "line 3: `units` of a position must be text",
        ),
        (
            "more",
            FOUR.replace("\"cat\"", "\"cat\",\"side\":\"long\""),
            "line 3: a position has a field `side`",
        ),
        (
            "huge",
            FOUR.replace("\"200\"", "\"9223372036854\""),
            "more than can be counted",
        ),
    ] {
        let path = file(name, &text);
        let said = laicai(&[&[&path[..]], &plain[1..]].concat()).unwrap_err();
        assert!(said.contains(says), "{name}: {said}");
    }
    for (args, says) in [
        (&["--price", "1"][..], "give --cut"),
        (&["--cut", "700"], "give --price"),
        (
            &["--cut", "1801", "--price", "1"],
            "more than all of them hold",
        ),
        (&["--cut", "7", "--price", "0"], "a price above nothing"),
        (
            &["--cut", "7", "--price", "1", "--even"],
            "without --against",
        ),
        (
            &["--cut", "7", "--price", "1", "--currency", "XXQ"],
            "not a currency",
        ),
    ] {
        let said = laicai(&[&[&four[..]], args].concat()).unwrap_err();
        assert!(said.contains(says), "{args:?}: {said}");
    }
    for (name, plan, says) in [
        (
            "sum",
            r#"{"account":"ann","cut":"699"}"#,
            "does not cut 700.000000 in all",
        ),
        (
            "who",
            r#"{"account":"eve","cut":"700"}"#,
            "line 1: nobody is called `eve`",
        ),
        (
            "much",
            r#"{"account":"ben","cut":"700"}"#,
            "line 1: `ben` does not hold as much",
        ),
    ] {
        let path = file(&format!("plan-{name}"), plan);
        let said = laicai(&[&plain[..], &["--check", &path]].concat()).unwrap_err();
        assert!(said.contains(says), "{name}: {said}");
    }
}
