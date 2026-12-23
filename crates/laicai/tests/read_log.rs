//! What an auditor can read in an archive: who was told what.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

fn laicai(args: &[&str], stdin: &str) -> (bool, String, String) {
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
        .write_all(stdin.as_bytes())
        .unwrap();
    let done = child.wait_with_output().unwrap();
    (
        done.status.success(),
        String::from_utf8(done.stdout).unwrap(),
        String::from_utf8(done.stderr).unwrap(),
    )
}

#[test]
fn the_archive_says_who_asked_what_and_what_they_were_told() {
    let dir = std::env::temp_dir().join(format!("laicai-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("answers.log");
    let _ = std::fs::remove_file(&archive);
    let archive = archive.to_str().unwrap();

    // Two agents, for two clients, one after the other on one log.
    let mut notary = String::new();
    for (agent, cell, tools) in [("copilot", "1", "nav,transactions"), ("scribe", "2", "nav")] {
        let (_, token, _) = laicai(
            &[
                "token",
                "--demo-keys",
                "--cell",
                cell,
                "--agent",
                agent,
                "--tools",
                tools,
            ],
            "",
        );
        let ask = |name: &str, args: &Value| {
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": { "name": name, "arguments": args } })
            .to_string()
                + "\n"
        };
        let asked = ask("nav", &json!({})) + &ask("transactions", &json!({ "limit": 1 }));
        let (ok, _, said) = laicai(
            &[
                "serve",
                "--demo-keys",
                "--token",
                token.trim(),
                "--archive",
                archive,
            ],
            &asked,
        );
        assert!(ok, "{said}");
        notary = said
            .lines()
            .find_map(|l| l.split("notary ").nth(1))
            .unwrap()
            .to_owned();
    }

    let read = |more: &[&str]| -> Vec<Value> {
        let args = [&["read-log", archive, "--notary", &notary], more].concat();
        let (ok, out, said) = laicai(&args, "");
        assert!(ok, "{said}");
        out.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let all = read(&[]);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0]["agent"], "copilot");
    assert_eq!(all[0]["cell"], 1);
    assert_eq!(all[0]["tool"], "nav");
    assert_eq!(all[0]["answer"]["nav"], "408952.96");
    assert_eq!(all[1]["question"], r#"{"limit":1}"#);

    // What was refused names its asker as well.
    let scribe = read(&["--agent", "scribe"]);
    assert_eq!(scribe.len(), 2);
    assert_eq!(scribe[1]["event"], "refused");
    assert_eq!(scribe[1]["tool"], "transactions");
    assert_eq!(scribe[1]["question"], r#"{"limit":1}"#);
    assert_eq!(read(&["--cell", "1", "--tool", "nav"]).len(), 1);

    // Nothing is shown from a log the notary did not sign as it stands.
    let mut bytes = std::fs::read(archive).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(archive, bytes).unwrap();
    let (ok, out, _) = laicai(&["read-log", archive, "--notary", &notary], "");
    assert!(!ok && out.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
