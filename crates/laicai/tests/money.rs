//! `laicai trace`, `groups`, `pair`, `fund`, `owners`, `leans` and
//! `shapes --pattern`, run on files as somebody with those files runs them.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

/// Whether it passed, the lines it printed, and what it complained of.
fn laicai(args: &[&str]) -> (bool, Vec<Value>, String) {
    let ran = Command::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8(ran.stdout).unwrap();
    let rows = said.lines().filter_map(|l| serde_json::from_str(l).ok());
    let complaint = String::from_utf8_lossy(&ran.stderr).into_owned();
    (ran.status.success(), rows.collect(), complaint)
}

fn rows(args: &[&str]) -> Vec<Value> {
    let (passed, rows, complaint) = laicai(args);
    assert!(passed, "{args:?}: {complaint}");
    rows
}

fn refused(args: &[&str]) -> String {
    let (passed, _, complaint) = laicai(args);
    assert!(!passed, "{args:?}");
    complaint
}

fn example(name: &str) -> String {
    format!("{EXAMPLES}/{name}")
}

/// A file with this in it.
fn file(name: &str, text: &str) -> String {
    let dir: PathBuf = std::env::temp_dir().join(format!("laicai-money-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn what_came_from_an_account_has_two_ends_and_what_proves_the_upper_one() {
    let payments = example("payments.csv");
    let ask = ["trace", "--payments", &payments, "--from", "Swindle"];
    let to = |to| rows(&[&ask[..], &["--to", to]].concat());
    // 290000 through one mule, 200000 of what the kiosk took through the
    // other. Nobody knows what the mules had before, so none of it is sure.
    let nephew = json!({
        "currency": "EUR", "to": "Nephew", "received": 890_000, "least": 0, "most": 490_000,
        "first_in_first_out": 490_000, "shortest_way": [3, 5],
        "nothing_more_past": [{ "line": 5, "amount": 290_000 }, { "line": 8, "amount": 200_000 }],
    });
    assert_eq!(to("Nephew"), [nephew]);

    // With nothing in the accounts to begin with, all but the kiosk's
    // customer is the swindle's.
    let accounts = ["Mule One", "Mule Two", "Kiosk"].map(|a| format!("{a},EUR,0\n"));
    let opening = file(
        "opening",
        &format!("account,currency,amount\n{}", accounts.concat()),
    );
    let known = rows(&[&ask[..], &["--to", "Nephew", "--opening", &opening]].concat());
    assert_eq!(known[0]["least"], 290_000 + 200_000 - 60_000);
    assert_eq!(known[0]["most"], 490_000);

    let all = rows(&ask);
    let reached: Vec<_> = all.iter().map(|r| r["to"].as_str().unwrap()).collect();
    assert_eq!(reached.len(), 6);
    assert!(!reached.contains(&"Customer") && !reached.contains(&"Swindle"));
}

#[test]
fn a_trace_says_what_is_wrong_with_the_question() {
    let payments = example("payments.csv");
    let ask = ["trace", "--payments", &payments, "--from"];
    let wrong = |more: &[&str]| refused(&[&ask[..], more].concat());
    assert!(wrong(&["Nobody"]).contains("neither pays nor is paid"));
    assert!(wrong(&["Kiosk", "--to", "Kiosk"]).contains("its own"));
    let poor = file("poor", "account,currency,amount\nSwindle,EUR,10\n");
    assert!(wrong(&["Kiosk", "--opening", &poor]).contains("line 3: pays more"));
    let twice = file("twice", "account,currency,amount\nA,EUR,1\nA,EUR,1\n");
    assert!(wrong(&["Kiosk", "--opening", &twice]).contains("line 3"));
    let back = file(
        "back",
        "time,from,to,currency,amount\n9,A,B,EUR,1\n8,A,B,EUR,1\n",
    );
    assert!(refused(&["trace", "--payments", &back, "--from", "A"]).contains("line 3"));
}

/// Two currencies are two questions.
#[test]
fn a_euro_does_not_come_out_as_a_dollar() {
    let text = "time,from,to,currency,amount\n1,A,B,EUR,5\n2,B,C,USD,5\n3,B,C,EUR,3\n";
    let mixed = file("mixed", text);
    let found = rows(&["trace", "--payments", &mixed, "--from", "A", "--to", "C"]);
    let most: Vec<_> = found.iter().map(|r| (&r["currency"], &r["most"])).collect();
    assert_eq!(
        most,
        [(&json!("EUR"), &json!(3)), (&json!("USD"), &json!(0))]
    );
}

#[test]
fn groups_and_go_betweens_are_named() {
    // Four that all deal with each other, a shop with three customers of
    // its own, and one that joins the two.
    let mut text = String::from("time,from,to,currency,amount\n");
    let pairs = [
        "A,B",
        "B,C",
        "C,D",
        "D,A",
        "A,C",
        "D,B",
        "A,Join",
        "Join,Shop",
    ];
    for pair in pairs.iter().chain(&["x,Shop", "y,Shop", "z,Shop", "B,A"]) {
        for part in ["1,", pair, ",EUR,10\n"] {
            text.push_str(part);
        }
    }
    let path = file("groups", &text);
    let found = rows(&["groups", "--payments", &path]);
    let group = json!({
        "group": ["A", "B", "C", "D"], "each_with_at_least": 3, "payments_among_them": 7,
    });
    let between = |who, sides: [u32; 2]| json!({ "go_between": who, "keeps_apart": sides });
    let betweens = [between("Join", [4, 4]), between("A", [5, 3])];
    assert_eq!(found[0], group);
    assert_eq!(found[1..], betweens);
}

#[test]
fn a_pattern_from_a_file_is_found_where_it_is_completed() {
    let (payments, patterns) = (example("payments.csv"), example("patterns.json"));
    let ask = ["shapes", "--payments", &payments, "--pattern"];
    let found = rows(&[&ask[..], &[&patterns]].concat());
    let lines: Vec<_> = found.iter().map(|r| r["lines"].clone()).collect();
    assert_eq!(lines, [json!([3, 5]), json!([4, 6])]);
    assert_eq!(found[0]["pattern"], "through a mule");
    for (text, why) in [
        (r#"{"laicai_patterns": 1, "patterns": []}"#, "no pattern"),
        (
            r#"{"laicai_patterns": 1, "patterns": [{"name": "n", "within": 1, "payments": [
                {"from": "a", "to": "b"}, {"from": "c", "to": "d"}]}]}"#,
            "payment 1 has no party in common",
        ),
        (
            r#"{"laicai_patterns": 1, "patterns": [{"name": "n", "within": 1, "payments": [
                {"from": "a", "to": "b", "least": 3}]}]}"#,
            "`least`",
        ),
    ] {
        let path = file("pattern", text);
        assert!(
            refused(&[&ask[..], &[&path]].concat()).contains(why),
            "{why}"
        );
    }
}

#[test]
fn a_statement_is_paired_with_a_book_and_the_rest_is_named() {
    let (statement, book) = (example("statement.csv"), example("book.csv"));
    let ask = ["pair", "--statement", &statement, "--book", &book];
    let found = rows(&ask);
    let pairs = found
        .iter()
        .map(|r| (r["statement"].clone(), r["book"].clone()));
    let pairs: Vec<_> = pairs.collect();
    // The florist and the baker cost the same on the same day, and the
    // collective payment is three lines of the book.
    assert_eq!(pairs[1], (json!([3]), json!([4])));
    assert_eq!(pairs[2], (json!([4]), json!([3])));
    assert_eq!(pairs[3], (json!([5]), json!([5, 6, 7])));
    let total = json!({ "matched": 5, "sure": 5, "alone_in_statement": 1, "alone_in_book": 1 });
    assert_eq!(found.last(), Some(&total));
    // Three days apart is too much for two.
    let found = rows(&[&ask[..], &["--days", "2"]].concat());
    assert_eq!(found.last().unwrap()["matched"], 4);
    let bad = file("bad", "date,currency,amount,text\n2026-02-30,EUR,1.00,x\n");
    let said = refused(&["pair", "--statement", &bad, "--book", &book]);
    assert!(
        said.contains("line 2") && said.contains("2026-02-30"),
        "{said}"
    );
}

#[test]
fn bills_are_paid_for_the_least_or_it_is_said_which_cannot_be() {
    let path = example("fund.json");
    let plan = rows(&["fund", &path]);
    let last = json!({ "possible": true, "costs_no_more_than": "19.00 EUR" });
    assert_eq!(plan.last(), Some(&last));
    let paid: Vec<_> = plan.iter().filter(|r| r.get("pay").is_some()).collect();
    assert_eq!(paid.len(), 3);

    let text = std::fs::read_to_string(&path).unwrap();
    let poorer = file("fund", &text.replace("180000", "120000"));
    let short = rows(&["fund", &poorer]);
    assert_eq!(short[0]["possible"], false);
    assert_eq!(short[0]["short_by"], "23000.00 EUR");
    let named = json!(["call of Alder Growth III", "school fees"]);
    assert_eq!(short[0]["bills_that_cannot_all_be_paid"], named);

    let past = file("fund-past", &text.replace("2027-01-04", "2026-12-29"));
    assert!(refused(&["fund", &past]).contains("before today"));
    let unknown = file(
        "fund-unknown",
        &text.replace(r#""from": "Savings""#, r#""from": "Sock""#),
    );
    assert!(refused(&["fund", &unknown]).contains("`Sock`"));
}

#[test]
fn an_office_is_told_who_is_behind_whom_and_what_it_leans_on() {
    let office = example("office.json");
    let owned = rows(&["owners", "--office", &office]);
    assert_eq!(owned.len(), 1);
    assert_eq!(owned[0]["entity"]["cell"], 3);
    assert_eq!(owned[0]["controlled_by"][0]["cell"], 1);
    assert_eq!(owned[0]["held_by_nobody_here"], "25.0000000%");

    let leans = rows(&["leans", "--office", &office, "--cell", "1"]);
    // 100000 held directly, and a fifth of 22500 in the other fund, of
    // 158700 in all.
    assert_eq!(leans[0]["fund"], "Europa Substanz Fonds");
    assert_eq!(leans[0]["of_securities"], "65.8475110%");
    assert!(refused(&["leans", "--office", &office, "--cell", "9"]).contains("no client 9"));
}

#[test]
fn a_rate_that_contradicts_two_others_is_noticed() {
    let text = std::fs::read_to_string(example("office.json")).unwrap();
    let with = |pounds: &str| {
        let rates = format!(
            r#""fx": [{{"from": "GBP", "to": "EUR", "rate": "{pounds}"}},
                {{"from": "GBP", "to": "USD", "rate": "1.25"}},"#
        );
        let path = file("rates", &text.replace(r#""fx": ["#, &rates));
        let mut ran = Command::new(env!("CARGO_BIN_EXE_laicai"));
        let ran = ran.args(["check-office", &path]).output().unwrap();
        assert!(ran.status.success());
        String::from_utf8(ran.stdout).unwrap()
    };
    assert_eq!(with("1.1505").matches("one of them is wrong").count(), 0);
    let said = with("1.20");
    assert_eq!(said.matches("one of them is wrong").count(), 3);
    assert!(said.contains("from USD to EUR is 4.34%"), "{said}");
}

#[test]
fn a_long_chain_is_traced_and_money_that_came_twice_is_named_so() {
    let step = |at: u32| format!("{at},a{at},a{},EUR,1", at + 1);
    let mut chain = vec!["time,from,to,currency,amount".to_owned()];
    chain.extend((0..30_000).map(step));
    let chain = chain.join("\n");
    let chain = file("chain", &chain);
    let all = rows(&["trace", "--payments", &chain, "--from", "a0"]);
    assert_eq!(all.len(), 30_000);
    assert_eq!(all[99]["shortest_way"].as_array().unwrap().len(), 100);
    assert_eq!(all[29_999]["payments_on_the_shortest_way"], 30_000);

    let text = "time,from,to,currency,amount\n1,S,X,EUR,100\n2,X,Y,EUR,100\n3,Y,X,EUR,100\n";
    let round = file("round", text);
    let ask = ["trace", "--payments", &round, "--from", "S"];
    assert_eq!(rows(&ask)[0]["first_in_first_out_each_time_it_came"], 200);
    let one = rows(&[&ask[..], &["--to", "X"]].concat());
    assert_eq!(one[0]["first_in_first_out"], 100);
}

#[test]
fn what_cannot_be_asked_is_refused_with_the_reason() {
    let first = r#"{"laicai_patterns": 1, "patterns": [{"name": "p", "within": 9,
        "payments": [{"from": "a", "to": "b", "within": 3}]}]}"#;
    let first = file("first", first);
    let payments = example("payments.csv");
    let said = refused(&["shapes", "--pattern", &first, "--payments", &payments]);
    assert!(said.contains("the first has none"), "{said}");

    let load = ["load", "--target", "127.0.0.1:9", "--token", "x"];
    let said = refused(&[&load[..], &["--per-second", "1000000001"]].concat());
    assert!(said.contains("no more than"), "{said}");

    let same = format!(
        "date,currency,amount,text\n{}",
        "2026-12-01,EUR,-1.00,x\n".repeat(2_001)
    );
    let same = file("same", &same);
    let said = refused(&["pair", "--statement", &same, "--book", &same]);
    assert!(said.contains("allow fewer days"), "{said}");
}
