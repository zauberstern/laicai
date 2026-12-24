//! Each client's days and the return linked from them are kept, and a
//! change redoes what it touches and nothing else.

use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

/// One family and one share, priced on three days, with money that came
/// between two of them and went after the last: five days to value. The
/// second security is nobody's.
fn small() -> String {
    json!({
        "laicai_office": 1, "as_of": "2025-01-02",
        "issuers": [{ "id": 1, "name": "Rheinwerk AG" }, { "id": 2, "name": "Atlas Robotics Inc." }],
        "instruments": [
            { "id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG", "price": "100.00",
              "currency": "EUR", "issuer": 1, "prices": [
                { "date": "2025-01-10", "price": "110.00" },
                { "date": "2025-01-20", "price": "121.00" },
            ] },
            { "id": 2, "isin": "US00ATLAS005", "name": "Atlas Robotics Inc.", "price": "50.00",
              "currency": "USD", "issuer": 2 },
        ],
        "fx": [{ "from": "USD", "to": "EUR", "rate": "0.50" }],
        "clients": [{
            "cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "cash": { "EUR": "1000.00" },
            "valuations": { "flows_at": "close", "reported": [] },
            "holdings": [{ "isin": "DE000RHW0017", "units": "10", "cost": "900.00" }],
            "transactions": [
                { "date": "2025-01-15", "received": "1105.00" },
                { "date": "2025-01-25", "paid": "500.00" },
            ],
        }],
    })
    .to_string()
}

fn gateway(file: &str) -> Gateway {
    let (world, _) = office::load(file).expect("the office loads");
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    Gateway::new(world, grant, Policy::shipped(), &KEYS)
}

fn performance(g: &mut Gateway, args: &Value) -> Value {
    g.call(Tool::Performance, args)
        .expect("the call is answered")["data"]
        .clone()
}

/// How the days were brought forward for an answer: the way, the days
/// valued and the days linked again.
fn redone(answer: &Value) -> (&str, u64, u64) {
    let refresh = &answer["refresh"];
    (
        refresh["way"].as_str().unwrap(),
        refresh["days_valued"].as_u64().unwrap(),
        refresh["days_linked"].as_u64().unwrap(),
    )
}

/// What a gateway that has kept nothing answers from the same office
/// file with the same prices given.
fn afresh(files: &[&str], args: &Value) -> Value {
    let mut g = gateway(&small());
    for file in files {
        g.receive_prices(file).unwrap();
    }
    bare(performance(&mut g, args))
}

fn bare(mut answer: Value) -> Value {
    answer.as_object_mut().unwrap().remove("refresh");
    answer
}

fn prices(lines: &[&str]) -> String {
    format!("date;isin;currency;price\n{}\n", lines.join("\n"))
}

#[test]
fn a_question_asked_again_values_nothing() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    let first = performance(&mut g, &all);
    assert_eq!(redone(&first), ("first", 5, 5));
    let again = performance(&mut g, &all);
    assert_eq!(redone(&again), ("kept", 0, 0));
    assert_eq!(bare(again), bare(first));
    // Nor does another period, or another way to measure.
    for args in [
        json!({ "from": "2025-01-10", "to": "2025-01-20" }),
        json!({ "to": "2025-01-15", "values": true }),
        json!({ "method": "modified_dietz" }),
    ] {
        let answer = performance(&mut g, &args);
        assert_eq!(redone(&answer), ("kept", 0, 0), "{args}");
        assert_eq!(bare(answer), afresh(&[], &args), "{args}");
    }
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn a_corrected_old_price_values_the_days_it_touches_and_no_others() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    performance(&mut g, &all);
    // The tenth's price stood for the fifteenth too, and for no day
    // from the twentieth on, which has its own.
    let file = prices(&["2025-01-10;DE000RHW0017;EUR;111.00"]);
    g.receive_prices(&file).unwrap();
    let after = performance(&mut g, &all);
    // Two days of five are valued, and the return is linked from the
    // first of them on.
    assert_eq!(redone(&after), ("patched", 2, 4));
    assert_eq!(after["values"][1]["value"], "2110.00");
    assert_eq!(after["values"][2]["value"], "3215.00");
    assert_eq!(bare(after), afresh(&[&file], &all));
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn a_price_for_a_day_that_had_none_makes_one_more_day() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    performance(&mut g, &all);
    let file = prices(&["2025-01-12;DE000RHW0017;EUR;105.00"]);
    g.receive_prices(&file).unwrap();
    let after = performance(&mut g, &all);
    // The twelfth is new, and the fifteenth was valued at the tenth's
    // price until now.
    assert_eq!(after["valuations"], 6);
    assert_eq!(redone(&after), ("patched", 2, 4));
    assert_eq!(bare(after), afresh(&[&file], &all));
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn a_price_of_something_the_client_does_not_hold_values_nothing() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    let before = performance(&mut g, &all);
    g.receive_prices(&prices(&["2025-01-10;US00ATLAS005;USD;55.00"]))
        .unwrap();
    let after = performance(&mut g, &all);
    assert_eq!(redone(&after), ("kept", 0, 0));
    assert_eq!(bare(after), bare(before));
}

#[test]
fn corrections_that_pile_up_are_taken_together() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    performance(&mut g, &all);
    let files = ["112.00", "108.00", "111.50"]
        .map(|price| prices(&[&format!("2025-01-10;DE000RHW0017;EUR;{price}")]));
    for file in &files {
        g.receive_prices(file).unwrap();
    }
    // Three corrections of one day: its two days are valued once.
    let after = performance(&mut g, &all);
    assert_eq!(redone(&after), ("patched", 2, 4));
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    assert_eq!(bare(after), afresh(&files, &all));
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn a_correction_that_changes_no_figure_links_nothing_again() {
    let mut g = gateway(&small());
    let all = json!({ "values": true });
    let before = performance(&mut g, &all);
    // There and back again before anyone asked.
    for price in ["112.00", "110.00"] {
        g.receive_prices(&prices(&[&format!("2025-01-10;DE000RHW0017;EUR;{price}")]))
            .unwrap();
    }
    let after = performance(&mut g, &all);
    assert_eq!(redone(&after), ("patched", 2, 0));
    assert_eq!(bare(after), bare(before));
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

#[test]
fn a_booking_values_its_day_and_the_days_after_it() {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    let all = json!({ "values": true });
    let before = performance(&mut g, &all);
    assert_eq!(redone(&before), ("first", 5, 5));

    // A call the fund made in July, entered now.
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "2500.00", "effective": "2025-07-15",
    });
    let proposal = json!({ "id": 1, "reading": call, "second_reading": call });
    g.call(Tool::ProposeBooking, &proposal).unwrap();
    // What is only proposed has not happened.
    assert_eq!(redone(&performance(&mut g, &all)), ("kept", 0, 0));
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");

    // The day of the call is new, and the two quarter ends after it are
    // 2,500.00 lower. The three before it are as they were.
    let after = performance(&mut g, &all);
    assert_eq!(after["valuations"], 6);
    assert_eq!(redone(&after), ("patched", 3, 3));
    assert_eq!(after["values"][2], before["values"][2]);
    assert_eq!(after["values"][3]["flow"], "-2500.00");
    assert_eq!(after["values"][5]["value"], "406452.96");
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn a_booking_for_a_day_that_is_kept_values_that_day_too() {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    let all = json!({ "values": true });
    let before = performance(&mut g, &all);
    // The call was made on the last day of June, a day there is a value
    // for already.
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "2500.00", "effective": "2025-06-30",
    });
    let proposal = json!({ "id": 1, "reading": call, "second_reading": call });
    g.call(Tool::ProposeBooking, &proposal).unwrap();
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");
    let after = performance(&mut g, &all);
    assert_eq!(after["valuations"], 5);
    assert_eq!(redone(&after), ("patched", 3, 3));
    assert_eq!(after["values"][1], before["values"][1]);
    assert_eq!(after["values"][2]["flow"], "-2500.00");
    assert_ne!(after["values"][2]["value"], before["values"][2]["value"]);
    assert_eq!(g.kept_values_hold(), Ok(()));
}

#[test]
fn counting_money_from_the_open_links_again_and_values_nothing() {
    // A client with no convention on file is asked for one each time.
    let file = small().replace(r#""valuations":{"flows_at":"close","reported":[]},"#, "");
    assert_ne!(file, small());
    // The share gained on the day money came, so it matters whether
    // that money was there to gain with it.
    let gained = prices(&["2025-01-15;DE000RHW0017;EUR;115.00"]);
    let mut g = gateway(&file);
    g.receive_prices(&gained).unwrap();
    let close = performance(&mut g, &json!({ "flows_at": "close" }));
    assert_eq!(redone(&close), ("first", 5, 5));
    let open = performance(&mut g, &json!({ "flows_at": "open" }));
    assert_eq!(redone(&open), ("patched", 0, 5));
    assert_ne!(open["return_percent"], close["return_percent"]);
    let mut other = gateway(&file);
    other.receive_prices(&gained).unwrap();
    assert_eq!(
        bare(open),
        bare(performance(&mut other, &json!({ "flows_at": "open" })))
    );
}

#[test]
fn a_kept_return_that_cannot_be_measured_says_which_day_is_in_the_way() {
    // Everything was taken out on the tenth, and money came again on
    // the fifteenth: from nothing, nothing can be said to have grown.
    let file = json!({
        "laicai_office": 1, "as_of": "2025-01-02",
        "issuers": [], "instruments": [], "fx": [],
        "clients": [{
            "cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "cash": { "EUR": "500.00" },
            "valuations": { "flows_at": "close", "reported": [
                { "date": "2025-01-02", "value": "500.00" },
            ] },
            "holdings": [],
            "transactions": [
                { "date": "2025-01-10", "paid": "500.00" },
                { "date": "2025-01-15", "received": "1000.00" },
                { "date": "2025-01-25", "paid": "500.00" },
            ],
        }],
    })
    .to_string();
    let mut g = gateway(&file);
    let refused = |g: &mut Gateway, args: &Value| g.call(Tool::Performance, args).unwrap_err().0;
    let why = "nothing was invested on 2025-01-15, so there is no return to measure";
    assert_eq!(refused(&mut g, &json!({})), why);
    // The same from what is kept, and for a period that is not.
    assert_eq!(refused(&mut g, &json!({})), why);
    assert_eq!(refused(&mut g, &json!({ "to": "2025-01-20" })), why);
    assert_eq!(
        performance(&mut g, &json!({ "to": "2025-01-10" }))["return_percent"],
        "0.00"
    );
    let later = performance(&mut g, &json!({ "from": "2025-01-15" }));
    assert_eq!(later["return_percent"], "0.00");
    assert_eq!(g.kept_values_hold(), Ok(()));
}
