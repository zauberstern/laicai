//! A hostile client, in bulk. Whatever arrives on the wire, the gateway
//! must answer in protocol or stay silent. It must never panic (the release
//! build aborts on panic, so a panic is a denial of service), never leak a
//! client's name, and never leave an archive an auditor would reject.

use laicai_flow::{Grant, Policy, Tool};
use laicai_seal::archive;
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Host, Keys};
use proptest::prelude::*;
use serde_json::{Value, json};

/// Keeps every archive byte, as a disk would.
#[derive(Default)]
struct Keeping(Vec<u8>, u64);

impl Host for Keeping {
    fn mark(&self) -> Option<laicai_book::Mark> {
        None
    }

    fn now(&mut self) -> u64 {
        self.1 += 1;
        self.1
    }
    fn persist(&mut self, archive: &[u8], _: &[laicai_book::Command]) -> std::io::Result<()> {
        self.0.extend_from_slice(archive);
        Ok(())
    }
}

fn gateway() -> Gateway {
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    Gateway::new(
        world,
        Grant::new("stranger", ADLER, &Tool::ALL, u64::MAX, 1),
        Policy::shipped(),
        &keys,
    )
}

/// Feeds `input` to a fresh gateway and checks what must hold afterwards.
fn survive(input: &[u8]) -> Result<(), TestCaseError> {
    let mut g = gateway();
    let mut host = Keeping::default();
    let mut out = Vec::new();
    g.serve(input, &mut out, &mut host)
        .expect("in-memory i/o cannot fail");

    let out = String::from_utf8(out).expect("replies are UTF-8");
    for line in out.lines() {
        let reply: Value = serde_json::from_str(line).expect("every reply is one line of JSON");
        prop_assert_eq!(&reply["jsonrpc"], "2.0");
        prop_assert!(reply.get("result").is_some() != reply.get("error").is_some());
    }
    prop_assert!(!out.contains("Adler"), "the client's name crossed the wire");
    if !host.0.is_empty() {
        prop_assert!(archive::audit(&host.0, &g.notary()).is_ok());
    }
    Ok(())
}

/// JSON of any shape, including the shapes a tool does not expect.
fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        // Floats are forbidden on this wire; a hostile client sends them anyway.
        Just(serde_json::from_str("1e400").unwrap_or(Value::Null)),
        Just(serde_json::from_str("0.1").unwrap_or(Value::Null)),
        "[ -~]{0,24}".prop_map(Value::from),
        Just(Value::from("-170141183460469231731687303715884105728")),
        Just(Value::from("99999999999999999999999999999999999999999.99")),
        Just(Value::from("0000-00-00")),
        Just(Value::from("9999-12-31")),
        Just(Value::from("memo:1:18446744073709551615")),
    ];
    leaf.prop_recursive(3, 24, 6, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            proptest::collection::btree_map(arb_key(), inner, 0..6)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

/// Argument names the tools really read, so the fuzzer gets past the door.
fn arb_key() -> impl Strategy<Value = String> {
    prop_oneof![
        proptest::sample::select(vec![
            "top",
            "limit_percent",
            "from",
            "to",
            "text",
            "id",
            "kind",
            "instrument",
            "gross",
            "withheld",
            "amount",
            "effective",
            "sources",
            "second_reading",
            "price",
            "ratio",
            "cash_in_lieu",
            "handle",
            "as_of",
        ])
        .prop_map(str::to_owned),
        "[a-z_]{1,8}",
    ]
}

fn arb_request() -> impl Strategy<Value = Value> {
    let tool = prop_oneof![
        proptest::sample::select(Tool::ALL.to_vec()).prop_map(|t| t.name().to_owned()),
        "[a-z_/]{0,12}",
    ];
    let method = prop_oneof![
        4 => Just("tools/call".to_owned()),
        1 => proptest::sample::select(vec!["tools/list", "server/discover", "initialize", "ping", "notifications/initialized"]).prop_map(str::to_owned),
        1 => "[a-z/]{0,16}",
    ];
    (method, tool, arb_json(), arb_json(), any::<bool>()).prop_map(|(method, tool, args, id, well_formed)| {
        if well_formed {
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": { "name": tool, "arguments": args } })
        } else {
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": args })
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// Raw bytes: not JSON, not UTF-8, not lines.
    #[test]
    fn arbitrary_bytes_are_answered_or_ignored(input in proptest::collection::vec(any::<u8>(), 0..2_000)) {
        survive(&input)?;
    }

    /// Well-formed envelopes around ill-formed intentions, several in a row
    /// so one request can leave state for the next to trip over.
    #[test]
    fn arbitrary_requests_are_answered_in_protocol(requests in proptest::collection::vec(arb_request(), 1..12)) {
        let mut input = String::new();
        for request in requests {
            input.push_str(&request.to_string());
            input.push('\n');
        }
        survive(input.as_bytes())?;
    }
}
