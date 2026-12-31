//! `laicai odds` through the binary, on files written by hand.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

fn file(name: &str, text: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("odds-{name}"));
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

/// The lines it printed and what it complained of, or only that.
fn laicai(
    name: &str,
    says: &str,
    book: &str,
    more: &[&str],
) -> Result<(Vec<Value>, String), String> {
    let (says, book) = (
        file(&format!("{name}-says"), says),
        file(&format!("{name}-book"), book),
    );
    let ran = Command::new(env!("CARGO_BIN_EXE_laicai"))
        .args(["odds", "--says", &says, "--book", &book])
        .args(more)
        .output()
        .unwrap();
    let complaint = String::from_utf8(ran.stderr).unwrap();
    if !ran.status.success() {
        return Err(complaint);
    }
    let said = String::from_utf8(ran.stdout).unwrap();
    let rows = said.lines().map(|l| serde_json::from_str(l).unwrap());
    Ok((rows.collect(), complaint))
}

const SAYS: &str = r#"{"exactly_one":["red","green","blue"]}
{"if":"above 3","then":"above 2"}

{"if":"above 2","then":"above 1"}
"#;

const BOOK: &str = r#"{"at":"noon"}
{"bet":"red","bids":[["0.28","10"]],"asks":[["0.30","5"],["0.32","10"]]}
{"bet":"green","bids":[],"asks":[["0.31","10"]]}
{"bet":"blue","bids":[],"asks":[["0.35","10"]]}
{"at":"one"}
{"bet":"red","bids":[["0.28","10"]],"asks":[["0.40","5"]]}

{"at":"two"}
{"bet":"above 1","bids":[],"asks":[["0.31","10"]]}
{"bet":"above 3","bids":[["0.4","2.5"]],"asks":[]}
"#;

fn order(bet: &str, what: &str, units: &str, limit: &str, money: &str) -> Value {
    json!({ "bet": bet, "do": what, "units": units, "limit": limit, "money": money })
}

#[test]
fn prices_that_contradict_what_is_said_are_shown_with_the_orders_that_prove_it() {
    let (rows, complaint) = laicai("found", SAYS, BOOK, &[]).unwrap();
    let ten = |bet, limit, money| order(bet, "buy", "10.000000", limit, money);
    let expected = [
        json!({
            "says": [1], "gain": "0.300000", "at": "noon",
            "orders": [
                ten("red", "0.320000000", "3.100000"),
                ten("green", "0.310000000", "3.100000"),
                ten("blue", "0.350000000", "3.500000"),
            ],
        }),
        // Nobody asked about the middle mark, and it does not matter.
        json!({
            "says": [2, 4], "gain": "0.225000", "at": "two",
            "orders": [
                order("above 3", "sell", "2.500000", "0.400000000", "1.000000"),
                order("above 1", "buy", "2.500000", "0.310000000", "0.775000"),
            ],
        }),
        json!({ "moments": 3, "contradicted": 2 }),
    ];
    assert_eq!(rows, expected);
    assert_eq!(complaint, "laicai: `above 2` never had a price\n");
    // Three in a hundred eat up the second five and leave little of the first.
    let (rows, _) = laicai("fee", SAYS, BOOK, &["--fee", "30000"]).unwrap();
    assert_eq!(rows[0]["gain"], "0.056000");
    assert_eq!(
        rows[0]["orders"][0],
        order("red", "buy", "5.000000", "0.300000000", "1.545000")
    );
}

#[test]
fn what_is_less_than_a_millionth_is_no_gain_to_show() {
    let book = "{\"bet\":\"red\",\"bids\":[],\"asks\":[[\"0.9\",\"0.000009\"]]}\n";
    let says = "{\"exactly_one\":[\"red\"]}\n";
    let (rows, _) = laicai("little", says, book, &[]).unwrap();
    assert_eq!(rows, [json!({ "moments": 1, "contradicted": 0 })]);
    let (rows, _) = laicai("more", says, &book.replace("09", "10"), &[]).unwrap();
    assert_eq!(rows[0]["gain"], "0.000001");
    let why = laicai("all", says, book, &["--fee", "1000001"]).unwrap_err();
    assert!(why.contains("--fee: no more than 1000000"), "{why}");
}

#[test]
fn a_file_that_says_nothing_clear_is_refused_where_it_goes_wrong() {
    let same = |s: &str| s.to_owned();
    for (name, says, book, about) in [
        ("none", String::new(), same(BOOK), "nothing is said"),
        (
            "twice",
            SAYS.replace("green", "red"),
            same(BOOK),
            "line 1: a statement names",
        ),
        (
            "self",
            SAYS.replace("above 1", "above 2"),
            same(BOOK),
            "line 4: a statement names",
        ),
        (
            "empty",
            same(r#"{"exactly_one":[]}"#),
            same(BOOK),
            "line 1: a statement names",
        ),
        (
            "half",
            SAYS.replace(r#","then":"above 1""#, ""),
            same(BOOK),
            "line 4: a statement has no `then`",
        ),
        (
            "both",
            SAYS.replace("exactly_one\":", "if\":\"red\",\"exactly_one\":"),
            same(BOOK),
            "line 1: a statement has no `then`",
        ),
        (
            "other",
            SAYS.replace("exactly_one", "exactly_two"),
            same(BOOK),
            "line 1: a statement says",
        ),
        (
            "order",
            same(SAYS),
            BOOK.replace("\"0.32\"", "\"0.29\""),
            "line 2: the prices of `red`",
        ),
        (
            "above",
            same(SAYS),
            BOOK.replace("\"0.32\"", "\"1.01\""),
            "line 2: `asks` must be a list",
        ),
        (
            "nought",
            same(SAYS),
            BOOK.replace("[\"0.31\",\"10\"]", "[\"0\",\"10\"]"),
            "line 3: `asks`",
        ),
        (
            "units",
            same(SAYS),
            BOOK.replace("[\"0.35\",\"10\"]", "[\"0.35\",\"0\"]"),
            "line 4: `asks`",
        ),
        (
            "number",
            same(SAYS),
            BOOK.replace("[\"0.35\",\"10\"]", "[0.35,10]"),
            "line 4: `asks`",
        ),
        (
            "again",
            same(SAYS),
            BOOK.replace("green", "red"),
            "line 3: `red` has a price already",
        ),
        (
            "json",
            same(SAYS),
            BOOK.replace("{\"at\":\"one\"}", "one"),
            "line 5: not JSON",
        ),
    ] {
        let said = laicai(name, &says, &book, &[]).unwrap_err();
        assert!(said.contains(about), "{name}: {said}");
    }
}
