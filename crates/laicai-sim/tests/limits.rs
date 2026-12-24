//! What the gateway refuses before the gate is asked: another client's
//! handle, a number already waiting, one proposal too many.

use laicai_core::CellId;
use laicai_flow::{Grant, Policy, Tool};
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
