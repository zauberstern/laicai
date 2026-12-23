//! The example office file describes the same fictional office the
//! fixture builds in code, before any income was booked. Read from the
//! file, it must be the same office and answer the same questions.

use laicai_flow::{Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER, BRANDT};
use laicai_wire::{Gateway, Host, Keys, office};
use serde_json::{Value, json};

const FILE: &str = include_str!("../../../examples/office.json");

struct Detached;

impl Host for Detached {
    fn mark(&self) -> Option<laicai_book::Mark> {
        None
    }

    fn now(&mut self) -> u64 {
        0
    }

    fn persist(&mut self, _: &[u8], _: &[laicai_book::Command]) -> std::io::Result<()> {
        Ok(())
    }
}

fn ask(world: laicai_wire::World, cell: laicai_core::CellId, tool: &str) -> Value {
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", cell, &Tool::ALL, 1_000, 1);
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": {} }
    });
    let mut out = Vec::new();
    gateway
        .serve(format!("{request}\n").as_bytes(), &mut out, &mut Detached)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let mut data = reply["result"]["structuredContent"]["data"].clone();
    // The book's clock counts commands, and the two offices took a
    // different number of them to open.
    data.as_object_mut().unwrap().remove("as_of");
    data
}

#[test]
fn the_example_file_is_the_fictional_office() {
    let (read, _) = office::load(FILE).expect("the example loads");
    let (built, _) = fixture::office();
    assert_eq!(read.clients, built.clients);
    assert_eq!(read.instruments, built.instruments);
    assert_eq!(read.issuers, built.issuers);
    assert_eq!(read.fx, built.fx);
    assert_eq!(read.labels, built.labels);
    assert_eq!(read.hedges, built.hedges);
    assert_eq!(read.history, built.history);
    assert_eq!(read.mandates, built.mandates);
    assert_eq!(read.custodians, built.custodians);
    assert_eq!(read.private, built.private);
    assert_eq!(read.marks, built.marks);
}

#[test]
fn it_answers_as_the_fixture_does() {
    let read = || office::load(FILE).expect("the example loads").0;
    let built = || fixture::office().0;
    // The foundation has had no income, so its books are the same to the cent.
    for tool in ["nav", "exposure", "custody"] {
        assert_eq!(
            ask(read(), BRANDT, tool),
            ask(built(), BRANDT, tool),
            "{tool}"
        );
    }
    // The family's differ by the two dividends the fixture goes on to book.
    let nav = ask(read(), ADLER, "nav");
    assert_eq!(nav["cash"], "250000.00");
    assert_eq!(nav["nav"], "408700.00");
    assert_eq!(nav["positions"], ask(built(), ADLER, "nav")["positions"]);
    assert_eq!(
        ask(read(), ADLER, "private_assets")["holdings"],
        ask(built(), ADLER, "private_assets")["holdings"]
    );
}

#[test]
fn cash_in_another_currency_counts_toward_net_asset_value() {
    let with_dollars = FILE.replacen(
        r#""cash": {"EUR": "900000.00"}"#,
        r#""cash": {"EUR": "900000.00", "USD": "1000.00"}"#,
        1,
    );
    let (world, _) = office::load(&with_dollars).expect("loads");
    let nav = ask(world, BRANDT, "nav");
    // 1,000 dollars at 0.92 on top of the 987,720.00 the foundation had.
    assert_eq!(nav["cash"], "900920.00");
    assert_eq!(nav["nav"], "988640.00");

    // With no rate on file the answer is a refusal, not a smaller number.
    let no_rate = with_dollars.replacen(r#""from": "USD""#, r#""from": "CHF""#, 1);
    let (world, _) = office::load(&no_rate).expect("loads");
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", BRANDT, &Tool::ALL, 1_000, 1);
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
    let mut out = Vec::new();
    let request =
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nav","arguments":{}}}"#;
    gateway
        .serve(format!("{request}\n").as_bytes(), &mut out, &mut Detached)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no exchange rate from USD")
    );
}
