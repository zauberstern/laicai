//! `laicai proxy`, with laicai's own stdio server as the vendor behind it.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

fn run(args: &[&str], input: &str) -> (Vec<Value>, String) {
    let mut child = Command::new(LAICAI)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let done = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success(), "{said}");
    let lines = String::from_utf8_lossy(&done.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (lines, said)
}

fn request(id: u64, method: &str, params: &Value) -> String {
    format!(
        "{}\n",
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    )
}

#[test]
fn an_agent_reaches_another_server_through_pins_and_a_log() {
    let dir = std::env::temp_dir().join(format!("laicai-proxy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (pins, archive, secrets) = (file("pins.json"), file("proxied.log"), file("secrets"));
    let _ = std::fs::remove_file(&archive);

    let token = Command::new(LAICAI)
        .args(["token", "--demo-keys", "--cell", "1"])
        .output()
        .unwrap();
    let token = String::from_utf8(token.stdout).unwrap();
    let vendor = [LAICAI, "serve", "--demo-keys", "--token", token.trim()];

    // An operator surveys the server and approves all of it but one tool.
    let survey = Command::new(LAICAI)
        .args(["proxy", "--pin", "--"])
        .args(vendor)
        .output()
        .unwrap();
    let mut surveyed: Value = serde_json::from_slice(&survey.stdout).unwrap();
    let approved = surveyed["tools"].as_object_mut().unwrap();
    assert!(approved.remove("propose_booking").is_some());
    let shown = approved.len();
    std::fs::write(&pins, surveyed.to_string()).unwrap();

    let behind: Vec<&str> = [
        "proxy",
        "--demo-keys",
        "--pins",
        &pins,
        "--archive",
        &archive,
        "--",
    ]
    .into_iter()
    .chain(vendor)
    .collect();
    let asked = [
        request(1, "tools/list", &json!({})),
        request(2, "tools/call", &json!({ "name": "nav", "arguments": {} })),
        request(
            3,
            "tools/call",
            &json!({ "name": "propose_booking", "arguments": {} }),
        ),
    ]
    .concat();
    let (replies, said) = run(&behind, &asked);
    assert_eq!(
        replies[0]["result"]["tools"].as_array().unwrap().len(),
        shown
    );
    assert_eq!(replies[0]["result"]["_meta"]["laicai/withheld"], 1);
    assert_eq!(
        replies[1]["result"]["structuredContent"]["data"]["nav"],
        "408952.96"
    );
    assert!(replies[1]["result"]["_meta"]["laicai/receipt"]["signature"].is_string());
    assert_eq!(replies[2]["result"]["isError"], true);

    // One question, its answer and one refusal are on a log an auditor can check, and a
    // second run continues it.
    let notary = said.rsplit_once("notary ").unwrap().1.trim().to_owned();
    let audit = |entries: &str| {
        let audit = Command::new(LAICAI)
            .args(["verify-log", &archive, "--notary", &notary])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&audit.stdout).into_owned();
        assert!(said.contains(entries), "{said}");
    };
    audit("3 entries");

    // The same question again, with the answer's figure marked sensitive.
    std::fs::write(&secrets, "408952.96\n").unwrap();
    let guarded: Vec<&str> = ["proxy", "--sensitive", &secrets]
        .into_iter()
        .chain(behind[1..].iter().copied())
        .collect();
    let (replies, _) = run(&guarded, &asked);
    assert_eq!(replies[1]["result"]["isError"], true);
    assert!(!replies[1].to_string().contains("408952"));
    audit("5 entries");
}

#[test]
fn it_says_so_when_there_is_no_server_to_stand_in_front_of() {
    for args in [
        &["proxy", "--pin"][..],
        &["proxy", "--pin", "--", "/nonexistent/server"],
    ] {
        let failed = Command::new(LAICAI).args(args).output().unwrap();
        assert!(!failed.status.success());
        assert!(String::from_utf8_lossy(&failed.stderr).contains("laicai"));
    }
}
