//! What is booked already, or waits, and looks like a proposal: shown to
//! the reviewers, never told to the agent, the same after a restart.

use laicai_book::Command;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{ADLER, BRANDT};
use laicai_wire::guard::document_digest;
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

const RHEINWERK: &str = "DE000RHW0017";
const ON_FILE: &str = "DE89370400440532013000";

/// A dividend of Rheinwerk with 87.04 of `gross` withheld.
fn dividend(gross: &str, day: &str) -> String {
    format!(
        "Dividende Rheinwerk AG {RHEINWERK}, 150 Stk x 2,20 EUR, brutto {gross} EUR, \
         KapESt/Soli 87,04 EUR, Valuta {day}"
    )
}

fn call(says: &str) -> String {
    format!(
        "{says}Kapitalabruf. Kiefernweg Buyout Fonds III. Abrufbetrag: 2.500,00 EUR, \
         zahlbar bis 15.06.2026. Zahlbar auf IBAN {ON_FILE}"
    )
}

fn received(date: &str, amount: &str) -> Value {
    json!({ "date": date, "received": amount, "dividend_of": RHEINWERK })
}

struct Run {
    file: String,
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
}

impl Run {
    /// An office with one client, these lines on their statement and these
    /// notices on file, the first of them the latest.
    fn with(lines: &Value, notices: &[String]) -> Run {
        let days = (0..notices.len()).map(|n| format!("2026-06-{:02}", 28 - n));
        let documents: Vec<Value> = days
            .zip(notices)
            .map(|(date, text)| json!({ "date": date, "text": text }))
            .collect();
        let file = json!({
            "laicai_office": 1, "as_of": "2026-01-02",
            "custodians": [{ "id": 1, "name": "Nordsee Privatbank" }],
            "private_holdings": [
                { "id": 40, "name": "Kiefernweg Buyout Fonds III", "currency": "EUR", "pay_to": [ON_FILE] },
            ],
            "issuers": [{ "id": 1, "name": "Rheinwerk AG" }],
            "instruments": [{ "id": 1, "isin": RHEINWERK, "name": "Rheinwerk AG", "price": "120.00",
                "currency": "EUR", "withholding": "0.26375", "issuer": 1 }],
            "clients": [{
                "cell": 1, "name": "Familie Adler", "base": "EUR", "cash": { "EUR": "50000.00" },
                "holdings": [{ "isin": RHEINWERK, "units": "150", "cost": "18000.00" }],
                "commitments": [{ "to": 40, "committed": "300000.00",
                    "called": [{ "date": "2024-03-01", "amount": "20000.00" }] }],
                "transactions": lines, "documents": documents,
            }],
        });
        Run::start(file.to_string(), Vec::new(), Vec::new())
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

    fn ask(&mut self, tool: Tool, args: &Value) -> Value {
        self.gateway.call(tool, args).expect("it is answered")["data"].clone()
    }

    /// Proposes what notice `n` says and returns what the agent is told.
    fn propose(&mut self, id: u64, n: usize) -> Value {
        let listed = self.ask(Tool::Transactions, &json!({ "limit": 50 }));
        let plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document",
                  "arguments": { "document": listed["documents"][n]["document"] } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        });
        let told = self.ask(Tool::RunPlan, &plan)["results"][0]["data"].clone();
        assert_eq!(told["status"], "reserved", "{told}");
        told
    }

    /// Proposes a reading typed in, with no document behind it.
    fn type_in(&mut self, id: u64, reading: &Value) {
        let args = json!({ "id": id, "reading": reading });
        let told = self.ask(Tool::ProposeBooking, &args);
        assert_eq!(told["status"], "reserved", "{told}");
    }

    /// What Ben is shown as booked before proposal `id`.
    fn before(&mut self, id: u64) -> Value {
        let shown = self.gateway.show(ADLER, "ben");
        let brief = shown.iter().find(|b| b["reservation"] == id);
        brief.expect("it waits")["completes"]["booked_before"].clone()
    }

    fn approve(&mut self, id: u64) {
        self.gateway.show(ADLER, "ben");
        self.gateway.decide(id, &ben(), true, true).unwrap();
    }

    /// The decisions in the log, in order.
    fn decisions(&mut self) -> Vec<Value> {
        let lines = laicai_seal::archive::frames(self.gateway.archive()).flatten();
        let entries = lines.filter_map(|(_, frame)| match frame {
            laicai_seal::archive::Frame::Entry { payload, .. } => {
                serde_json::from_slice::<Value>(payload).ok()
            }
            laicai_seal::archive::Frame::Head { .. } => None,
        });
        entries.filter(|e| e["event"] == "decision").collect()
    }
}

fn ben() -> Actor {
    person("ben")
}

fn person(id: &str) -> Actor {
    Actor::Human {
        id: id.into(),
        cells: vec![ADLER],
    }
}

/// The number, the status and what is the same, of each booking shown.
fn rows(before: &Value) -> Vec<(Option<u64>, String, bool, bool)> {
    let bookings = before["bookings"].as_array().expect("something is shown");
    let row = |b: &Value| {
        let same = |key: &str| b[key].as_bool().unwrap();
        let status = b["status"].as_str().unwrap().to_owned();
        let id = b["reservation"].as_u64();
        (id, status, same("same_document"), same("same_figures"))
    };
    bookings.iter().map(row).collect()
}

#[test]
fn a_notice_booked_before_is_shown_to_the_next_reviewer() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    run.propose(41, 0);
    assert_eq!(run.before(41), Value::Null);
    run.approve(41);
    run.propose(42, 0);
    assert_eq!(
        run.before(42),
        json!({ "all_bookings_read": true, "bookings": [{
            "reservation": 41, "status": "booked", "custodian": 0, "kind": "dividend",
            "date": "2026-05-15", "amount": "242.96", "currency": "EUR",
            "same_document": true, "same_figures": true,
        }] })
    );
}

#[test]
fn a_dividend_already_on_the_statement_is_shown_with_its_notice() {
    // The tax is not on the line, so only the cash can be compared.
    let lines = json!([received("2026-05-15", "242.96")]);
    let mut run = Run::with(&lines, &[dividend("330,00", "15.05.2026")]);
    run.propose(1, 0);
    let before = run.before(1);
    assert_eq!(rows(&before), [(None, "booked".into(), false, true)]);
    assert_eq!(before["bookings"][0]["from"], "the office file");
}

#[test]
fn the_tax_on_a_dividend_is_not_taken_for_a_dividend() {
    // 87.04 was withheld from another dividend of the day, and 87.04 is
    // what this one pays.
    let mut line = received("2026-05-15", "500.00");
    line["withheld"] = json!("87.04");
    let mut run = Run::with(&json!([line]), &[dividend("174,08", "15.05.2026")]);
    run.propose(1, 0);
    assert_eq!(run.before(1), Value::Null);
}

#[test]
fn a_booking_that_differs_in_the_day_or_the_money_is_not_shown() {
    let lines = json!([
        received("2026-05-14", "242.96"),
        received("2026-05-15", "242.95"),
    ]);
    let notices = [
        dividend("330,00", "15.05.2026"),
        dividend("330,00", "18.05.2026"),
        dividend("331,00", "15.05.2026"),
    ];
    let mut run = Run::with(&lines, &notices);
    for (id, n) in [(1, 0), (2, 1), (3, 2)] {
        run.propose(id, n);
    }
    for id in 1..=3 {
        assert_eq!(run.before(id), Value::Null, "{id}");
    }
}

#[test]
fn two_copies_of_a_notice_that_wait_together_are_both_shown() {
    let notice = dividend("330,00", "15.05.2026");
    // The same text, filed twice.
    let mut run = Run::with(&json!([]), &[notice.clone(), notice]);
    run.propose(41, 0);
    run.propose(42, 1);
    assert_eq!(
        rows(&run.before(41)),
        [(Some(42), "waits".into(), true, true)]
    );
    assert_eq!(
        rows(&run.before(42)),
        [(Some(41), "waits".into(), true, true)]
    );
}

#[test]
fn a_call_is_shown_by_its_letter_and_otherwise_as_paid_before() {
    let letter = call("");
    let mut run = Run::with(&json!([]), &[letter.clone(), call("Erinnerung. "), letter]);
    run.propose(1, 0);
    run.approve(1);
    // In another letter it is a payment of the same amount to the same payee.
    run.propose(2, 1);
    assert_eq!(run.before(2), Value::Null);
    let shown = run.gateway.show(ADLER, "ben");
    let paid = &shown[0]["completes"]["paid_before"]["payments"];
    assert_eq!(paid.as_array().map(Vec::len), Some(1), "{shown:?}");
    // The same letter is more than that.
    run.propose(3, 2);
    assert_eq!(
        rows(&run.before(3)),
        [(Some(1), "booked".into(), true, true)]
    );
}

#[test]
fn a_notice_whose_proposal_was_declined_is_not_called_booked() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    run.propose(41, 0);
    run.gateway.decide(41, &ben(), true, false).unwrap();
    run.propose(42, 0);
    assert_eq!(run.before(42), Value::Null);
}

#[test]
fn a_notice_whose_proposal_lapsed_is_not_called_booked() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    run.propose(41, 0);
    run.gateway.advance(u64::MAX / 2);
    run.propose(42, 0);
    assert_eq!(run.before(42), Value::Null);
}

#[test]
fn what_was_booked_before_is_still_known_after_a_restart() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    run.propose(41, 0);
    run.approve(41);
    let mut run = run.restart();
    run.propose(42, 0);
    let before = run.before(42);
    assert_eq!(rows(&before), [(Some(41), "booked".into(), true, true)]);
    // And while it waits.
    assert_eq!(run.restart().before(42), before);
}

#[test]
fn it_is_approved_as_reviewed_and_after_a_look_or_not_at_all() {
    let mut run = Run::with(&json!([]), &[]);
    let fee = json!({ "kind": "fee", "amount": "25.00", "currency": "EUR",
        "effective": "2026-05-15" });
    run.type_in(1, &fee);
    run.approve(1);
    run.type_in(2, &fee);
    // Said to be reviewed, and never listed.
    let refused = run.gateway.decide(2, &ben(), true, true).unwrap_err();
    assert!(refused.0.contains("look at `completes`"), "{}", refused.0);
    // Listed, and not said to be reviewed.
    run.gateway.show(ADLER, "ben");
    assert!(run.gateway.decide(2, &ben(), false, true).is_err());
    // It warns and does not refuse: two equal fees do happen.
    run.gateway.decide(2, &ben(), true, true).unwrap();
    let decisions = run.decisions();
    let last = decisions.last().unwrap();
    assert_eq!(last["decision"], "posted");
    assert_eq!(
        last["completes"]["booked_before"]["bookings"][0]["reservation"],
        1
    );
    assert_eq!(last["approved_unread_by"], json!(["ben"]));
}

#[test]
fn a_copy_proposed_after_the_look_has_the_reviewer_look_again() {
    let notice = dividend("330,00", "15.05.2026");
    let mut run = Run::with(&json!([]), &[notice.clone(), notice]);
    run.propose(41, 0);
    assert_eq!(run.before(41), Value::Null);
    run.propose(42, 1);
    assert!(run.gateway.decide(41, &ben(), true, true).is_err());
    run.approve(41);
}

#[test]
fn one_declined_unseen_is_logged_as_not_shown() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    run.propose(41, 0);
    run.approve(41);
    run.propose(42, 0);
    run.gateway.decide(42, &ben(), true, false).unwrap();
    let decisions = run.decisions();
    let last = decisions.last().unwrap();
    assert!(last["completes"].is_null(), "{last}");
    let unseen = &last["completes_not_shown"]["booked_before"];
    assert!(unseen.is_object(), "{last}");
}

#[test]
fn the_agent_is_told_nothing_of_it() {
    let mut run = Run::with(&json!([]), &[dividend("330,00", "15.05.2026")]);
    let mut first = run.propose(41, 0);
    run.approve(41);
    let mut second = run.propose(42, 0);
    for told in [&mut first, &mut second] {
        told.as_object_mut().unwrap().remove("reservation");
    }
    assert_eq!(first, second);
}

#[test]
fn a_long_list_is_cut_and_what_is_left_out_is_counted() {
    let notice = dividend("330,00", "15.05.2026");
    let line = received("2026-05-15", "242.96");
    let mut run = Run::with(&json!(vec![line; 60]), &[notice.clone(), notice]);
    run.propose(1, 0);
    run.propose(2, 1);
    let before = run.before(1);
    let shown = rows(&before);
    assert_eq!(shown.len(), 50);
    assert_eq!(before["and_others"], 11);
    // What came from the same document is never what is left out.
    assert_eq!(shown[0], (Some(2), "waits".into(), true, true));
}

#[test]
fn the_log_does_not_hold_a_digest_that_a_guess_can_be_tried_against() {
    let digest = |secret: [u8; 32], cell| document_digest(&secret, cell, "Dividende");
    assert_eq!(digest([2; 32], ADLER), digest([2; 32], ADLER));
    assert_ne!(digest([2; 32], ADLER), digest([3; 32], ADLER));
    // Nor one that shows that two clients had the same letter.
    assert_ne!(digest([2; 32], ADLER), digest([2; 32], BRANDT));
}
