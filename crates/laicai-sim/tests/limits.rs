//! What the gateway refuses before the gate is asked: another client's
//! handle, a number already waiting, one proposal too many.

use std::collections::BTreeMap;

use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER, BRANDT};
use laicai_wire::{Gateway, Keys, Session, gateway::MAX_OPEN};
use serde_json::{Value, json};

fn gateway(cell: CellId) -> Gateway {
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    Gateway::new(
        world,
        Grant::new("copilot", cell, &Tool::ALL, u64::MAX, 1),
        Policy::shipped(),
        &keys,
    )
}

/// Proposes a fee of one euro. The status it was given, or why not.
fn propose(g: &mut Gateway, id: usize, sources: &[Value]) -> Result<Value, String> {
    let fee =
        json!({ "kind": "fee", "amount": "1.00", "currency": "EUR", "effective": "2026-05-15" });
    let args = json!({ "id": id, "reading": fee, "sources": sources });
    match g.call(Tool::ProposeBooking, &args) {
        Ok(said) => Ok(said["data"]["status"].clone()),
        Err(why) => Err(why.0),
    }
}

/// The first sealed memo the agent is shown.
fn memo(g: &mut Gateway) -> Value {
    let rows = g.call(Tool::Transactions, &json!({ "limit": 30 })).unwrap();
    let rows = rows["data"]["transactions"].as_array().unwrap();
    let sealed = rows.iter().find(|row| row["memo"].is_string());
    sealed.unwrap()["memo"].clone()
}

/// Two agents, two clients, one gateway. The handle is real, so any answer
/// but the one for a handle that never was would tell one client what
/// another has.
#[test]
fn another_clients_memo_is_as_unknown_as_one_that_never_was() {
    let mut g = gateway(ADLER);
    let theirs = memo(&mut g);
    let sources = std::slice::from_ref(&theirs);
    assert_eq!(propose(&mut g, 1, sources), Ok(json!("reserved")));

    let steward = Grant::new("steward", BRANDT, &Tool::ALL, u64::MAX, 1);
    g.switch(Session::new(steward));
    for handle in [theirs, json!("memo:2:999999")] {
        let unknown = format!("unknown source {}", handle.as_str().unwrap());
        assert_eq!(propose(&mut g, 2, &[handle]), Err(unknown));
    }
}

#[test]
fn a_number_waits_once_and_the_queue_is_only_so_long() {
    let mut g = gateway(ADLER);
    assert_eq!(propose(&mut g, 1, &[]), Ok(json!("reserved")));
    let twice = propose(&mut g, 1, &[]).unwrap_err();
    assert!(twice.contains("already reserved"), "{twice}");
    for id in 2..=MAX_OPEN {
        assert_eq!(propose(&mut g, id, &[]), Ok(json!("reserved")), "{id}");
    }
    let full = propose(&mut g, MAX_OPEN + 1, &[]).unwrap_err();
    assert!(full.contains("waiting for review"), "{full}");
}

/// In a release a panic ends the process, and with it every other client's
/// answers. So no amount an agent can write may lead to one.
#[test]
fn no_amount_an_agent_can_write_stops_the_server() {
    let mut amounts: Vec<String> = [2, 12, 20, 24, 25, 26, 27, 28, 30, 34, 38, 60]
        .map(|digits| "9".repeat(digits))
        .to_vec();
    for minor in [i128::MAX, i128::MAX - 40_000_000, 1 << 90, 1 << 80] {
        amounts.push(format!("{}.{:02}", minor / 100, minor % 100));
    }
    let negative: Vec<_> = amounts.iter().map(|amount| format!("-{amount}")).collect();
    amounts.extend(negative);

    let isin = "DE000RHW0017";
    let mut calls = Vec::new();
    for amount in &amounts {
        calls.push((Tool::CheckTrade, json!({ "isin": isin, "amount": amount })));
        let cash = ["EUR", "USD"].map(|c| json!({ "currency": c, "amount": amount }));
        let positions = [json!({ "isin": isin, "units": amount })];
        calls.push((
            Tool::Reconcile,
            json!({ "custodian": 0, "positions": positions, "cash": cash }),
        ));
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
            for units in ["0.000001", "999999999999999.999999"] {
                let reading = json!({
                    "kind": kind, "isin": isin, "currency": "EUR", "fund": 40,
                    "gross": amount, "withheld": "0.01", "amount": amount, "price": amount,
                    "cash_in_lieu": amount, "units": units, "from": 1, "to": u32::MAX,
                    "effective": "2026-05-15",
                });
                calls.push((Tool::ProposeBooking, json!({ "id": 7, "reading": reading })));
            }
        }
    }
    let mut answered = BTreeMap::<&str, usize>::new();
    for (tool, args) in &calls {
        if gateway(ADLER).call(*tool, args).is_ok() {
            *answered.entry(tool.name()).or_default() += 1;
        }
    }
    // Most are refused as no amount at all, and each tool has worked on some.
    assert!(
        answered.len() == 3 && answered.values().all(|n| *n > 2),
        "{answered:?}"
    );
}

/// The sum of what a client has can be more than any figure that is read.
#[test]
fn an_overview_of_more_than_can_be_read_is_refused_and_not_said_to_be_nothing() {
    let mut g = gateway(ADLER);
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    };
    assert!(g.call(Tool::Overview, &json!({})).is_ok());
    let amount = format!("{}.{:02}", (1_i128 << 90) / 100, (1_i128 << 90) % 100);
    let reading = json!({
        "kind": "distribution", "fund": 40, "amount": amount, "currency": "EUR",
        "effective": "2026-05-15",
    });
    let proposed = g.call(
        Tool::ProposeBooking,
        &json!({ "id": 7, "reading": reading }),
    );
    assert_eq!(proposed.unwrap()["data"]["status"], "reserved");
    g.decide(7, &ben, true, true).unwrap();
    let why = g.call(Tool::Overview, &json!({})).unwrap_err().0;
    assert!(why.contains("too large"), "{why}");
}
