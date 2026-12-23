//! `laicai recheck`, on what laicai itself says a client is worth.

use std::io::Write as _;
use std::process::{Command as Process, Stdio};

use serde_json::{Value, json};

const PACK: &str = include_str!("../../../examples/recheck/pack.json");
const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

/// Runs the binary and returns whether it passed and what it said.
fn laicai(args: &[&str], input: &str) -> (bool, String) {
    let mut child = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that reads nothing may be gone before this is written.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let ran = child.wait_with_output().unwrap();
    let said = if ran.status.success() {
        ran.stdout
    } else {
        ran.stderr
    };
    (ran.status.success(), String::from_utf8(said).unwrap())
}

/// What the gateway answers when an agent asks what the family is worth.
fn nav() -> Value {
    let (_, token) = laicai(&["token", "--demo-keys", "--cell", "1"], "");
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "nav", "arguments": {}}});
    let office = format!("{EXAMPLES}/three-banks.json");
    let serve = ["serve", "--demo-keys", "--office", &office, "--token"];
    let (served, answer) = laicai(&[&serve[..], &[token.trim()]].concat(), &format!("{ask}\n"));
    assert!(served, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    answer["result"]["structuredContent"]["data"].clone()
}

/// Rechecks `pack` under the example's trust file.
fn recheck(name: &str, pack: &Value) -> (bool, String) {
    let path = std::env::temp_dir().join(format!("laicai-pack-{name}-{}", std::process::id()));
    std::fs::write(&path, pack.to_string()).unwrap();
    let trust = format!("{EXAMPLES}/recheck/trust.json");
    let done = laicai(&["recheck", path.to_str().unwrap(), "--trust", &trust], "");
    let _ = std::fs::remove_file(&path);
    done
}

#[test]
fn what_the_gateway_says_a_family_is_worth_is_what_its_banks_signed() {
    let said = nav();
    let mut pack: Value = serde_json::from_str(PACK).unwrap();
    let positions: Vec<Value> = said["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!({"isin": p["isin"], "value": p["value"]}))
        .collect();
    pack["claim"]["nav"] = said["nav"].clone();
    pack["claim"]["cash"] = said["cash"].clone();
    pack["claim"]["positions"] = json!(positions);
    let (confirmed, said) = recheck("gateway", &pack);
    assert!(confirmed, "{said}");
    assert!(said.contains("is worth 447229.96 EUR"), "{said}");
    assert!(said.contains("statement  Nordsee Privatbank"), "{said}");
}

#[test]
fn a_pack_that_does_not_hold_fails_the_command_and_says_why() {
    let mut pack: Value = serde_json::from_str(PACK).unwrap();
    pack["claim"]["nav"] = json!("447229.97");
    let (confirmed, said) = recheck("cent", &pack);
    assert!(!confirmed);
    assert!(
        said.contains("nav: claimed 447229.97 EUR, recomputed 447229.96 EUR"),
        "{said}"
    );
}

#[test]
fn a_verdict_is_never_on_less_than_was_asked() {
    let [pack, trust] = ["pack", "trust"].map(|name| format!("{EXAMPLES}/recheck/{name}.json"));
    let (pack, trust) = (pack.as_str(), trust.as_str());
    assert!(laicai(&["recheck", pack, "--trust", trust], "").0);
    for args in [
        &["recheck", pack, "no-such-pack", "--trust", trust][..],
        &["recheck", pack, "--trust", trust, "--trust", trust],
        &["recheck", pack, "--trust", trust, "--as-of", "2030-01-01"],
        &["recheck", pack, "--trust"],
        &["recheck", "--trust", trust],
        &["sign", "--demo-keys", pack, pack],
    ] {
        let (passed, said) = laicai(args, "");
        assert!(!passed, "{args:?}: {said}");
    }
}
