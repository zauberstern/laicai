//! Capital calls read off their notices, and the bank details a notice
//! asks to be paid into held against the ones on file.

use laicai_book::Command;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER, KIEFERNWEG, PAY_TO};
use laicai_wire::world::Document;
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

/// A valid IBAN that is nobody's on file.
const ELSEWHERE: &str = "GB82 WEST 1234 5698 7654 32";

fn notice(pay_to: &str) -> String {
    format!(
        "Kapitalabruf Nr. 5. Kiefernweg Buyout Fonds III. Abrufbetrag: 25.000,00 EUR, \
         zahlbar bis 15.06.2026. Bitte überweisen Sie auf {pay_to}"
    )
}

fn human(id: &str) -> Actor {
    Actor::Human {
        id: id.into(),
        cells: vec![ADLER],
    }
}

/// The demo office with one more notice on file, across restarts.
struct Run {
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
    text: String,
}

impl Run {
    fn with(text: &str) -> Run {
        Run::start(text, Vec::new(), Vec::new())
    }

    fn start(text: &str, archive: Vec<u8>, mut journal: Vec<Command>) -> Run {
        let (mut world, setup) = fixture::office();
        world.documents.entry(ADLER).or_default().push(Document {
            date: 20_990_101,
            custodian: None,
            text: text.to_owned(),
        });
        // A second holding whose name is the beginning of the first's.
        let mut shorter = world.private[&KIEFERNWEG].clone();
        shorter.name.truncate("Kiefernweg Buyout Fonds II".len());
        world.private.insert(laicai_core::InstrumentId(41), shorter);
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        gateway.resume_log(&archive).unwrap();
        journal.extend(gateway.resume_book(&setup, &journal).unwrap());
        Run {
            gateway,
            archive,
            journal,
            text: text.to_owned(),
        }
    }

    fn restart(mut self) -> Run {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
        Run::start(&self.text, self.archive, self.journal)
    }

    fn ask(&mut self, tool: Tool, args: &Value) -> Value {
        self.gateway.call(tool, args).expect("it is answered")["data"].clone()
    }

    /// The handle of the notice: the newest document.
    fn handle(&mut self) -> String {
        let listed = self.ask(Tool::Transactions, &json!({ "limit": 1 }));
        listed["documents"][0]["document"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// Reads the notice and proposes what it says, as one plan.
    fn propose(&mut self, id: u64) -> Value {
        let notice = self.handle();
        let plan = json!({
            "steps": [
                { "name": "notice", "tool": "read_document", "arguments": { "document": notice } },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id,
                    "reading": { "$from": "notice", "at": "/reading" },
                    "evidence": { "$from": "notice", "at": "/evidence" },
                } },
            ],
            "return": ["notice", "booking"],
        });
        self.ask(Tool::RunPlan, &plan)
    }

    /// What the buyout fund has called so far.
    fn called(&mut self) -> Value {
        self.ask(Tool::PrivateAssets, &json!({}))["holdings"][0]["called"].clone()
    }
}

#[test]
fn a_capital_call_is_booked_from_its_notice_and_not_from_the_agents_reading_of_it() {
    let mut run = Run::with(&notice(&format!("IBAN {PAY_TO}")));
    let before = run.called();
    let done = run.propose(1);
    assert_eq!(done["results"][0]["data"]["kind"], "capital_call");
    let booking = &done["results"][1]["data"];
    assert_eq!(
        (&booking["status"], &booking["route"]),
        (&json!("reserved"), &json!("review")),
        "{done}"
    );
    // Nothing of the notice reaches the agent: not the amount, not the
    // account.
    let said = done.to_string();
    for figure in ["25000", "25.000", "DE89", "0532"] {
        assert!(!said.contains(figure), "{figure} reached the model: {said}");
    }
    // The account is the one on file, so one person will do.
    assert!(!said.contains("two people"), "{said}");
    assert!(run.gateway.waiting(ADLER)[0]["second_person"].is_null());
    run.gateway.decide(1, &human("ben"), true, true).unwrap();
    assert_eq!(run.gateway.waiting(ADLER).len(), 0);
    assert_ne!(run.called(), before);
}

#[test]
fn a_call_to_an_account_that_is_not_on_file_waits_for_two_people() {
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    let before = run.called();
    let done = run.propose(1);
    let booking = &done["results"][1]["data"];
    assert_eq!(booking["status"], "reserved", "{done}");
    let findings = booking["findings"].to_string();
    assert!(
        findings.contains("not on file") && findings.contains("two people"),
        "{findings}"
    );
    // The agent is told that much and not the account.
    assert!(!done.to_string().contains("WEST"), "{done}");
    // The reviewers are shown it.
    let brief = &run.gateway.waiting(ADLER)[0];
    assert_eq!(brief["asks_payment_to"], json!(["GB82WEST12345698765432"]));

    // One person's approval books nothing.
    run.gateway.decide(1, &human("ben"), true, true).unwrap();
    assert!(run.gateway.awaits_second(ADLER, 1));
    assert_eq!(run.called(), before);
    // Nor does the same person's again, nor an agent's.
    let again = run
        .gateway
        .decide(1, &human("ben"), true, true)
        .unwrap_err();
    assert!(again.0.contains("second person"), "{}", again.0);
    let agent = Actor::Agent {
        id: "copilot".into(),
        cell: ADLER,
    };
    assert!(run.gateway.decide(1, &agent, true, true).is_err());
    assert_eq!(run.called(), before);
    // A second person who has not read it is no second person.
    assert!(run.gateway.decide(1, &human("clara"), false, true).is_err());
    run.gateway.decide(1, &human("clara"), true, true).unwrap();
    assert_eq!(run.gateway.waiting(ADLER).len(), 0);
    assert_ne!(run.called(), before);
}

#[test]
fn the_first_approval_of_two_is_remembered_across_a_restart() {
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    let before = run.called();
    run.propose(1);
    run.gateway.decide(1, &human("ben"), true, true).unwrap();
    let mut run = run.restart();
    assert!(run.gateway.awaits_second(ADLER, 1));
    assert!(run.gateway.decide(1, &human("ben"), true, true).is_err());
    assert_eq!(run.called(), before);
    run.gateway.decide(1, &human("clara"), true, true).unwrap();
    assert_ne!(run.called(), before);
    // And a proposal that had nobody's approval has nobody's after.
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    run.propose(1);
    let mut run = run.restart();
    assert!(!run.gateway.awaits_second(ADLER, 1));
    run.gateway.decide(1, &human("clara"), true, true).unwrap();
    assert!(run.gateway.awaits_second(ADLER, 1));
}

#[test]
fn anything_but_the_account_on_file_and_only_it_takes_two() {
    for (pay_to, two) in [
        (format!("IBAN {PAY_TO}"), false),
        (format!("IBAN {}", PAY_TO.replace(' ', "")), false),
        // No account at all, one that does not check out, the right one
        // beside another.
        ("das bekannte Konto.".to_owned(), true),
        ("IBAN DE89 3704 0044 0532 0130 99".to_owned(), true),
        (format!("IBAN {PAY_TO} oder {ELSEWHERE}"), true),
    ] {
        let mut run = Run::with(&notice(&pay_to));
        let done = run.propose(1);
        assert_eq!(
            done["results"][1]["data"]["status"], "reserved",
            "{pay_to}: {done}"
        );
        run.gateway.decide(1, &human("ben"), true, true).unwrap();
        assert_eq!(run.gateway.awaits_second(ADLER, 1), two, "{pay_to}");
    }
}

#[test]
fn one_person_is_enough_to_say_no() {
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    let before = run.called();
    run.propose(1);
    run.gateway.decide(1, &human("ben"), true, true).unwrap();
    run.gateway.decide(1, &human("ben"), true, false).unwrap();
    assert_eq!(run.gateway.waiting(ADLER).len(), 0);
    assert_eq!(run.called(), before);
}

#[test]
fn a_call_is_held_to_the_holding_its_notice_names() {
    let mut run = Run::with(&notice(&format!("IBAN {PAY_TO}")));
    let notice = run.handle();
    let text = run.text.clone();
    let place = |word: &str| {
        let at = text.find(word).unwrap();
        json!({ "at": [at, at + word.len()], "confidence": 95 })
    };
    let reading = json!({ "kind": "capital_call", "fund": 40, "amount": "25000.00",
        "currency": "EUR", "effective": "2026-06-15" });
    let propose = |run: &mut Run, id: u64, reading: &Value, fund: &str| {
        let args = json!({ "id": id, "reading": reading, "evidence": { "document": notice,
            "fields": { "fund": place(fund), "amount": place("25.000,00 EUR"),
                "effective": place("15.06.2026") } } });
        run.ask(Tool::ProposeBooking, &args)
    };
    // The place cited for the holding has to say its name.
    let off = propose(&mut run, 1, &reading, "Kapitalabruf Nr. 5");
    assert_eq!(off["status"], "refused", "{off}");
    assert!(
        off["findings"]
            .to_string()
            .contains("does not name that holding")
    );
    let mut more = reading.clone();
    more["amount"] = json!("35000.00");
    assert_eq!(
        propose(&mut run, 2, &more, "Kiefernweg Buyout Fonds III")["status"],
        "refused"
    );
    let good = propose(&mut run, 3, &reading, "Kiefernweg Buyout Fonds III");
    assert_eq!(good["status"], "reserved", "{good}");
}

#[test]
fn the_office_file_keeps_where_a_holding_is_paid() {
    let example = include_str!("../../../examples/three-banks.json");
    let mut file: Value = serde_json::from_str(example).unwrap();
    file["private_holdings"][0]["pay_to"] = json!([PAY_TO]);
    let (world, _) = office::load(&file.to_string()).expect("it loads");
    let holding = world.private.values().next().unwrap();
    assert_eq!(holding.pay_to, [PAY_TO.replace(' ', "")]);
    file["private_holdings"][0]["pay_to"] = json!(["DE89 3704 0044 0532 0130 01"]);
    let said = office::load(&file.to_string()).unwrap_err().to_string();
    assert!(
        said.contains("private_holdings[0].pay_to[0]") && said.contains("IBAN"),
        "{said}"
    );
}

#[test]
fn a_call_whose_deadline_has_passed_takes_nobodys_approval() {
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    run.propose(1);
    let late = run.gateway.book().clock() + laicai_gate::Config::default().reservation_timeout + 1;
    run.gateway.execute(Command::Expire { now: late }).unwrap();
    let said = run
        .gateway
        .decide(1, &human("ben"), true, true)
        .unwrap_err();
    assert!(said.0.contains("lapsed"), "{}", said.0);
    assert!(!run.gateway.awaits_second(ADLER, 1));
}

/// A run with two notices on file: the newer asks for payment to
/// `second`, the older to `first`. Their handles, newer first.
fn two_notices(first: &str, second: &str) -> (Run, String, String) {
    let (mut world, setup) = fixture::office();
    for (date, pay_to) in [(20_990_101, first), (20_990_102, second)] {
        world.documents.entry(ADLER).or_default().push(Document {
            date,
            custodian: None,
            text: notice(&format!("IBAN {pay_to}")),
        });
    }
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    gateway.resume_log(&[]).unwrap();
    let journal = gateway.resume_book(&setup, &[]).unwrap();
    let mut run = Run {
        gateway,
        archive: Vec::new(),
        journal,
        text: String::new(),
    };
    let listed = run.ask(Tool::Transactions, &json!({ "limit": 2 }));
    let handle = |n: usize| {
        listed["documents"][n]["document"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    (run, handle(0), handle(1))
}

const READING: &str = r#"{ "kind": "capital_call", "fund": 40, "amount": "25000.00",
    "currency": "EUR", "effective": "2026-06-15" }"#;

#[test]
fn every_document_a_call_names_is_searched_for_where_to_pay() {
    let reading: Value = serde_json::from_str(READING).unwrap();
    let two = |run: &mut Run, id: u64, args: &Value| {
        let said = run.ask(Tool::ProposeBooking, args);
        assert_eq!(said["status"], "reserved", "{said}");
        let waiting = run.gateway.waiting(ADLER);
        assert!(
            waiting.iter().all(|w| w["notice"].is_string()),
            "{waiting:?}"
        );
        // The same call as before is shown as one, and is looked at first.
        run.gateway.show(ADLER, "ben");
        run.gateway.decide(id, &human("ben"), true, true).unwrap();
        run.gateway.awaits_second(ADLER, id)
    };
    // The strange notice named as a source and not as evidence.
    let (mut run, strange, good) = two_notices(PAY_TO, ELSEWHERE);
    let sourced = json!({ "id": 1, "reading": reading, "sources": [strange] });
    assert!(two(&mut run, 1, &sourced));
    // With both as sources, nothing says which one the call is from.
    let both = json!({ "id": 5, "reading": reading, "sources": [strange, good] });
    run.ask(Tool::ProposeBooking, &both);
    let waiting = run.gateway.waiting(ADLER);
    assert!(waiting[1]["notice"].is_null(), "{waiting:?}");
    run.gateway.decide(5, &human("ben"), true, false).unwrap();
    // The good notice as evidence, cited for nothing.
    let uncited = json!({ "id": 2, "reading": reading,
        "evidence": { "document": good, "fields": {} } });
    assert!(two(&mut run, 2, &uncited));
    // The good notice read and cited, with the strange one beside it.
    let mut plan = json!({
        "steps": [
            { "name": "notice", "tool": "read_document", "arguments": { "document": good } },
            { "name": "booking", "tool": "propose_booking", "arguments": {
                "id": 3, "sources": [strange],
                "reading": { "$from": "notice", "at": "/reading" },
                "evidence": { "$from": "notice", "at": "/evidence" },
            } },
        ],
        "return": ["booking"],
    });
    run.ask(Tool::RunPlan, &plan);
    run.gateway.show(ADLER, "ben");
    run.gateway.decide(3, &human("ben"), true, true).unwrap();
    assert!(run.gateway.awaits_second(ADLER, 3));
    // And alone it is one person's, who is shown which notice it was and
    // where that one asks to be paid.
    plan["steps"][1]["arguments"]["id"] = json!(4);
    plan["steps"][1]["arguments"]["sources"] = json!([]);
    run.ask(Tool::RunPlan, &plan);
    let brief = run
        .gateway
        .waiting(ADLER)
        .into_iter()
        .find(|w| w["reservation"] == 4)
        .unwrap();
    assert_eq!(brief["notice"], brief["shaped_by"][0]);
    assert!(brief["notice"].as_str().unwrap().starts_with("document of"));
    assert_eq!(brief["asks_payment_to"], json!([PAY_TO.replace(' ', "")]));
    assert!(brief["second_person"].is_null(), "{brief}");
}

#[test]
fn a_holding_is_not_named_by_the_beginning_of_anothers_name() {
    let mut run = Run::with(&notice(&format!("IBAN {PAY_TO}")));
    let notice = run.handle();
    let at = run.text.find("Kiefernweg Buyout Fonds III").unwrap();
    let mut reading: Value = serde_json::from_str(READING).unwrap();
    reading["fund"] = json!(41);
    let shorter = at + "Kiefernweg Buyout Fonds II".len();
    let args = json!({ "id": 1, "reading": reading, "evidence": { "document": notice,
        "fields": { "fund": { "at": [at, shorter], "confidence": 95 } } } });
    let said = run.ask(Tool::ProposeBooking, &args);
    assert_eq!(said["status"], "refused", "{said}");
    assert!(
        said["findings"]
            .to_string()
            .contains("does not name that holding"),
        "{said}"
    );
}

#[test]
fn a_name_written_another_way_is_not_another_person() {
    let mut run = Run::with(&notice(&format!("IBAN {ELSEWHERE}")));
    run.propose(1);
    run.gateway.decide(1, &human("ben"), true, true).unwrap();
    // The queue says who was first.
    assert_eq!(run.gateway.waiting(ADLER)[0]["first_approval_by"], "ben");
    for again in ["Ben", " ben ", "BEN"] {
        assert!(
            run.gateway.decide(1, &human(again), true, true).is_err(),
            "{again}"
        );
    }
    assert!(run.gateway.awaits_second(ADLER, 1));
    // Once its deadline has passed it waits for nobody.
    let late = run.gateway.book().clock() + laicai_gate::Config::default().reservation_timeout + 1;
    run.gateway.execute(Command::Expire { now: late }).unwrap();
    assert!(!run.gateway.awaits_second(ADLER, 1));
    assert!(run.gateway.decide(1, &human("clara"), true, true).is_err());
}
