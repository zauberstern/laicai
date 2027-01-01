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

    fn completes(&mut self) -> Value {
        self.gateway.show(ADLER, "ben")[0]["completes"].clone()
    }

    /// The names of the shapes the reviewers are shown.
    fn shapes(&mut self) -> Vec<String> {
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
    // Nothing is said of what is not there.
    assert!(shape["and_earlier_ones"].is_null());
    assert!(shape["others_like_it"].is_null());
    assert!(run.gateway.waiting(ADLER)[0]["payments_that_name_nobody"].is_null());

    // Without the notice the call still goes to the holding.
    let mut run = Run::with(&lines, ON_FILE);
    run.propose_on(1, 1, false);
    assert_eq!(run.shapes(), ["gathering"]);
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
    // What went between the client's own banks is no part of it.
    let payments = run.completes()["shapes"][0]["payments"].clone();
    assert_eq!(payments.as_array().map(Vec::len), Some(1), "{payments}");
    assert_eq!(payments[0]["from"], STRANGER);
    assert_eq!(payments[0]["to"], "Familie Adler at Nordsee Privatbank");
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

    // What a stranger is paid says nothing of what the holding is paid,
    // though a call that was paid may have been made again with another
    // account in it.
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        paid("2026-04-22", 1, "9000.00", ON_FILE),
    ]);
    let mut run = Run::with(&lines, STRANGER);
    run.propose(1, 2);
    assert_eq!(run.shapes(), [""; 0]);
    let before = &run.completes()["paid_before"]["payments"];
    assert_eq!(before[0]["date"], "2026-04-22");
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
    // It sees how much is logged, so being asked to look is not logged by
    // itself: the decision says that it took asking.
    some.gateway.decide(1, &ben(), false, true).unwrap_err();
    assert_eq!(decisions(&some.gateway.take_archive()).len(), 0);
    some.gateway.decide(1, &ben(), true, true).unwrap();
    none.gateway.decide(1, &ben(), true, true).unwrap();
    for (run, shown) in [(&mut some, true), (&mut none, false)] {
        let archive = run.gateway.take_archive();
        let decisions = decisions(&archive);
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0]["salt"].as_str().map(str::len), Some(32));
        assert_eq!(decisions[0]["completes"].is_object(), shown);
        assert_eq!(decisions[0]["approved_unread_by"] == json!(["ben"]), shown);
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
    lines.push(received("2026-06-20", 1, "20000.00", "Kunde D"));
    let file = office_with(&json!(lines), ON_FILE);
    let mut run = Run::start(file, run.archive, run.journal);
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
        assert_eq!(run.shapes(), ["gathering", "spread"], "{due}");
    }
}

#[test]
fn a_call_with_no_document_says_that_no_loop_was_looked_for() {
    let lines = json!([received("2026-04-20", 1, "9000.00", STRANGER)]);
    let mut run = Run::with(&lines, STRANGER);
    let typed = json!({ "id": 1, "custodian": 1, "reading": {
        "kind": "capital_call", "fund": 40,
        "amount": "9000.00", "currency": "EUR", "effective": "2026-05-15" } });
    assert_eq!(run.ask(Tool::ProposeBooking, &typed)["status"], "reserved");
    let brief = &run.gateway.waiting(ADLER)[0];
    assert_eq!(brief["completes"], Value::Null);
    let said = "no document says where this is to be paid";
    assert_eq!(brief["loops_not_looked_for"], said);

    // A plan read the notice, whether or not the agent says so.
    for evidence in [true, false] {
        let mut run = Run::with(&lines, STRANGER);
        run.propose_on(1, 1, evidence);
        assert_eq!(run.shapes(), ["loop"]);
        assert!(run.gateway.waiting(ADLER)[0]["loops_not_looked_for"].is_null());
    }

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

/// The client is one party. Which of their banks money came to and which it
/// leaves by is the agent's choice, and so is what goes between them.
#[test]
fn money_in_at_one_bank_and_out_at_another_is_followed() {
    let transfer = [
        paid("2026-04-22", 1, "9000.00", "IB-2"),
        received("2026-04-23", 2, "9000.00", "NP-1"),
    ];
    let gathered = [
        ("Kunde A", "2500.00"),
        ("Kunde B", "2000.00"),
        ("Kunde C", "4500.00"),
    ];
    for on_statements in [
        &transfer[..0],
        &transfer[..1],
        &transfer[1..],
        &transfer[..],
    ] {
        for at in [1, 2] {
            let mut lines = vec![received("2026-04-20", 1, "9000.00", STRANGER)];
            lines.extend_from_slice(on_statements);
            let mut run = Run::with(&json!(lines), STRANGER);
            run.propose(1, at);
            assert_eq!(run.shapes(), ["loop"], "{lines:?}");

            let from = |(who, amount): &(&str, &str)| received("2026-04-20", 1, amount, who);
            let mut lines: Vec<Value> = gathered.iter().map(from).collect();
            lines.extend_from_slice(on_statements);
            let mut run = Run::with(&json!(lines), ON_FILE);
            run.propose(1, at);
            assert_eq!(run.shapes(), ["gathering"], "{lines:?}");
            // The transfer makes up for nobody who did not pay.
            lines.remove(2);
            let mut run = Run::with(&json!(lines), ON_FILE);
            run.propose(1, at);
            assert_eq!(run.shapes(), [""; 0], "{lines:?}");
        }
    }
}

/// Anybody can write the client's account beside their own name.
#[test]
fn a_payer_who_names_the_clients_account_is_still_the_payer() {
    for (beside, shapes) in [
        ("Kunde, auf Konto NP-1", vec!["gathering"]),
        ("Kunde, auf Konto IB-2", vec!["gathering"]),
        ("Familie Adler, Konto IB-2", vec![]),
        ("Konto NP-1", vec![]),
        ("Konto IB-2", vec![]),
    ] {
        let lines: Vec<Value> = ["A", "B", "C"]
            .iter()
            .map(|who| {
                let named = beside.replace("Kunde", &format!("Kunde {who}"));
                received("2026-04-20", 1, "3000.00", &named)
            })
            .collect();
        let mut run = Run::with(&json!(lines), ON_FILE);
        run.propose(1, 1);
        assert_eq!(run.shapes(), shapes, "{beside}");
    }
}

#[test]
fn an_account_that_begins_as_another_does_is_not_that_one() {
    for (who, shapes) in [("NP-1-2", vec![]), ("NP-1-7", vec!["gathering"])] {
        let lines = json!([
            received("2026-04-20", 1, "3000.00", "Kunde A"),
            received("2026-04-20", 1, "3000.00", "Kunde B"),
            received("2026-04-20", 1, "3000.00", who),
        ]);
        let file = office_with(&lines, ON_FILE).replace("IB-2", "NP-1-2");
        let mut run = Run::start(file, Vec::new(), Vec::new());
        run.propose(1, 1);
        assert_eq!(run.shapes(), shapes, "{who}");
    }
}

#[test]
fn an_account_in_a_line_is_found_however_it_is_written() {
    for written in [
        "GB82-WEST-1234-5698-7654-32",
        "Max Muster, IBAN gb82 west 1234 5698 7654 32",
    ] {
        let lines = json!([received("2026-04-20", 1, "9000.00", written)]);
        let mut run = Run::with(&lines, STRANGER);
        run.propose(1, 1);
        assert_eq!(run.shapes(), ["loop"], "{written}");
        assert_eq!(run.completes()["shapes"][0]["payments"][0]["from"], written);
    }
}

#[test]
fn payments_that_name_nobody_are_counted_for_the_reviewer() {
    let nameless =
        |date: &str| json!({ "date": date, "at": 1, "received": "3000.00", "currency": "EUR" });
    let lines = json!([
        nameless("2026-01-20"),
        nameless("2026-04-20"),
        nameless("2026-04-21"),
        received("2026-04-22", 1, "3000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    let brief = &run.gateway.waiting(ADLER)[0];
    assert_eq!(brief["completes"], Value::Null);
    assert_eq!(brief["payments_that_name_nobody"], 2);
}

/// Whoever proposes decides when, and could propose both halves of a shape
/// before either is booked.
#[test]
fn two_calls_that_wait_together_show_the_shape_they_make_together() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    run.propose(2, 2);
    let mut run = run.restart();
    for waiting in run.gateway.show(ADLER, "ben") {
        let shape = &waiting["completes"]["shapes"][0];
        assert_eq!(shape["shape"], "spread", "{waiting}");
        let waits = |p: &&Value| p["waits_too"] == true;
        let payments = shape["payments"].as_array().unwrap();
        assert_eq!(payments.iter().filter(waits).count(), 1);
    }
    run.gateway.decide(1, &ben(), true, true).unwrap();
    assert_eq!(run.shapes(), ["spread"]);

    // Once one is declined there is nothing left of it.
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    run.propose(2, 2);
    run.gateway.decide(1, &ben(), true, false).unwrap();
    assert_eq!(run.completes(), Value::Null);
}

#[test]
fn holdings_that_share_an_account_are_one() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        paid("2026-04-21", 1, "9000.00", ON_FILE),
    ]);
    // The call is on 40, by the account only it has; the line on 39's.
    let file = office_with(&lines, STRANGER).replace(
        "\"private_holdings\":[",
        &format!("\"private_holdings\":[{{\"id\":39,\"name\":\"Lindenhof\",\"currency\":\"EUR\",\"pay_to\":[\"{ON_FILE}\"]}},"),
    );
    let both = format!("\"pay_to\":[\"{ON_FILE}\",\"{STRANGER}\"]");
    let at = file.rfind(&format!("\"pay_to\":[\"{ON_FILE}\"]")).unwrap();
    let end = at + format!("\"pay_to\":[\"{ON_FILE}\"]").len();
    let file = format!("{}{both}{}", &file[..at], &file[end..]);
    let mut run = Run::start(file, Vec::new(), Vec::new());
    run.propose(1, 2);
    assert_eq!(run.shapes(), ["spread"]);
}

#[test]
fn what_was_not_read_is_said_and_has_to_be_looked_at() {
    // A notice may name any number of accounts the client never dealt with
    // and hides nothing by it.
    let accounts: Vec<String> = (0..40).map(iban).collect();
    let strange = format!("{} IBAN {STRANGER}", accounts.join(" IBAN "));
    let mut lines = vec![received("2026-04-20", 1, "9000.00", STRANGER)];
    let mut run = Run::with(&json!(lines), &strange);
    run.propose(1, 1);
    assert_eq!(run.shapes(), ["loop"]);
    assert_eq!(run.completes()["all_payments_read"], true);

    // With more than sixteen it did deal with, not all are looked at.
    let nothing = json!({ "shapes": [], "all_payments_read": false });
    for (n, completes) in [(16, Value::Null), (17, nothing.clone())] {
        lines.clear();
        lines.extend(
            accounts[..n]
                .iter()
                .map(|a| paid("2026-04-20", 1, "1.00", a)),
        );
        let mut run = Run::with(&json!(lines), &accounts[..n].join(" IBAN "));
        run.propose(1, 1);
        assert_eq!(run.completes(), completes, "{n}");
    }

    // More payments than the search may read.
    lines.clear();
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
    run.gateway.decide(1, &ben(), false, true).unwrap_err();
    run.gateway.decide(1, &ben(), true, true).unwrap();
}

#[test]
fn a_long_shape_is_shown_by_its_latest_payments() {
    let lines: Vec<Value> = (0..60)
        .map(|i| received("2026-04-20", 1, "1.00", &format!("Kunde {i}")))
        .collect();
    let mut run = Run::with(&json!(lines), ON_FILE);
    run.propose_fee(1, 1, "60.00");
    let shape = &run.completes()["shapes"][0];
    assert_eq!(shape["and_earlier_ones"], 10);
    let payments = shape["payments"].as_array().unwrap();
    assert_eq!(
        (payments.len(), &payments[49]["from"]),
        (50, &json!("Kunde 59"))
    );
}

/// The book has a call as paid to the holding. Where its notice wanted the
/// money is known from the proposal, also after a restart.
#[test]
fn a_booked_call_counts_as_paid_to_where_its_notice_said() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    for named in [STRANGER.to_owned(), format!("{STRANGER} IBAN {}", iban(1))] {
        let mut run = Run::with(&lines, &named);
        run.propose(1, 1);
        run.propose(2, 2);
        for waiting in run.gateway.show(ADLER, "ben") {
            assert_eq!(waiting["completes"]["shapes"][0]["shape"], "spread");
        }
        run.gateway.decide(1, &ben(), true, true).unwrap();
        let anna = Actor::Human {
            id: "anna".into(),
            cells: vec![ADLER],
        };
        run.gateway.show(ADLER, "anna");
        run.gateway.decide(1, &anna, true, true).unwrap();
        // One for each account it could have gone to.
        let spreads = vec!["spread"; named.matches("IBAN").count() + 1];
        assert_eq!(run.shapes(), spreads);
        assert_eq!(run.restart().shapes(), spreads);
    }
}

#[test]
fn a_cent_that_goes_round_hides_nothing() {
    for cent_on in ["2026-04-19", "2026-04-21"] {
        let lines = json!([
            received("2026-04-20", 1, "9000.00", STRANGER),
            received(cent_on, 2, "0.01", STRANGER),
        ]);
        let mut run = Run::with(&lines, STRANGER);
        run.propose(1, 2);
        let shapes = run.completes()["shapes"].clone();
        let shapes = shapes.as_array().unwrap();
        let large = |s: &Value| s["payments"][0]["amount"] == "9000.00";
        assert!(shapes.iter().any(large), "{shapes:?}");
    }

    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        received("2026-04-21", 1, "0.01", "Kunde B"),
        received("2026-04-21", 2, "0.01", "Kunde B"),
        paid("2026-04-22", 1, "9000.00", STRANGER),
    ]);
    let mut run = Run::with(&lines, STRANGER);
    run.propose(1, 2);
    let shapes = run.completes()["shapes"].clone();
    let shapes = shapes.as_array().unwrap();
    assert!(
        shapes
            .iter()
            .any(|s| s["payments"][0]["amount"] == "9000.00")
    );
    assert_eq!(shapes[0]["others_like_it"], 1);
}

#[test]
fn holdings_joined_by_a_third_are_one() {
    let (a, b) = (iban(1), iban(2));
    let holding = |id: u32, accounts: &[&String]| json!({ "id": id, "name": format!("Fonds {id}"), "currency": "EUR", "pay_to": accounts });
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        paid("2026-04-21", 1, "9000.00", &b),
    ]);
    let mut file: Value = serde_json::from_str(&office_with(&lines, &a)).unwrap();
    let kiefernweg = json!({ "id": 40, "name": "Kiefernweg Buyout Fonds III",
                             "currency": "EUR", "pay_to": [&a, &b] });
    file["private_holdings"] = json!([holding(38, &[&a]), holding(39, &[&b]), kiefernweg]);
    let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
    run.propose(1, 2);
    assert_eq!(run.shapes(), ["spread"]);
}

/// A German account number nobody has, with check digits that hold.
fn iban(n: u32) -> String {
    let account = format!("{:018}", 370_400_440_532_000_000_u64 + u64::from(n));
    let rest = format!("{account}131400")
        .bytes()
        .fold(0, |rest, b| (rest * 10 + u32::from(b - b'0')) % 97);
    format!("DE{:02}{account}", 98 - rest)
}

/// Banks send statements late. What was booked in between was made on some
/// day of the gap and is in the window that ends with it.
#[test]
fn what_was_booked_before_the_statements_went_on_is_still_seen() {
    let kiosk = paid("2026-03-01", 1, "1.00", "Kiosk");
    let onwards = paid("2026-04-21", 1, "9000.00", STRANGER);
    // Booked before the statement that has the next payment, or after it.
    let both = [kiosk, onwards];
    statements_and_the_queue(&both[..1], &both);
    statements_and_the_queue(&both, &both);
    // Many banks list the newest first.
    let [kiosk, onwards] = both;
    let both = [onwards, kiosk];
    statements_and_the_queue(&both, &both);
}

/// Two payments from the holding are booked while the statements are
/// `before`, and a call is proposed when they are `after`.
fn statements_and_the_queue(before: &[Value], after: &[Value]) {
    let mut run = Run::with(&json!(before), STRANGER);
    for (id, at) in [(1, 1), (2, 2)] {
        let back = json!({ "id": id, "custodian": at, "reading": {
            "kind": "distribution", "fund": 40, "amount": "9000.00", "recallable": "0.00", "currency": "EUR",
            "effective": "2026-04-18" } });
        let told = run.ask(Tool::ProposeBooking, &back);
        assert_eq!(told["status"], "reserved", "{told}");
        run.gateway.show(ADLER, "ben");
        run.gateway.decide(id, &ben(), true, true).unwrap();
    }
    run.archive.extend(run.gateway.take_archive());
    run.journal.extend(run.gateway.drain_commands());
    let file = office_with(&json!(after), STRANGER);
    let mut run = Run::start(file, run.archive, run.journal);
    run.propose(3, 2);
    assert_eq!(run.shapes(), ["spread"]);
}

#[test]
fn a_smaller_loop_in_any_currency_does_not_hide_a_larger_one() {
    let dollar = json!({ "date": "2026-04-19", "at": 2, "received": "0.01", "currency": "USD",
                         "counterparty": STRANGER });
    for decoy in [dollar, received("2026-04-19", 2, "499.99", STRANGER)] {
        let lines = json!([decoy, received("2026-04-20", 1, "9000.00", STRANGER)]);
        let mut file: Value = serde_json::from_str(&office_with(&lines, STRANGER)).unwrap();
        file["clients"][0]["custody"][1]["cash"]["USD"] = json!("100.00");
        let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
        run.propose(1, 2);
        let shapes = run.completes()["shapes"].clone();
        let shapes = shapes.as_array().unwrap();
        let large = |s: &Value| s["payments"][0]["amount"] == "9000.00";
        assert!(shapes.iter().any(large), "{shapes:?}");
    }
}

/// The agent can propose another payment after a person looked and before
/// they decide. They have not seen what the two make together.
#[test]
fn an_approval_counts_for_the_shape_that_was_listed_and_no_other() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose(1, 1);
    assert_eq!(run.shapes(), [""; 0]);
    run.propose(2, 2);
    let refused = run.gateway.decide(1, &ben(), true, true).unwrap_err();
    assert!(refused.0.contains("look at `completes`"), "{refused:?}");
    assert_eq!(run.shapes(), ["spread"]);
    run.gateway.decide(1, &ben(), true, true).unwrap();
    // Whoever says no need not have looked.
    run.gateway.decide(2, &ben(), false, false).unwrap();
}

#[test]
fn money_passed_on_the_same_day_is_followed_in_whatever_order_the_file_has_it() {
    let lines = [
        received("2026-04-20", 1, "9000.00", STRANGER),
        paid("2026-04-20", 1, "9000.00", "IB-2"),
    ];
    for (first, second) in [(0, 1), (1, 0)] {
        let mut run = Run::with(&json!([lines[first], lines[second]]), STRANGER);
        run.propose(1, 2);
        assert_eq!(run.shapes(), ["loop"]);
    }
    // In from one by both banks, and out to another by one of them.
    let lines = [
        paid("2026-04-20", 2, "9000.00", STRANGER),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
        received("2026-04-20", 1, "9000.00", "Kunde A"),
    ];
    let mut run = Run::with(&json!(lines), STRANGER);
    run.propose(1, 1);
    assert_eq!(run.shapes(), ["spread"]);
}

#[test]
fn an_account_beside_others_in_a_line_is_found() {
    let two = format!("Muster IBAN {STRANGER} fuer {}", iban(5));
    for (from, own) in [
        (two.as_str(), "IB-2"),
        (STRANGER, "Familie Adler, Konto IB-2"),
    ] {
        let lines = json!([
            received("2026-04-20", 1, "9000.00", from),
            paid("2026-04-21", 1, "9000.00", own),
        ]);
        let mut run = Run::with(&lines, STRANGER);
        run.propose(1, 2);
        assert_eq!(run.shapes(), ["loop"], "{from}, {own}");
    }
}

/// Whoever holds an entry's hash could try guesses at what is in it.
#[test]
fn no_two_decisions_have_a_salt_that_can_be_guessed() {
    let mut run = Run::with(&json!([]), ON_FILE);
    for id in [1, 2] {
        run.propose_fee(id, 1, "10.00");
        run.gateway.show(ADLER, "ben");
        run.gateway.decide(id, &ben(), true, true).unwrap();
    }
    let mine = decisions(&run.gateway.take_archive());
    let (world, setup) = office::load(&run.file).unwrap();
    let other = Keys {
        notary: [1; 32],
        pseudonyms: [3; 32],
    };
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    run.gateway = Gateway::new(world, grant, Policy::shipped(), &other);
    run.gateway.resume_book(&setup, &[]).unwrap();
    run.propose_fee(1, 1, "10.00");
    run.gateway.decide(1, &ben(), true, true).unwrap();
    let theirs = decisions(&run.gateway.take_archive());
    let salts = [&mine[0]["salt"], &mine[1]["salt"], &theirs[0]["salt"]];
    assert!(salts.iter().all(|s| s.is_string()), "{salts:?}");
    assert!(salts[0] != salts[1] && salts[0] != salts[2], "{salts:?}");
}

#[test]
fn a_transfer_between_the_clients_banks_hides_no_gathering_however_it_is_worded() {
    for words in [
        "IB-2",
        "Umbuchung IB-2",
        "Übertrag von Konto IB-2",
        "Familie Adler, Isarbank, IB-2",
        "Umbuchung/IB-2",
        "Kto.IB-2",
        "Familie Adler",
        "Übertrag Familie Adler, Isarbank",
        "Familie Adler, IBAN GB82WEST12345698765432",
        "Familie Adler, Konto IB-2, IBAN GB82WEST12345698765432",
        "Umbuchung-IB-2",
        "IB-2-EUR",
    ] {
        let lines = json!([
            received("2026-04-18", 2, "3000.00", "Kunde A"),
            received("2026-04-18", 2, "3000.00", "Kunde B"),
            received("2026-04-18", 2, "3000.00", "Kunde C"),
            received("2026-04-20", 1, "4500.00", words),
            received("2026-04-20", 1, "4500.00", words),
        ]);
        let mut run = Run::with(&lines, ON_FILE);
        run.propose_fee(1, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{words}");
    }
}

#[test]
fn money_gathered_on_one_day_is_seen_in_whatever_order_the_file_has_it() {
    let lines = [
        received("2026-04-20", 1, "4500.00", "Kunde A"),
        received("2026-04-20", 1, "4500.00", "Kunde B"),
        received("2026-04-20", 1, "3000.00", "Kunde C"),
        received("2026-04-20", 1, "100.00", "Kunde A"),
    ];
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 3, 0, 1], [1, 3, 2, 0]] {
        let mut run = Run::with(&json!(order.map(|n| &lines[n])), ON_FILE);
        run.propose(1, 1);
        assert!(run.shapes().contains(&"gathering".into()), "{order:?}");
    }
}

#[test]
fn money_from_the_queue_is_gathered_wherever_it_was_in_the_window() {
    let sent_back = json!({ "id": 1, "custodian": 1, "reading": {
        "kind": "distribution", "fund": 40, "amount": "3000.00", "recallable": "0.00",
        "currency": "EUR", "effective": "2026-04-21" } });
    // Last of all it makes three with the latest two, and first of all it
    // hides nothing that came after it.
    for others in [
        vec![("Kunde A", "4500.00"), ("Kunde B", "4500.00")],
        vec![("Kunde A", "3000.00"), ("Kunde B", "3000.00")],
    ] {
        let lines: Vec<Value> = others
            .iter()
            .map(|(who, amount)| received("2026-04-20", 1, amount, who))
            .collect();
        let mut run = Run::with(&json!(lines), ON_FILE);
        run.ask(Tool::ProposeBooking, &sent_back);
        run.gateway.decide(1, &ben(), true, true).unwrap();
        run.propose_fee(2, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{others:?}");
    }
}

#[test]
fn an_approval_counts_for_what_that_person_was_shown() {
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    let anna = Actor::Human {
        id: "anna".into(),
        cells: vec![ADLER],
    };
    run.propose(1, 1);
    assert!(run.gateway.show(ADLER, "anna")[0]["completes"].is_null());
    run.propose(2, 2);
    assert_eq!(run.shapes(), ["spread"], "ben is shown it");
    let refused = run.gateway.decide(1, &anna, true, true).unwrap_err();
    assert!(refused.0.contains("completes"), "{refused:?}");
    run.gateway.show(ADLER, "anna");
    run.gateway.decide(1, &anna, true, true).unwrap();
}

#[test]
fn a_payer_whose_number_ends_in_the_clients_is_still_the_payer() {
    for apart in ["/", ".", " ", ""] {
        let lines: Vec<Value> = ["100200", "100300", "100400"]
            .iter()
            .map(|bank| received("2026-04-20", 1, "3000.00", &format!("{bank}{apart}4711")))
            .collect();
        let file = office_with(&json!(lines), ON_FILE).replace("IB-2", "4711");
        let mut run = Run::start(file, Vec::new(), Vec::new());
        run.propose(1, 1);
        assert_eq!(run.shapes(), ["gathering"], "{apart:?}");
    }
}

/// Lines that may be transfers or payments, and money from the queue, mixed.
#[test]
fn what_is_uncertain_hides_no_gathering_whatever_it_is_beside() {
    let moved = || received("2026-04-20", 1, "4500.00", "Umbuchung IB-2");
    let tenants = |after: &str| -> Vec<Value> {
        [
            ("5", "68210501700012345678"),
            ("6", "GB82WEST12345698765432"),
            ("7", "x"),
        ]
        .iter()
        .map(|(who, account)| {
            let from = format!("Mieter {who}, {account}{after}");
            received("2026-04-18", 1, "3000.00", &from)
        })
        .collect()
    };
    for after in ["", ", fuer Familie Adler", ", auf Konto NP-1"] {
        let mut lines = tenants(after);
        lines.extend([moved(), moved()]);
        let mut run = Run::with(&json!(lines), ON_FILE);
        run.propose_fee(1, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{after}");
    }

    let sent_back = |amount: &str| {
        json!({ "id": 1, "custodian": 1, "reading": {
            "kind": "distribution", "fund": 40, "amount": amount, "recallable": "0.00",
            "currency": "EUR", "effective": "2026-04-19" } })
    };
    let [a, b] = ["Kunde A", "Kunde B"].map(|who| received("2026-04-18", 1, "4500.00", who));
    let last = received("2026-04-21", 1, "4500.00", "Kunde A");
    let little = received("2026-04-20", 1, "100.00", "Kunde B");
    for (lines, back) in [
        (json!([a, b, moved(), moved()]), "3000.00"),
        (json!([a, little, last]), "4500.00"),
    ] {
        let mut run = Run::with(&lines, ON_FILE);
        run.ask(Tool::ProposeBooking, &sent_back(back));
        run.gateway.decide(1, &ben(), true, true).unwrap();
        run.propose_fee(2, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{lines}");
    }
}

/// A gathering is of three payers, small payments, and as much as is paid.
#[test]
fn what_is_uncertain_makes_no_gathering_of_too_little() {
    let own = |amount: &str, who: &str| received("2026-04-20", 1, amount, who);
    for lines in [
        // Two payers.
        json!([
            own("4500.00", "Kunde A"),
            own("4500.00", "Kunde B, auf Konto NP-1")
        ]),
        // Too little.
        json!([
            own("3000.00", "Kunde A"),
            own("3000.00", "Kunde B"),
            own("2999.99", "Umbuchung IB-2")
        ]),
        // One too large to be a part.
        json!([
            own("4500.00", "Kunde A"),
            own("4400.00", "Kunde B"),
            own("4500.01", "Umbuchung IB-2")
        ]),
        // Covered by later ones.
        json!([
            received("2026-04-10", 1, "3000.00", "Kunde C"),
            own("4500.00", "Kunde A"),
            own("4500.00", "Kunde B"),
        ]),
        json!([
            received("2026-04-10", 1, "3000.00", "Umbuchung IB-2"),
            own("4500.00", "Kunde A"),
            own("4500.00", "Kunde B"),
        ]),
    ] {
        let mut run = Run::with(&lines, ON_FILE);
        run.propose_fee(1, 1, "9000.00");
        assert!(run.completes().is_null(), "{lines}");
    }
}

#[test]
fn a_line_that_names_the_account_it_is_on_is_no_transfer() {
    let own = |who: &str| received("2026-04-20", 1, "3000.00", who);
    for who in ["Familie Adler, Konto NP-1", "NP-1"] {
        let lines = json!([own("Kunde A"), own("Kunde B"), own(who)]);
        let mut run = Run::with(&lines, ON_FILE);
        run.propose(1, 1);
        assert_eq!(run.shapes(), ["gathering"], "{who}");
    }
}

#[test]
fn a_client_is_known_however_a_bank_spells_them() {
    for name in [
        "Familie Müller",
        "FAMILIE MUELLER",
        "Müller, Familie",
        "Übertrag Familie Mu\u{308}ller",
    ] {
        let lines = json!([
            received("2026-04-18", 1, "3000.00", "Kunde A"),
            received("2026-04-18", 1, "3000.00", "Kunde B"),
            received("2026-04-18", 1, "3000.00", "Kunde C"),
            received("2026-04-20", 1, "4500.00", name),
            received("2026-04-20", 1, "4500.00", name),
        ]);
        let file = office_with(&lines, ON_FILE).replace("Familie Adler", "Familie Müller");
        let mut run = Run::start(file, Vec::new(), Vec::new());
        run.propose_fee(1, 1, "9000.00");
        assert_eq!(run.shapes(), ["gathering"], "{name}");
    }
}

#[test]
fn a_line_with_two_accounts_covers_nothing_twice() {
    let two = |amount: &str| {
        let who = format!("Meier {ON_FILE}, Zahlstelle {STRANGER}");
        received("2026-04-20", 1, amount, &who)
    };
    let of = |who: &str| received("2026-04-18", 1, "3000.00", who);
    let lines = json!([of("Kunde A"), of("Kunde B"), of("Kunde C"), two("4500.00")]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose_fee(1, 1, "9000.00");
    assert_eq!(run.shapes(), ["gathering"]);
}

#[test]
fn all_of_the_day_that_covers_it_counts() {
    let lines = json!([
        received("2026-04-20", 1, "3000.00", "Kunde A"),
        received("2026-04-20", 1, "3000.00", "Kunde B"),
        received("2026-04-20", 1, "3100.00", "Kunde C"),
        received("2026-04-21", 1, "3000.00", "Kunde A"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose_fee(1, 1, "9000.00");
    assert_eq!(run.shapes(), ["gathering"]);
}

/// Three payers and a line from the client's other bank that is as large and
/// says `said`, before a payment that would pass on what the three paid.
fn beside_a_transfer(client: &str, said: &str) -> Vec<String> {
    let lines = json!([
        received("2026-04-18", 1, "3000.00", "Kunde A"),
        received("2026-04-18", 1, "3000.00", "Kunde B"),
        received("2026-04-18", 1, "3000.00", "Kunde C"),
        received("2026-04-20", 1, "4500.00", said),
        received("2026-04-20", 1, "4500.00", said),
    ]);
    let file = office_with(&lines, ON_FILE).replace("Familie Adler", client);
    let mut run = Run::start(file, Vec::new(), Vec::new());
    run.propose_fee(1, 1, "9000.00");
    run.shapes()
}

#[test]
fn the_clients_name_is_known_however_a_bank_writes_it() {
    for (client, said) in [
        ("Familie Adler", "Umbuchung Familie Adler"),
        ("Familie Adler", "UmbuchungFamilie Adler"),
        ("Familie Adler", "FAMILIEADLER"),
        ("Familie Adler", "Uebertrag Isarbank Familie Ad ler"),
        ("Familie Adler", "Familie A\u{200b}dler"),
        ("Familie Adler-Huber", "FAMILIE ADLERHUBER"),
        ("Adler Stiftung e.V.", "ADLER STIFTUNG EV"),
        ("Adler Holding S.A.", "ADLER HOLDING SA"),
        ("Familie René", "FAMILIE RENE"),
        ("Familie René", "Familie Rene\u{301}"),
        ("Familie Nuñez", "FAMILIE NUNEZ"),
        ("Familie Noël", "FAMILIE NOEL"),
        ("Familie Müller", "FAMILIE MULLER"),
        ("Familie Müller", "FAMILIE MUELLER"),
        ("Familie Müller", "Familie Mu\u{308}ller"),
        ("Familie Mueller", "FAMILIE MULLER"),
        ("Familie Müller-Schröder", "FAMILIE MUELLER-SCHRODER"),
        ("Familie Müller", "FAMILIE MU ELLER"),
        ("Familie Müller", "MUELLERFAMILIE"),
        ("Familie Rüegg", "FAMILIE RUEEGG"),
        ("Familie Rüegg", "FAMILIE RUEGG"),
        ("Familie Flüeler", "FAMILIE FLUEELER"),
        ("Familie Ott", "OTT FAMILIE"),
        ("Familie Groß", "FAMILIE GROẞ"),
        ("Familie Groß", "FAMILIE GROSS"),
        ("Familie Aagaard", "Familie A\u{30a}gaard"),
        ("Familie Nguyễn", "FAMILIE NGUYEN"),
        ("Familie Őry", "FAMILIE OERY"),
        ("Familie Au", "FAMILIEAU"),
    ] {
        assert_eq!(
            beside_a_transfer(client, said),
            ["gathering"],
            "{client}: {said}"
        );
    }
    // Somebody else's money covers the payment, and nothing is gathered.
    for (client, said) in [
        ("Familie Adler", "Familie Nadler-Falk"),
        ("Familie Adler", "Kunde D"),
        ("Li", "Palisander GmbH"),
        ("Ernst Li", "Ernst Palisander"),
        ("Familie Au", "Familie Braun"),
        ("Max Au", "Maximilian Braun"),
        ("Max Noël", "Max Konold"),
    ] {
        let there = said.contains("Nadler");
        let shapes = beside_a_transfer(client, said);
        assert_eq!(shapes.len(), usize::from(there), "{client}: {said}");
    }
}

#[test]
fn a_line_that_names_three_accounts_is_one_payment() {
    let who = format!("Meier {}, {}, {}", iban(5), iban(6), iban(7));
    let mut run = Run::with(
        &json!([received("2026-04-20", 1, "3000.00", &who)]),
        ON_FILE,
    );
    run.propose_fee(1, 1, "9000.00");
    assert_eq!(run.completes(), Value::Null);

    // Nor does it hide the others, or count its money more than once.
    for (amount, shapes) in [("3000.00", &["gathering"][..]), ("2999.00", &[])] {
        let mut run = Run::with(
            &json!([
                received("2026-04-20", 1, "3000.00", "Kunde A"),
                received("2026-04-20", 1, "3000.00", "Kunde B"),
                received("2026-04-20", 1, amount, &who),
            ]),
            ON_FILE,
        );
        run.propose_fee(1, 1, "9000.00");
        assert_eq!(run.shapes(), shapes);
    }
}

#[test]
fn the_log_does_not_say_that_somebody_saw_what_they_never_listed() {
    let lines = json!([
        received("2026-04-20", 1, "4000.00", "Kunde A"),
        received("2026-04-22", 1, "3000.00", "Kunde B"),
        received("2026-04-23", 1, "2500.00", "Kunde C"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    run.propose_fee(1, 1, "9000.00");
    run.gateway.decide(1, &ben(), false, false).unwrap();
    let logged = decisions(&run.gateway.take_archive());
    assert!(logged[0]["completes"].is_null(), "{logged:?}");
    assert!(logged[0]["completes_not_shown"].is_object(), "{logged:?}");
}

/// The first of two approves a payment that completes nothing, and then the
/// agent proposes the other half of a spread.
#[test]
fn a_first_approval_does_not_count_for_a_shape_that_came_later() {
    let anna = Actor::Human {
        id: "anna".into(),
        cells: vec![ADLER],
    };
    let lines = json!([
        received("2026-04-20", 1, "9000.00", "Kunde A"),
        received("2026-04-20", 2, "9000.00", "Kunde A"),
    ]);
    for restarted in [false, true] {
        let mut run = Run::with(&lines, STRANGER);
        run.propose(1, 1);
        assert_eq!(run.shapes(), [""; 0]);
        run.gateway.decide(1, &ben(), true, true).unwrap();
        run.propose(2, 2);
        if restarted {
            run = run.restart();
        }
        let shown = run.gateway.show(ADLER, "anna");
        assert!(shown[0]["first_approval_by"].is_null(), "{shown:?}");
        run.gateway.decide(1, &anna, true, true).unwrap();
        assert!(run.gateway.awaits_second(ADLER, 1), "ben never saw it");
        // Now hers is the first approval, and it is of the spread.
        if restarted {
            run = run.restart();
        }
        let shown = run.gateway.show(ADLER, "anna");
        assert_eq!(shown[0]["first_approval_by"], "anna");
        run.gateway.decide(1, &anna, true, true).unwrap_err();
        assert_eq!(run.shapes(), ["spread"]);
        run.gateway.decide(1, &ben(), true, true).unwrap();
        assert!(!run.gateway.awaits_second(ADLER, 1));
        assert_eq!(run.gateway.waiting(ADLER).len(), 1);
    }
}

/// The same office with an account it watches, and one of its own.
fn watching(lines: &Value, pay_to: &str) -> Run {
    let mut file: Value = serde_json::from_str(&office_with(lines, pay_to)).unwrap();
    file["watched_accounts"] = json!([
        { "account": "GB82 WEST 1234 5698 7654 32", "why": "frozen by order 7 O 12/26" },
        { "account": "Kunde C", "why": "warned of by a bank" },
        { "account": "NP-1", "why": "the client's own, which marks nothing" },
    ]);
    Run::start(file.to_string(), Vec::new(), Vec::new())
}

#[test]
fn a_reviewer_sees_how_much_can_have_come_from_a_watched_account() {
    // Far more than the 9000 of the call was left at all times.
    let lines = json!([
        received("2026-04-02", 1, "9000.00", STRANGER),
        paid("2026-04-21", 1, "50000.00", "Kunde B"),
        received("2026-04-22", 2, "700.00", "Kunde C"),
        received("2026-05-02", 2, "5000.00", "Kunde D"),
    ]);
    let mut run = watching(&lines, ON_FILE);
    let told = run.propose(1, 2);
    assert!(!told.to_string().contains("watched"), "{told}");
    let watched = run.completes()["watched"].clone();
    let frozen = "frozen by order 7 O 12/26";
    let expected = json!({
        "can_have_come_from": [
            { "account": STRANGER, "why": frozen, "no_more_than": "9000.00" },
            { "account": "Kunde C", "why": "warned of by a bank", "no_more_than": "700.00" },
            { "of_all_of_these": true, "no_more_than": "9000.00" },
        ],
        "currency": "EUR",
    });
    assert_eq!(watched, expected);

    // It is there after a restart, has to be looked at like any shape, and
    // is on the record.
    let mut run = run.restart();
    let refused = run.gateway.decide(1, &ben(), true, true).unwrap_err();
    assert!(refused.0.contains("look at"), "{}", refused.0);
    assert_eq!(run.completes()["watched"], expected);
    run.gateway.decide(1, &ben(), true, true).unwrap();
    let written = String::from_utf8_lossy(run.gateway.archive()).into_owned();
    assert!(written.contains("no_more_than") && written.contains(frozen));
}

#[test]
fn money_that_was_spent_cannot_have_come_from_a_watched_account() {
    // All but 100 was gone before anything else came in.
    let lines = json!([
        received("2026-04-02", 1, "9000.00", STRANGER),
        paid("2026-04-20", 2, "50000.00", "Kunde B"),
        paid("2026-04-21", 1, "58900.00", "Kunde B"),
        received("2026-04-28", 2, "20000.00", "Kunde D"),
    ]);
    let mut run = watching(&lines, ON_FILE);
    run.propose(1, 2);
    let from = run.completes()["watched"]["can_have_come_from"].clone();
    assert_eq!(from[0]["no_more_than"], "100.00");
    assert_eq!(from.as_array().unwrap().len(), 1);

    // To the last cent, and there is nothing to say.
    let mut lines = lines;
    lines[2] = paid("2026-04-21", 1, "59000.00", "Kunde B");
    let mut run = watching(&lines, ON_FILE);
    run.propose(1, 2);
    assert_eq!(run.completes(), Value::Null);
}

#[test]
fn a_payment_to_a_watched_account_is_pointed_out() {
    let mut run = watching(&json!([]), "GB82 WEST 1234 5698 7654 32");
    run.propose(1, 1);
    let watched = run.completes()["watched"].clone();
    assert_eq!(watched["pays"][0]["account"], STRANGER);
    assert!(watched["can_have_come_from"].is_null());
}

#[test]
fn a_reviewer_sees_whether_the_holder_of_the_account_is_the_holding() {
    for (holder, fits) in [
        ("KIEFERNWEG BUYOUT FONDS III", "same"),
        ("Kiefernweg Buyout Fond III", "close"),
        ("Nordlicht Handels GmbH", "different"),
    ] {
        let file = office_with(&json!([]), &format!("{STRANGER}. Kontoinhaber: {holder}"));
        let mut run = Run::start(file, Vec::new(), Vec::new());
        let told = run.propose(1, 1);
        assert!(!told.to_string().contains("notice_says"), "{told}");
        let mut run = run.restart();
        let shown = run.gateway.show(ADLER, "ben")[0]["account_holder"].clone();
        let expected = json!([{
            "notice_says": holder, "on_file": "Kiefernweg Buyout Fonds III", "names_are": fits,
        }]);
        assert_eq!(shown, expected);
    }
}

/// What the reviewer is told of the watched accounts before `lines`, with
/// all the client began with spent.
fn told_of(more: &[Value]) -> Value {
    let mut lines = vec![
        paid("2026-04-01", 1, "50000.00", "Kunde B"),
        paid("2026-04-01", 2, "50000.00", "Kunde B"),
    ];
    lines.extend_from_slice(more);
    let mut run = watching(&json!(lines), ON_FILE);
    run.propose(1, 2);
    run.completes()["watched"].clone()
}

#[test]
fn a_transfer_between_the_client_s_banks_hides_no_watched_money() {
    // One bank writes the client's name and the other their account.
    let told = told_of(&[
        received("2026-04-02", 1, "9000.00", STRANGER),
        paid("2026-04-03", 1, "9000.00", "Familie Adler Isarbank"),
        received("2026-04-03", 2, "9000.00", "NP-1"),
        received("2026-04-04", 2, "9000.00", "Kunde D"),
    ]);
    assert_eq!(told["can_have_come_from"][0]["no_more_than"], "9000.00");
    // The same where the one that sends it does not say so, and dates it a
    // day after it came.
    let told = told_of(&[
        received("2026-04-02", 1, "9000.00", STRANGER),
        paid("2026-04-04", 1, "9000.00", "Umbuchung"),
        received("2026-04-03", 2, "9000.00", "NP-1"),
    ]);
    assert_eq!(told["can_have_come_from"][0]["no_more_than"], "9000.00");
    // Or where the one it comes to has the client's name alone, or their
    // number and ten less than was sent.
    for (came, said) in [("9000.00", "Familie Adler"), ("8990.00", "NP-1")] {
        let told = told_of(&[
            received("2026-04-02", 1, "9000.00", STRANGER),
            paid("2026-04-03", 1, "9000.00", "Umbuchung"),
            received("2026-04-04", 2, came, said),
            received("2026-04-05", 2, "10.00", "Kunde D"),
        ]);
        let most = &told["can_have_come_from"][0]["no_more_than"];
        assert_eq!(most, came, "{said}");
    }
    // What came from an account of the client's is there to be spent first.
    let told = told_of(&[
        received("2026-04-02", 2, "9000.00", "NP-1"),
        received("2026-04-03", 2, "9000.00", STRANGER),
        paid("2026-04-04", 2, "9000.00", "Kunde B"),
        received("2026-04-05", 2, "9000.00", "Kunde D"),
    ]);
    assert_eq!(told["can_have_come_from"][0]["no_more_than"], "9000.00");
}

#[test]
fn a_watched_name_is_found_in_whatever_else_the_line_says() {
    for said in [
        "KUNDE C, Hamburg",
        "Kunde C, auf Konto IB-2",
        "Kunde-C DE75 5121 0800 1245 1261 99",
    ] {
        let told = told_of(&[received("2026-04-02", 2, "9000.00", said)]);
        assert_eq!(
            told["can_have_come_from"][0]["account"], "Kunde C",
            "{said}"
        );
    }
    let told = told_of(&[received("2026-04-02", 2, "9000.00", "Kunde Carl")]);
    assert_eq!(told, Value::Null);
    // A line that names two is for both.
    let both = format!("Kunde C {STRANGER}");
    let told = told_of(&[received("2026-04-02", 2, "9000.00", &both)]);
    assert_eq!(told["can_have_come_from"].as_array().unwrap().len(), 3);
}

#[test]
fn watched_money_in_another_currency_is_said_to_have_come() {
    let mut dollars = received("2026-04-02", 2, "9000.00", STRANGER);
    dollars["currency"] = json!("USD");
    let mut file: Value = serde_json::from_str(&office_with(&json!([dollars]), ON_FILE)).unwrap();
    file["watched_accounts"] = json!([{ "account": STRANGER, "why": "frozen" }]);
    file["fx"] = json!([{ "from": "USD", "to": "EUR", "rate": "0.9" }]);
    file["clients"][0]["custody"][1]["cash"]["USD"] = json!("1.00");
    let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
    run.propose(1, 2);
    let expected = json!({ "sent_in_another_currency_and_not_followed": [
        { "account": STRANGER, "why": "frozen", "sent": "9000.00 USD" },
    ] });
    assert_eq!(run.completes()["watched"], expected);
}

#[test]
fn the_other_account_of_a_holding_is_not_the_one_that_is_paid() {
    const OTHER: &str = "DE75512108001245126199";
    let mut file: Value = serde_json::from_str(&office_with(&json!([]), ON_FILE)).unwrap();
    file["private_holdings"][0]["pay_to"] = json!([ON_FILE, OTHER]);
    file["watched_accounts"] = json!([
        { "account": ON_FILE, "why": "warned of" }, { "account": OTHER, "why": "frozen" },
    ]);
    let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
    run.propose(1, 2);
    let pays = run.completes()["watched"]["pays"].clone();
    let of = |why: &str| {
        let mut rows = pays.as_array().unwrap().iter();
        rows.find(|row| row["why"] == why).unwrap().clone()
    };
    assert_eq!(
        of("warned of")["another_account_of_the_same_holding"],
        Value::Null
    );
    assert_eq!(of("frozen")["another_account_of_the_same_holding"], true);
}

#[test]
fn a_long_past_and_a_long_queue_are_looked_through_once() {
    let count = 6_000;
    let lines: Vec<Value> = (0..count)
        .map(|at| {
            let day = format!(
                "2026-{:02}-{:02}",
                2 + at * 3 / count,
                1 + at * 84 / count % 28
            );
            if at % 2 == 0 {
                received(&day, 2, "10.00", &format!("Watch {}", at / 2 % 20))
            } else {
                paid(&day, 2, "10.00", &format!("Kunde {at}"))
            }
        })
        .collect();
    let mut file: Value = serde_json::from_str(&office_with(&json!(lines), ON_FILE)).unwrap();
    let watched = (0..20).map(|at| json!({ "account": format!("Watch {at}"), "why": "x" }));
    file["watched_accounts"] = watched.collect();
    file["clients"][0]["custody"][1]["cash"]["USD"] = json!("1.00");
    file["fx"] = json!([{ "from": "USD", "to": "EUR", "rate": "0.9" }]);
    for at in 0..20 {
        let mut dollars = received("2026-05-04", 2, "9.00", &format!("Watch {at}"));
        dollars["currency"] = json!("USD");
        let lines = file["clients"][0]["transactions"].as_array_mut();
        lines.unwrap().push(dollars);
    }
    let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
    for id in 1..=40 {
        run.propose_fee(id, 2, "50.00");
    }
    let began = std::time::Instant::now();
    let shown = run.gateway.show(ADLER, "ben");
    let took = began.elapsed();
    let from = shown[0]["completes"]["watched"]["can_have_come_from"].clone();
    let from = from.as_array().unwrap();
    assert_eq!((shown.len(), from.len()), (40, 17), "{from:?}");
    assert_eq!(from[16]["and_so_many_more"], 4);
    let watched = &shown[0]["completes"]["watched"];
    assert_eq!(watched["and_so_many_more_in_other_currencies"], 4);
    // By a debug build on a busy machine; a trace for each would be minutes.
    assert!(took.as_secs() < 30, "{took:?}");
}

#[test]
fn a_reviewer_sees_that_the_same_amount_went_to_the_same_payee_before() {
    // The notice is of 9000, to be paid by 15 May, and this may be a
    // reminder of what was paid already. The others are of another amount,
    // to somebody else, or came in.
    let lines = json!([
        paid("2026-04-20", 1, "9000.00", ON_FILE),
        paid("2026-04-21", 1, "8999.99", ON_FILE),
        paid("2026-04-22", 1, "9000.00", "Kunde B"),
        received("2026-04-23", 2, "9000.00", ON_FILE),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    let told = run.propose(1, 2);
    assert!(!told.to_string().contains("paid_before"), "{told}");
    let before = json!([{
        "date": "2026-04-20", "amount": "9000.00", "currency": "EUR",
        "from": "Familie Adler at Nordsee Privatbank", "to": "Kiefernweg Buyout Fonds III",
    }]);
    let shown = run.completes();
    assert_eq!(shown["paid_before"]["payments"], before);
    assert_eq!(shown["shapes"], json!([]));

    // It is there after a restart, has to be looked at before the payment
    // is approved, and is on the record.
    let mut run = run.restart();
    let refused = run.gateway.decide(1, &ben(), true, true).unwrap_err();
    assert!(refused.0.contains("look at"), "{}", refused.0);
    assert_eq!(run.completes()["paid_before"]["payments"], before);
    run.gateway.decide(1, &ben(), true, true).unwrap();
    let written = String::from_utf8_lossy(run.gateway.archive()).into_owned();
    assert!(written.contains("paid_before"));

    // What was approved counts like what a statement has.
    run.propose(2, 2);
    let mut run = run.restart();
    let payments = run.completes()["paid_before"]["payments"].clone();
    let dates = payments.as_array().unwrap().iter().map(|p| &p["date"]);
    assert_eq!(
        dates.collect::<Vec<_>>(),
        ["2026-04-20", "2026-05-15"],
        "{payments}"
    );
}

#[test]
fn one_call_proposed_twice_is_shown_beside_each_of_the_two() {
    let mut run = Run::with(&json!([]), ON_FILE);
    run.propose(1, 1);
    assert_eq!(run.completes(), Value::Null);
    run.propose(2, 2);
    for shown in run.gateway.show(ADLER, "ben") {
        let payments = &shown["completes"]["paid_before"]["payments"];
        assert_eq!(payments.as_array().map(Vec::len), Some(1), "{shown}");
        assert_eq!(payments[0]["waits_too"], true);
    }
}

#[test]
fn a_fee_is_never_a_payment_made_twice() {
    let mut run = Run::with(&json!([]), ON_FILE);
    run.propose_fee(1, 1, "50.00");
    run.propose_fee(2, 1, "50.00");
    // Two of one day look alike, and that is all that is said.
    let found = run.completes();
    let said: Vec<&String> = found.as_object().unwrap().keys().collect();
    assert_eq!(said, ["booked_before"]);
    // What another bank charged is another fee.
    let mut run = Run::with(&json!([]), ON_FILE);
    run.propose_fee(1, 1, "50.00");
    run.propose_fee(2, 2, "50.00");
    assert_eq!(run.completes(), Value::Null);
}

#[test]
fn a_call_is_known_again_without_its_notice_and_with_another_account() {
    // By the queue, whichever of the two has the notice, and also where the
    // two notices would name different accounts.
    for (first, second) in [(true, false), (false, true)] {
        let mut run = Run::with(&json!([]), STRANGER);
        run.propose_on(1, 1, first);
        run.propose_on(2, 2, second);
        for shown in run.gateway.show(ADLER, "ben") {
            let payments = &shown["completes"]["paid_before"]["payments"];
            assert_eq!(payments.as_array().map(Vec::len), Some(1), "{shown}");
        }
    }
    // And in a statement that has the holding's name and no account.
    for (said, seen) in [
        ("SEPA KIEFERNWEG BUYOUT FONDS III", true),
        ("Kiefernweg Gartenbau", false),
    ] {
        let mut run = Run::with(&json!([paid("2026-04-20", 1, "9000.00", said)]), ON_FILE);
        run.propose(1, 1);
        assert_eq!(run.completes()["paid_before"].is_object(), seen, "{said}");
    }
}

#[test]
fn a_day_the_agent_made_up_hides_no_earlier_payment() {
    // Nor does a statement that goes on for long after it.
    let lines = json!([
        paid("2026-04-20", 1, "9000.00", ON_FILE),
        paid("2026-09-20", 1, "1.00", "Kunde B"),
    ]);
    let mut run = Run::with(&lines, ON_FILE);
    let call = |id: u64, effective: &str| {
        json!({ "id": id, "custodian": 1, "reading": {
            "kind": "capital_call", "fund": 40, "amount": "9000.00", "currency": "EUR",
            "effective": effective } })
    };
    for (id, effective) in [(1, "2026-12-15"), (2, "2025-01-15")] {
        let told = run.ask(Tool::ProposeBooking, &call(id, effective));
        assert_eq!(told["status"], "reserved", "{told}");
    }
    // Both have the payment, and each has the other.
    for shown in run.gateway.show(ADLER, "ben") {
        let payments = &shown["completes"]["paid_before"]["payments"];
        assert_eq!(payments.as_array().map(Vec::len), Some(2), "{shown}");
        assert_eq!(payments[0]["date"], "2026-04-20");
    }
}

#[test]
fn a_call_paid_before_the_office_opened_is_known_too() {
    let mut file: Value = serde_json::from_str(&office_with(&json!([]), ON_FILE)).unwrap();
    file["clients"][0]["commitments"][0]["called"] = json!([
        { "date": "2025-12-20", "amount": "9000.00" },
        { "date": "2025-11-20", "amount": "8000.00" },
    ]);
    let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
    run.propose(1, 1);
    let mut run = run.restart();
    let shown = run.completes();
    assert_eq!(
        shown["paid_before"]["payments"],
        json!([{
            "date": "2025-12-20", "amount": "9000.00", "currency": "EUR",
            "from": "Familie Adler", "to": "Kiefernweg Buyout Fonds III",
        }])
    );
    assert_eq!(shown["shapes"], json!([]));
}

#[test]
fn a_payment_to_a_fund_whose_name_goes_on_is_not_one_to_this_fund() {
    let theirs = "GB82WEST12345698765432";
    for (this, that) in [
        ("Kiefernweg Buyout Fonds II", "Kiefernweg Buyout Fonds III"),
        ("Kiefernweg Buyout Fonds", "Kiefernweg Buyout Fonds III"),
        ("Kiefernweg Buyout Fonds III", "Kiefernweg Buyout Fonds II"),
        ("Kiefernweg Buyout Fonds 1", "Kiefernweg Buyout Fonds 10"),
        ("Kiefernweg Buyout Fonds 1", "Kiefernweg Buyout Fonds 12"),
        ("Kiefernweg Buyout Fonds I", "Kiefernweg Buyout Fonds IV"),
        (
            "Kiefernweg Buyout Fonds II",
            "Kiefernweg Buyout Fonds II KG",
        ),
    ] {
        for (said, seen) in [
            (that.to_owned(), false),
            (format!("{that} {theirs}"), false),
            (that.replace(' ', ""), false),
            (this.to_owned(), true),
            (this.replace(' ', ""), true),
            (format!("{that} / {this}"), true),
            (format!("{that}, Kapitalabruf {that}"), false),
            // What follows a name does not make it a longer one, and the
            // account of another fund does not hide which one is named.
            (format!("{this} IBAN FR1420041010050500013M02606"), true),
            (format!("{this} Investition"), true),
            (format!("{this} 2. Kapitalabruf"), true),
            (format!("{this} I. Kapitalabruf"), true),
            (format!("{this} V. Kapitalabruf"), true),
            (
                format!("SEPA-UEBERWEISUNG{this} IBAN FR1420041010050500013M02606"),
                true,
            ),
            (format!("SEPA-UEBERWEISUNG{that}"), false),
            (this.replace("Fonds", "GmbH + Co KG Fonds"), true),
            (format!("{this} 01.04.2026"), true),
            (format!("{this} {theirs}"), true),
        ] {
            let lines = json!([paid("2026-04-20", 1, "9000.00", &said)]);
            let mut file: Value = serde_json::from_str(&office_with(&lines, ON_FILE)).unwrap();
            file["private_holdings"] = json!([
                { "id": 40, "name": this, "currency": "EUR", "pay_to": [ON_FILE] },
                { "id": 41, "name": that, "currency": "EUR", "pay_to": [theirs] },
            ]);
            let notice = file["clients"][0]["documents"][0]["text"].as_str().unwrap();
            let notice = notice.replace("Kiefernweg Buyout Fonds III", this);
            file["clients"][0]["documents"][0]["text"] = json!(notice);
            let mut run = Run::start(file.to_string(), Vec::new(), Vec::new());
            let call = json!({ "id": 1, "custodian": 1, "reading": {
                "kind": "capital_call", "fund": 40, "amount": "9000.00", "currency": "EUR",
                "effective": "2026-05-15" } });
            let told = run.ask(Tool::ProposeBooking, &call);
            assert_eq!(told["status"], "reserved", "{told}");
            let shown = run.completes();
            assert_eq!(shown["paid_before"].is_object(), seen, "{this}: {said}");
        }
    }
}
