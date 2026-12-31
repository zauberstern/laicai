//! Bookings tried on a copy: they say what the real ones would, and leave
//! nothing behind.

use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture;
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const ADLER: CellId = fixture::ADLER;

fn gateway_on(world: laicai_wire::World, tools: &[Tool]) -> Gateway {
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", CellId(1), tools, 1_000, 1);
    Gateway::new(world, grant, Policy::shipped(), &keys)
}

fn gateway() -> Gateway {
    gateway_on(fixture::office().0, &Tool::ALL)
}

fn ask(g: &mut Gateway, tool: Tool, args: &Value) -> Value {
    g.call(tool, args).expect("the call is answered")["data"].clone()
}

fn trade(kind: &str, units: &str, amount: &str) -> Value {
    json!({
        "kind": kind, "isin": "DE000RHW0017", "currency": "EUR",
        "units": units, "amount": amount, "effective": "2026-06-02",
    })
}

fn what_if(g: &mut Gateway, readings: &[Value]) -> Value {
    let events: Vec<Value> = readings.iter().map(|r| json!({ "reading": r })).collect();
    ask(g, Tool::WhatIf, &json!({ "events": events }))
}

fn propose(g: &mut Gateway, id: u64, reading: &Value) -> Value {
    let args = json!({ "id": id, "reading": reading, "second_reading": reading });
    ask(g, Tool::ProposeBooking, &args)
}

fn approve(g: &mut Gateway, id: u64) {
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    g.decide(id, &ben, true, true).expect("ben may approve");
}

fn figures(nav: &Value) -> [Value; 3] {
    ["cash", "holdings", "nav"].map(|f| nav[f].clone())
}

#[test]
fn what_is_tried_is_what_the_same_bookings_leave_once_approved() {
    let mut g = gateway();
    let before = ask(&mut g, Tool::Nav, &json!({}));
    let steps = [
        trade("sale", "20", "2000.00"),
        trade("purchase", "5", "400.00"),
    ];
    let tried = what_if(&mut g, &steps);
    assert_eq!(figures(&tried["now"]), figures(&before));
    assert_ne!(tried["then"], tried["now"]);

    for (id, step) in (1..).zip(&steps) {
        assert_eq!(propose(&mut g, id, step)["status"], "reserved");
        approve(&mut g, id);
    }
    let after = ask(&mut g, Tool::Nav, &json!({}));
    assert_eq!(figures(&tried["then"]), figures(&after));
    let changed = &tried["changes"][0];
    let held = after["positions"].as_array().unwrap().iter();
    let held = held.into_iter().find(|p| p["isin"] == changed["isin"]);
    let held = held.expect("some of it is left");
    assert_eq!(changed["units_then"], held["units"]);
    assert_eq!(changed["value_then"], held["value"]);
}

#[test]
fn a_trial_books_nothing_and_opens_nothing() {
    let mut g = gateway();
    let before = g.book().digest();
    // One the client has never held: a real proposal opens accounts for it.
    let mut first = trade("purchase", "5", "400.00");
    first["isin"] = json!("DE000KTR0011");
    let tried = what_if(&mut g, &[first]);
    assert_eq!(tried["events"][0]["status"], "would_pass", "{tried}");
    assert_eq!(tried["changes"][0]["units"], "0.000000");
    assert_eq!(g.book().digest(), before);
    assert_eq!(g.drain_commands(), []);
    assert_eq!(g.waiting(ADLER).len(), 0);
}

#[test]
fn a_later_event_stands_on_the_earlier_ones_and_a_refusal_ends_it() {
    let mut g = gateway();
    let nav = ask(&mut g, Tool::Nav, &json!({}));
    let held = nav["positions"].as_array().unwrap().iter();
    let held = held.into_iter().find(|p| p["isin"] == "DE000RHW0017");
    let all = held.unwrap()["units"].as_str().unwrap().to_owned();
    let everything = trade("sale", &all, "2000.00");
    let tried = what_if(
        &mut g,
        &[everything.clone(), everything.clone(), everything],
    );
    let events = tried["events"].as_array().unwrap();
    assert_eq!(events.len(), 2, "nothing is tried after a refusal");
    assert_eq!(events[0]["status"], "would_pass");
    assert_eq!(events[1]["status"], "refused");
    assert_ne!(events[1]["findings"], json!([]));
    assert!(tried.get("now").is_none() && tried.get("then").is_none());
}

/// What waits may hold an amount read off a sealed document, and a trial can
/// be repeated as often as one likes: it must not depend on what waits.
#[test]
fn what_waits_for_a_person_changes_no_trial() {
    let mut g = gateway();
    let cash = ask(&mut g, Tool::Nav, &json!({}))["cash"].clone();
    let sale = [trade("sale", "20", "2000.00")];
    let alone = what_if(&mut g, &sale);
    assert_eq!(alone["others_wait"], false);
    let fee = json!({
        "kind": "fee", "currency": "EUR", "amount": "123.45", "effective": "2026-06-02",
    });
    assert_eq!(propose(&mut g, 1, &fee)["status"], "reserved");
    let beside = what_if(&mut g, &sale);
    assert_eq!(beside["others_wait"], true);
    for part in ["events", "now", "then", "changes", "guidelines"] {
        assert_eq!(alone[part], beside[part], "{part}");
    }
    assert_eq!(beside["now"]["cash"], cash);
}

#[test]
fn a_figure_that_is_not_so_yet_is_no_fact() {
    let mut g = gateway();
    let tried = what_if(&mut g, &[trade("sale", "20", "2000.00")]);
    let says = |g: &mut Gateway, figure: &Value| {
        let text = format!("You have {} EUR.", figure.as_str().unwrap());
        ask(g, Tool::VerifyClaims, &json!({ "text": text }))["unsupported"].clone()
    };
    assert_eq!(says(&mut g, &tried["now"]["nav"]), json!([]));
    assert_ne!(says(&mut g, &tried["then"]["nav"]), json!([]));
    let twice = json!({ "op": "sum", "of": [tried["then"]["nav"], tried["then"]["nav"]] });
    assert!(g.call(Tool::Calculate, &twice).is_err());
}

#[test]
fn it_says_what_becomes_of_the_guidelines() {
    let mut g = gateway();
    // Three hundred shares at the 120.00 on file.
    let trade_check = json!({ "isin": "DE000RHW0017", "amount": "36000.00" });
    let checked = ask(&mut g, Tool::CheckTrade, &trade_check);
    let tried = what_if(&mut g, &[trade("purchase", "300", "36000.00")]);
    assert_eq!(checked["clear"], false);
    assert_eq!(tried["guidelines"], checked);
}

#[test]
fn it_takes_its_own_grant_and_one_to_sixteen_events() {
    let mut g = gateway_on(fixture::office().0, &[Tool::Nav, Tool::CheckTrade]);
    let one = json!({ "events": [{ "reading": trade("sale", "1", "90.00") }] });
    assert!(
        g.call(Tool::WhatIf, &one)
            .unwrap_err()
            .0
            .contains("granted")
    );
    let mut g = gateway();
    let many = vec![one["events"][0].clone(); 17];
    for wrong in [
        json!({}),
        json!({ "events": [] }),
        json!({ "events": many }),
    ] {
        assert!(g.call(Tool::WhatIf, &wrong).is_err(), "{wrong}");
    }
    assert!(g.call(Tool::WhatIf, &one).is_ok());
}

#[test]
fn a_capital_call_is_tried_at_the_bank_that_pays_it() {
    let file = include_str!("../../../examples/three-banks.json");
    let mut g = gateway_on(office::load(file).unwrap().0, &Tool::ALL);
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "50000.00", "effective": "2025-02-14",
    });
    let status = |g: &mut Gateway, at: u64| {
        let events = json!({ "events": [{ "reading": call, "custodian": at }] });
        ask(g, Tool::WhatIf, &events)["events"][0]["status"].clone()
    };
    let banks = [1, 2, 3].map(|at| status(&mut g, at));
    assert!(banks.contains(&json!("would_pass")), "{banks:?}");
}

/// No amount an agent can write stops the server, whatever it is asked to do
/// with it. In a release build a panic ends the process, for every client.
#[test]
fn no_amount_is_too_large_to_be_asked_about() {
    let cents = |minor: i128| format!("{}.{:02}", minor / 100, minor % 100);
    let mut amounts: Vec<String> = vec!["0.01".into(), "-0.01".into(), "0".into()];
    for less in [
        0,
        1,
        1_000_000,
        40_000_000,
        50_000_000,
        1_000_000_000,
        i128::MAX / 2,
    ] {
        amounts.push(cents(i128::MAX - less));
    }
    amounts.push(cents(i128::MAX / 1_000_000));
    amounts.push("9".repeat(60));
    let units = ["0.000001", "1", "20", "999999999999999.999999"];
    let mut g = gateway();
    let mut passed = 0;
    for kind in [
        "dividend",
        "return_of_capital",
        "split",
        "fee",
        "capital_call",
        "distribution",
        "purchase",
        "sale",
    ] {
        for isin in ["DE000RHW0017", "US00ATLAS005"] {
            for amount in &amounts {
                for units in units {
                    let reading = json!({
                        "kind": kind, "isin": isin, "currency": "EUR", "fund": 40,
                        "gross": amount, "withheld": "0.01", "amount": amount, "price": amount,
                        "units": units, "costs": "0.00", "from": 1, "to": u64::MAX,
                        "effective": "2026-06-02",
                    });
                    let one = json!({ "reading": reading });
                    let twice = json!({ "events": [one, one] });
                    // A refusal is an answer too.
                    if let Ok(said) = g.call(Tool::WhatIf, &json!({ "events": [one] })) {
                        passed += usize::from(said["data"]["then"].is_object());
                    }
                    let _ = g.call(Tool::WhatIf, &twice);
                    let trade = json!({ "isin": isin, "units": units, "amount": amount });
                    let _ = g.call(Tool::CheckTrade, &trade);
                    let _ = gateway().call(
                        Tool::ProposeBooking,
                        &json!({ "id": 1, "reading": reading }),
                    );
                }
            }
        }
    }
    assert!(passed > 20, "{passed} were tried");
}
