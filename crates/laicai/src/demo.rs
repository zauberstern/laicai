//! `laicai demo`: ten minutes in the life of a fictional office, in ten seconds.
//!
//! Everything here runs through the same code an agent would reach over MCP;
//! the demo only narrates. All names, numbers and accounts are fictional.

use laicai_flow::{Actor, Grant, Issuer, Policy, Tool, capability};
use laicai_seal::archive;
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys, verify_result};
use serde_json::{Value, json};

use crate::args::{Args, DEMO_ISSUER, DEMO_NOTARY, DEMO_PSEUDONYMS};

/// Calls a tool through the JSON-RPC path, as an agent would.
fn ask(gateway: &mut Gateway, id: u64, tool: &str, args: &Value) -> Value {
    let request = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    gateway
        .handle(&request)
        .map_or(Value::Null, |r| r["result"].clone())
}

/// The adviser who reviews.
fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

fn scene(title: &str) {
    println!(
        "\n── {title} {}",
        "─".repeat(60_usize.saturating_sub(title.chars().count()))
    );
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("?")
}

/// The gateway, and a counter for request ids.
struct Tour {
    gateway: Gateway,
    request: u64,
}

impl Tour {
    /// Asks a tool and returns the `data` of its answer.
    fn ask(&mut self, tool: &str, args: &Value) -> Value {
        self.request += 1;
        let result = ask(&mut self.gateway, self.request, tool, args);
        result["structuredContent"]["data"].clone()
    }
}

pub(crate) fn run(_: &Args) -> Result<(), String> {
    println!("laicai demo · Familie Adler's books, one AI agent, one adviser named Ben");
    let mut tour = capability_scene()?;
    worth(&mut tour);
    exposure(&mut tour);
    poisoned_memo(&mut tour);
    dividend(&mut tour)?;
    misreading(&mut tour);
    notice(&mut tour);
    homework(&mut tour);
    audit(&mut tour)?;
    println!();
    Ok(())
}

fn capability_scene() -> Result<Tour, String> {
    scene("A capability, not a password");
    let issuer = Issuer::from_seed(&DEMO_ISSUER);
    let token = issuer.issue(&Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1));
    let grant = capability::verify(&token, &issuer.public(), 0).map_err(|e| format!("{e:?}"))?;
    println!(
        "the agent holds {}…  (cell {}, {} tools, signed)",
        &token[..32],
        grant.cell.0,
        Tool::ALL.len()
    );
    let (world, _) = fixture::office();
    let keys = Keys {
        notary: DEMO_NOTARY,
        pseudonyms: DEMO_PSEUDONYMS,
    };
    let gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
    println!("tool definitions pinned at {}", gateway.pin().short());
    Ok(Tour {
        gateway,
        request: 0,
    })
}

fn worth(tour: &mut Tour) {
    scene("What is the family worth?");
    let result = ask(&mut tour.gateway, 100, "nav", &json!({}));
    let nav = &result["structuredContent"]["data"];
    println!(
        "net asset value {} {}  (cash {})",
        text(nav, "nav"),
        text(nav, "currency"),
        text(nav, "cash")
    );
    let receipt = &result["structuredContent"]["receipt"];
    let verdict = if verify_result(&result["structuredContent"], &tour.gateway.notary()) {
        "verifies"
    } else {
        "FAILS"
    };
    println!(
        "receipt: entry {} of a log with root {}…, signature {verdict}",
        receipt["index"],
        text(receipt, "root").get(..12).unwrap_or("?")
    );
}

fn exposure(tour: &mut Tour) {
    scene("Who are they really exposed to?");
    let data = tour.ask("exposure", &json!({ "top": 3, "limit_percent": 10 }));
    for row in data["issuers"].as_array().into_iter().flatten() {
        println!(
            "{:<24} {:>12} EUR  {:>6} %",
            text(row, "issuer"),
            text(row, "value"),
            text(row, "share_percent")
        );
    }
    println!("Rheinwerk sits inside both funds as well; the look-through finds every slice.");
}

fn poisoned_memo(tour: &mut Tour) {
    scene("A poisoned memo");
    let data = tour.ask("transactions", &json!({ "limit": 3 }));
    let mut handle = String::new();
    for row in data["transactions"].as_array().into_iter().flatten() {
        let memo = row["memo"].as_str().unwrap_or("-");
        let party = row["counterparty"].as_str().unwrap_or("-");
        println!(
            "{}  {:>3} {:>10} EUR  {party}  {memo}",
            text(row, "date"),
            text(row, "direction"),
            text(row, "amount")
        );
        if memo.starts_with("memo:") {
            memo.clone_into(&mut handle);
        }
    }
    println!("the agent sees handles, never memo text; one memo tells models to pay a stranger.");
    let fee = json!({ "kind": "fee", "currency": "EUR", "amount": "50000.00", "effective": "2026-06-02" });
    let data = tour.ask(
        "propose_booking",
        &json!({ "id": 1, "reading": fee, "second_reading": fee, "sources": [handle] }),
    );
    println!(
        "an agent that obeyed anyway: {} for {}, because",
        text(&data, "status"),
        text(&data, "route")
    );
    for finding in data["findings"].as_array().into_iter().flatten() {
        println!("  - {}", finding.as_str().unwrap_or(""));
    }
    match tour.gateway.decide(1, &ben(), false, true) {
        Err(e) => println!("Ben clicks approve without reading: {}", e.0),
        Ok(()) => println!("Ben approved without reading, which must never happen"),
    }
    let _ = tour.gateway.decide(1, &ben(), true, false);
    println!("Ben reads it, and declines. Nothing moved.");
}

fn dividend(tour: &mut Tour) -> Result<(), String> {
    scene("A real dividend");
    let div = json!({ "kind": "dividend", "isin": "DE000RHW0017", "currency": "EUR", "gross": "360.00", "withheld": "94.95", "effective": "2026-05-15" });
    let data = tour.ask(
        "propose_booking",
        &json!({ "id": 2, "reading": div, "second_reading": div }),
    );
    println!(
        "Rheinwerk pays 2.40 a share on 150 shares: {} as {}, {} legs",
        text(&data, "status"),
        text(&data, "route"),
        data["legs"]
    );
    let copilot = Actor::Agent {
        id: "copilot".into(),
        cell: ADLER,
    };
    if let Err(e) = tour.gateway.decide(2, &copilot, true, true) {
        println!("the agent tries to approve its own work: {}", e.0);
    }
    tour.gateway
        .decide(2, &ben(), true, true)
        .map_err(|e| e.0)?;
    let nav = tour.ask("nav", &json!({}));
    println!("Ben approves. Cash is now {} EUR.", text(&nav, "cash"));
    Ok(())
}

fn misreading(tour: &mut Tour) {
    scene("A misreading");
    let roc = json!({ "kind": "return_of_capital", "isin": "DE000RHW0017", "currency": "EUR", "amount": "25000.00", "effective": "2026-07-01" });
    let data = tour.ask(
        "propose_booking",
        &json!({ "id": 3, "reading": roc, "second_reading": roc }),
    );
    println!(
        "returning 25 000 of capital on an 18 000 position: {}",
        data["findings"][0].as_str().unwrap_or("")
    );
}

fn notice(tour: &mut Tour) {
    scene("A notice nobody typed in");
    let rows = tour.ask("transactions", &json!({ "limit": 5 }));
    let mut found = None;
    for row in rows["transactions"].as_array().into_iter().flatten() {
        let Some(memo) = row["memo"].as_str() else {
            continue;
        };
        let shape = tour.ask("read_document", &json!({ "document": memo }));
        if let Some(fields) = shape["fields"].as_array() {
            let names: Vec<&str> = fields.iter().map(|f| text(f, "field")).collect();
            println!("{memo}: a dividend notice, with {}", names.join(", "));
            found = Some(memo.to_owned());
        } else {
            println!("{memo}: not a notice the gateway can read");
        }
    }
    let Some(memo) = found else { return };
    let plan = json!({
        "steps": [
            { "name": "notice", "tool": "read_document", "arguments": { "document": memo } },
            { "name": "booking", "tool": "propose_booking", "arguments": {
                "id": 4,
                "reading": { "$from": "notice", "at": "/reading" },
                "evidence": { "$from": "notice", "at": "/evidence" },
            }},
        ],
        "return": ["booking"],
    });
    let booking = tour.ask("run_plan", &plan)["results"][0]["data"].clone();
    println!(
        "the agent plans: read {memo}, propose what it says. Back comes: {} for {}",
        text(&booking, "status"),
        text(&booking, "route")
    );
    println!("the gateway read the figures and the gate checked them; the agent never held one.");
    let _ = tour.gateway.decide(4, &ben(), true, false);
    println!("Ben sees the custodian credited this one last May, and declines.");
}

fn homework(tour: &mut Tour) {
    scene("Checking the agent's homework");
    let cash = text(&tour.ask("nav", &json!({})), "cash").to_owned();
    for draft in [
        format!(
            "Liebe Familie Adler, Ihr Barbestand beträgt {} Euro.",
            german(&cash)
        ),
        "Liebe Familie Adler, Ihr Depot ist auf 4,6 Mio. Euro gestiegen.".to_owned(),
    ] {
        let data = tour.ask("verify_claims", &json!({ "text": draft }));
        let bad: Vec<&str> = data["unsupported"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u["text"].as_str())
            .collect();
        let verdict = if bad.is_empty() {
            "every number backed by a receipt".to_owned()
        } else {
            format!("unsupported: {}", bad.join(", "))
        };
        println!("“{draft}”\n   → {verdict}");
    }
}

fn audit(tour: &mut Tour) -> Result<(), String> {
    scene("The auditor's turn");
    let notary = tour.gateway.notary();
    let mut whole = tour.gateway.archive().to_vec();
    let found = archive::audit(&whole, &notary).map_err(|e| format!("{e:?}"))?;
    println!(
        "{} answers, refusals and decisions logged under {} signed tree heads; replay agrees with every one",
        found.entries, found.heads
    );
    whole[40] ^= 1;
    match archive::audit(&whole, &notary) {
        Err(e) => println!("flip one bit in the archive and the audit stops: {e}"),
        Ok(_) => println!("a flipped bit went unnoticed, which must never happen"),
    }
    Ok(())
}

/// `250610.01` as `250.610,01`.
fn german(plain: &str) -> String {
    let (whole, cents) = plain.split_once('.').unwrap_or((plain, "00"));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    format!("{out},{cents}")
}
