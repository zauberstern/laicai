//! What a payment would complete among the client's payments before it:
//! shown to the reviewers, never told to the agent, the same after a
//! restart.

use laicai_book::Command;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::ADLER;
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

/// Fictional accounts with check digits that hold.
const STRANGER: &str = "GB82WEST12345698765432";
const ON_FILE: &str = "DE89370400440532013000";

/// An office with one client, who has cash at two banks and has promised
/// money to one holding, and these lines on their statements.
fn office_with(lines: &Value, pay_to: &str) -> String {
    json!({
        "laicai_office": 1, "as_of": "2026-01-02",
        "custodians": [{ "id": 1, "name": "Nordsee Privatbank" }, { "id": 2, "name": "Isarbank" }],
        "private_holdings": [
            { "id": 40, "name": "Kiefernweg Buyout Fonds III", "currency": "EUR", "pay_to": [ON_FILE] },
        ],
        "issuers": [], "instruments": [],
        "clients": [{
            "cell": 1, "name": "Familie Adler", "base": "EUR",
            "custody": [
                { "at": 1, "account": "NP-1", "cash": { "EUR": "50000.00" } },
                { "at": 2, "account": "IB-2", "cash": { "EUR": "50000.00" } },
            ],
            "commitments": [{ "to": 40, "committed": "300000.00" }],
            "transactions": lines,
            "documents": [{ "date": "2026-05-04", "text": format!(
                "Kapitalabruf. Kiefernweg Buyout Fonds III. Abrufbetrag: 9.000,00 EUR, \
                 zahlbar bis 15.05.2026. Zahlbar auf IBAN {pay_to}") }],
        }],
    })
    .to_string()
}

fn received(date: &str, at: u16, amount: &str, from: &str) -> Value {
    json!({ "date": date, "at": at, "received": amount, "currency": "EUR", "counterparty": from })
}

fn paid(date: &str, at: u16, amount: &str, to: &str) -> Value {
    json!({ "date": date, "at": at, "paid": amount, "currency": "EUR", "counterparty": to })
}

struct Run {
    file: String,
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
}

impl Run {
    fn with(lines: &Value, pay_to: &str) -> Run {
        Run::start(office_with(lines, pay_to), Vec::new(), Vec::new())
    }

    fn start(file: String, archive: Vec<u8>, mut journal: Vec<Command>) -> Run {
        let (world, setup) = office::load(&file).expect("the office loads");
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        gateway.resume_log(&archive).unwrap();
        journal.extend(gateway.resume_book(&setup, &journal).unwrap());
        Run {
            file,
            gateway,
            archive,
            journal,
        }
    }

    fn restart(mut self) -> Run {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
        Run::start(self.file, self.archive, self.journal)
    }

    /// Proposes the call the notice makes, from the bank `at`, and returns
    /// what the agent is told.
    fn propose(&mut self, id: u64, at: u16) -> Value {
        self.propose_on(id, at, true)
    }

    /// The same, with the notice as evidence or without.
    fn propose_on(&mut self, id: u64, at: u16, evidence: bool) -> Value {
        let listed = self.ask(Tool::Transactions, &json!({ "limit": 1 }));
        let mut plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document",
                  "arguments": { "document": listed["documents"][0]["document"] } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": at,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        if !evidence {
            let booking = plan["steps"][1]["arguments"].as_object_mut();
            booking.expect("arguments").remove("evidence");
        }
        let told = self.ask(Tool::RunPlan, &plan)["results"][0]["data"].clone();
        assert_eq!(told["status"], "reserved", "{told}");
        told
    }

    fn ask(&mut self, tool: Tool, args: &Value) -> Value {
        self.gateway.call(tool, args).expect("it is answered")["data"].clone()
    }

    /// Proposes a fee typed in, with no document behind it.
    fn propose_fee(&mut self, id: u64, at: u16, amount: &str) {
        let fee = json!({ "id": id, "custodian": at, "reading": {
            "kind": "fee", "amount": amount, "currency": "EUR", "effective": "2026-05-15" } });
        let told = self.ask(Tool::ProposeBooking, &fee);
        assert_eq!(told["status"], "reserved", "{told}");
    }

    fn completes(&self) -> Value {
        self.gateway.waiting(ADLER)[0]["completes"].clone()
    }

    /// The names of the shapes the reviewers are shown.
    fn shapes(&self) -> Vec<String> {
        let shapes = self.completes()["shapes"].clone();
        let shapes = shapes.as_array().cloned().unwrap_or_default();
        let name = |s: &Value| s["shape"].as_str().map(str::to_owned);
        shapes.iter().filter_map(name).collect()
    }
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

#[test]
fn a_reviewer_sees_which_payments_a_shape_is_made_of() {
    let lines = json!([
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    let completes = run.completes();
    assert_eq!(completes["all_payments_read"], true);
    let shape = &completes["shapes"][0];
    assert_eq!(shape["shape"], "gathering");
    let row = |date: &str, amount: &str, from: &str| {
        json!({ "date": date, "amount": amount, "currency": "EUR", "from": from,
                "to": "Familie Adler at Nordsee Privatbank" })
    };
    assert_eq!(
        shape["payments"],
        json!([
            row("2026-04-20", "4000.00", "Kunde A"),
            row("2026-04-22", "3000.00", "Kunde B"),
            row("2026-04-23", "2500.00", "Kunde C"),
        ])
    );
}

#[test]
fn money_that_would_come_back_to_a_stranger_is_a_loop() {
    // A stranger paid the client at one bank, the client moved it to the
    // other, and from there it is to go to the stranger.
    let lines = json!([
        received("2026-04-20", 1, "9000.00", STRANGER),
        paid("2026-04-21", 1, "9000.00", "IB-2"),
        received("2026-04-21", 2, "9000.00", "NP-1"),
    ]);
    let mut run = Run::with(&lines, "GB82 WEST 1234 5698 7654 32");
    run.propose(1, 2);
    assert_eq!(run.shapes(), ["loop"]);
    // The transfer between the client's own banks is on both statements
    // and is one payment.
    let payments = run.completes()["shapes"][0]["payments"].clone();
    assert_eq!(payments.as_array().map(Vec::len), Some(2), "{payments}");
    assert_eq!(payments[0]["from"], STRANGER);
    assert_eq!(payments[1]["to"], "Familie Adler at Isarbank");
}

#[test]
fn a_holding_that_calls_again_what_it_sent_back_is_not_a_loop() {
    let lines = json!([received("2026-04-20", 1, "9000.00", ON_FILE)]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    assert_eq!(run.completes(), Value::Null);
}

#[test]
fn one_source_through_both_banks_to_one_account_is_a_spread() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        paid("2026-04-22", 1, "9000.00", STRANGER),
    ]);
    let mut run = Run::with(&lines, STRANGER);
    run.propose(1, 2);
    assert_eq!(run.shapes(), ["spread"]);
}

#[test]
fn a_booked_call_is_one_of_the_payments_and_a_declined_one_is_not() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    for (post, shapes) in [(true, vec!["spread"]), (false, vec![])] {
        let mut run = Run::with(&lines, ON_FILE);
        run.propose(1, 1);
        assert_eq!(run.shapes(), [""; 0]);
        run.gateway.decide(1, &ben(), true, post).unwrap();
        run.propose(2, 2);
        assert_eq!(run.shapes(), shapes);
    }
}

#[test]
fn payments_long_before_the_latest_make_no_shape() {
    let lines = json!([
        received("2026-02-20", 1, "4000.00", "Kunde A"),
        received("2026-02-22", 1, "3000.00", "Kunde B"),
        received("2026-02-23", 1, "2500.00", "Kunde C"),
        paid("2026-04-23", 1, "1.00", "Kiosk"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    assert_eq!(run.completes(), Value::Null);
}

/// The two proposals differ in nothing but the client's past, and so the
/// agent must not be able to tell them apart.
#[test]
fn the_agent_is_told_nothing_of_a_shape() {
    let gathered = json!([
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
    ]);
    let plain = json!([received("2026-04-20", 1, "9500.00", "Kunde A")]);
    let mut some = Run::with(&gathered, ON_FILE);
    let mut none = Run::with(&plain, ON_FILE);
    let fee = json!({ "id": 1, "custodian": 1, "reading": {
        "kind": "fee", "amount": "9000.00", "currency": "EUR", "effective": "2026-05-15" } });
    // All of the answer: the receipt has hashes of what was logged before
    // it, and an agent can hash its guesses.
    let told = |run: &mut Run| run.gateway.call(Tool::ProposeBooking, &fee).unwrap();
    assert_eq!(told(&mut some), told(&mut none));
    assert_eq!(some.shapes(), ["gathering"]);
    assert_eq!(none.shapes(), [""; 0]);
    assert_eq!(some.gateway.take_archive(), none.gateway.take_archive());
    // Nor does it get any further by guessing at what a reviewer did.
    some.gateway.decide(1, &ben(), false, true).unwrap_err();
    none.gateway.decide(1, &ben(), false, true).unwrap();
    for (run, shown) in [(&mut some, true), (&mut none, false)] {
        let archive = run.gateway.take_archive();
        let decision = decisions(&archive).pop().expect("a decision");
        assert_eq!(decision["salt"].as_str().map(str::len), Some(32));
        assert_eq!(decision["completes"].is_object(), shown);
    }
}

/// What the log has on decisions.
fn decisions(archive: &[u8]) -> Vec<Value> {
    laicai_seal::archive::frames(archive)
        .filter_map(|frame| match frame.unwrap().1 {
            laicai_seal::archive::Frame::Entry { payload, .. } => {
                serde_json::from_slice::<Value>(payload).ok()
            }
            laicai_seal::archive::Frame::Head { .. } => None,
        })
        .filter(|event| event["event"] == "decision")
        .collect()
}

#[test]
fn a_payment_that_completes_a_shape_is_approved_as_reviewed_or_not_at_all() {
    let lines = json!([
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose_fee(1, 1, "9000.00");
    assert_eq!(run.shapes(), ["gathering"]);
    let mut run = run.restart();
    assert_eq!(run.shapes(), ["gathering"]);
    let refused = run.gateway.decide(1, &ben(), false, true).unwrap_err();
    assert!(refused.0.contains("`completes`"), "{}", refused.0);
    run.gateway.decide(1, &ben(), true, true).unwrap();

    let mut run = Run::with(&lines, ON_FILE);
    run.propose_fee(1, 1, "10.00");
    assert_eq!(run.completes(), Value::Null);
    run.gateway.decide(1, &ben(), false, true).unwrap();
}

#[test]
fn what_was_found_stays_when_later_payments_are_booked() {
    let mut lines = vec![
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
    ];
    let mut run = Run::with(&json!(lines), ON_FILE);
    run.propose(1, 1);
    let before = run.completes();
    run.archive.extend(run.gateway.take_archive());
    run.journal.extend(run.gateway.drain_commands());
    lines.push(received("2026-05-20", 1, "20000.00", "Kunde D"));
    let file = office_with(&json!(lines), ON_FILE);
    let run = Run::start(file, run.archive, run.journal);
    assert_eq!(run.completes(), before);
}

#[test]
fn the_window_is_thirty_whole_days_before_the_latest_statement_line() {
    for (latest, shapes) in [("2026-04-23", vec!["gathering"]), ("2026-04-24", vec![])] {
        let lines = json!([
            received("2026-03-24", 1, "4000.00", "Kunde A"),
            received("2026-03-24", 1, "3000.00", "Kunde B"),
            received("2026-03-24", 1, "2500.00", "Kunde C"),
            paid(latest, 1, "1.00", "Kiosk"),
            paid(latest, 1, "1.00", "Kiosk"),
        ]);
        let mut run = Run::with(&lines, ON_FILE);
        run.propose(1, 1);
        assert_eq!(run.shapes(), shapes, "{latest}");
    }
}

/// Whoever proposes says when a call is due, and the day could be one from
/// which nothing is in reach any more.
#[test]
fn a_booked_call_dated_far_off_hides_nothing() {
    let lines = json!([
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
        received("2026-04-23", 2, "9000.00", "Kunde A"),
    ]);
    for due in ["2099-01-01", "2001-01-01"] {
        let mut run = Run::with(&lines, ON_FILE);
        let call = json!({ "id": 1, "custodian": 1, "reading": {
            "kind": "capital_call", "fund": 40,
            "amount": "1.00", "currency": "EUR", "effective": due } });
        let told = run.ask(Tool::ProposeBooking, &call);
        assert_eq!(told["status"], "reserved", "{told}");
        run.gateway.decide(1, &ben(), true, true).unwrap();
        run.propose_fee(2, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{due}");
        run.gateway.decide(2, &ben(), true, false).unwrap();
        // And it is itself one of the payments, on whatever day it was due.
        run.propose(3, 2);
        assert_eq!(run.shapes(), ["spread"], "{due}");
    }
}

#[test]
fn a_call_with_no_document_says_that_no_loop_was_looked_for() {
    let lines = json!([received("2026-04-20", 1, "9000.00", STRANGER)]);
    let mut run = Run::with(&lines, STRANGER);
    run.propose_on(1, 1, false);
    let brief = &run.gateway.waiting(ADLER)[0];
    assert_eq!(brief["completes"], Value::Null);
    let said = "no document says where this is to be paid";
    assert_eq!(brief["loops_not_looked_for"], said);

    let mut run = Run::with(&lines, STRANGER);
    run.propose(1, 1);
    assert_eq!(run.shapes(), ["loop"]);
    assert!(run.gateway.waiting(ADLER)[0]["loops_not_looked_for"].is_null());

    let mut run = Run::with(&lines, "GB83 WEST 1234 5698 7654 32");
    run.propose(1, 1);
    let said = &run.gateway.waiting(ADLER)[0]["loops_not_looked_for"];
    assert_eq!(said, "the notice names an account that cannot be read");
}

#[test]
fn the_clients_own_account_is_theirs_however_it_is_written() {
    let lines = |own: &str| {
        json!([
            received("2026-04-20", 1, "9000.00", STRANGER),
            paid("2026-04-21", 1, "9000.00", own),
        ])
    };
    for (on_file, stated) in [("IB 2", "IB2"), ("IB2", "ib 2"), ("IB-2", "IB-2")] {
        let file = office_with(&lines(stated), STRANGER).replace(
            "\"account\":\"IB-2\"",
            &format!("\"account\":\"{on_file}\""),
        );
        let mut run = Run::start(file, Vec::new(), Vec::new());
        run.propose(1, 2);
        assert_eq!(run.shapes(), ["loop"], "{on_file} {stated}");
    }
}

#[test]
fn a_transfer_between_the_clients_banks_is_not_one_of_the_payers() {
    // Two payers and the client's own money: no gathering, though both
    // statements have a line for each transfer.
    let lines = json!([
        received("2026-04-20", 1, "3000.00", "Kunde A"),
        received("2026-04-21", 1, "3000.00", "Kunde B"),
        paid("2026-04-22", 1, "3000.00", "IB-2"),
        received("2026-04-22", 2, "3000.00", "NP-1"),
        paid("2026-04-23", 1, "3000.00", "IB-2"),
        received("2026-04-23", 2, "3000.00", "NP-1"),
        received("2026-04-23", 2, "3000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 2);
    assert_eq!(run.shapes(), [""; 0]);
}

#[test]
fn what_was_not_read_is_said_and_asks_nobody_to_tick_a_box() {
    // More accounts in the notice than are looked at.
    let accounts: Vec<String> = (0..17).map(iban).collect();
    let mut run = Run::with(&json!([]), &accounts.join(" IBAN "));
    run.propose(1, 1);
    let nothing = json!({ "shapes": [], "all_payments_read": false });
    assert_eq!(run.completes(), nothing);

    let mut run = Run::with(&json!([]), &accounts[..16].join(" IBAN "));
    run.propose(1, 1);
    assert_eq!(run.completes(), Value::Null);

    // More payments between the same few than the search may read.
    let mut lines = Vec::new();
    for i in 0..21_000 {
        lines.push(received(
            "2026-04-20",
            1,
            "0.01",
            &format!("Kunde {}", i % 7),
        ));
    }
    let mut run = Run::with(&json!(lines), ON_FILE);
    run.propose_fee(1, 1, "9000.00");
    assert_eq!(run.completes(), nothing);
    run.gateway.decide(1, &ben(), false, true).unwrap();
}

/// A German account number nobody has, with check digits that hold.
fn iban(n: u32) -> String {
    let account = format!("{:018}", 370_400_440_532_000_000_u64 + u64::from(n));
    let rest = format!("{account}131400")
        .bytes()
        .fold(0, |rest, b| (rest * 10 + u32::from(b - b'0')) % 97);
    format!("DE{:02}{account}", 98 - rest)
}
