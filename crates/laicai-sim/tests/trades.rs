//! Purchases and sales through the gateway: proposed by an agent, decided
//! by a person, and the same after a restart.

use laicai_book::Command;
use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_sim::fixture::{self, ADLER};
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

fn trade(id: u64, kind: &str, isin: &str, units: &str, amount: &str, costs: &str) -> Value {
    json!({ "id": id, "custodian": 0, "reading": {
        "kind": kind, "isin": isin, "units": units, "amount": amount, "costs": costs,
        "currency": "EUR", "effective": "2026-05-15",
    } })
}

/// A run of the demo office: what it had on disk before, and so far.
struct Run {
    gateway: Gateway,
    archive: Vec<u8>,
    journal: Vec<Command>,
}

impl Run {
    fn start(archive: Vec<u8>, mut journal: Vec<Command>) -> Run {
        let (world, setup) = fixture::office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        gateway.resume_log(&archive).unwrap();
        journal.extend(gateway.resume_book(&setup, &journal).unwrap());
        Run {
            gateway,
            archive,
            journal,
        }
    }

    fn stop(mut self) -> (Vec<u8>, Vec<Command>) {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
        (self.archive, self.journal)
    }

    fn ask(&mut self, tool: Tool, args: &Value) -> Value {
        self.gateway.call(tool, args).expect("the call is answered")["data"].clone()
    }

    /// Units held of `isin`, and cash, as `nav` has them.
    fn holds(&mut self, isin: &str) -> (String, String) {
        let nav = self.ask(Tool::Nav, &json!({}));
        let units = nav["positions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["isin"] == isin)
            .map_or("none".into(), |p| p["units"].as_str().unwrap().to_owned());
        (units, nav["cash"].as_str().unwrap().to_owned())
    }
}

fn approve(run: &mut Run, proposed: &Value) {
    let id = proposed["reservation"].as_u64().expect("it was reserved");
    run.gateway.decide(id, &ben(), true, true).expect("Ben may");
}

#[test]
fn a_purchase_changes_nothing_until_a_person_approves_it() {
    let mut run = Run::start(Vec::new(), Vec::new());
    assert_eq!(
        run.holds("DE000RHW0017"),
        ("150.000000".into(), "250252.96".into())
    );
    let buy = trade(1, "purchase", "DE000RHW0017", "10", "1250.00", "9.90");
    let proposed = run.ask(Tool::ProposeBooking, &buy);
    assert_eq!(proposed["status"], "reserved");
    assert_eq!(proposed["route"], "review");
    assert_eq!(
        run.holds("DE000RHW0017"),
        ("150.000000".into(), "250252.96".into())
    );
    assert_eq!(run.gateway.waiting(ADLER)[0]["reading"], buy["reading"]);

    approve(&mut run, &proposed);
    // 1 250.00 and 9.90 in charges left the cash; ten shares came.
    assert_eq!(
        run.holds("DE000RHW0017"),
        ("160.000000".into(), "248993.06".into())
    );
}

#[test]
fn a_trade_is_the_same_after_a_restart_whether_decided_or_waiting() {
    let mut first = Run::start(Vec::new(), Vec::new());
    // A security the Adlers never held, so its accounts are new too.
    let new = trade(1, "purchase", "DE000NRD0015", "2.5", "400.00", "0");
    let proposed = first.ask(Tool::ProposeBooking, &new);
    approve(&mut first, &proposed);
    let sell = trade(2, "sale", "DE000RHW0017", "50", "7000.00", "10.00");
    assert_eq!(first.ask(Tool::ProposeBooking, &sell)["status"], "reserved");
    let before = first.ask(Tool::Nav, &json!({}));
    let waiting = first.gateway.waiting(ADLER);
    assert_eq!(waiting.len(), 1);

    let (archive, journal) = first.stop();
    let mut second = Run::start(archive, journal);
    let mut after = second.ask(Tool::Nav, &json!({}));
    after["as_of"] = before["as_of"].clone();
    assert_eq!(after, before);
    assert_eq!(second.gateway.waiting(ADLER), waiting);
    assert_eq!(second.holds("DE000NRD0015").0, "2.500000");

    // The sale that waited can still be approved, and only once.
    let id = waiting[0]["reservation"].as_u64().unwrap();
    second.gateway.decide(id, &ben(), true, true).unwrap();
    assert!(second.gateway.decide(id, &ben(), true, true).is_err());
    assert_eq!(second.holds("DE000RHW0017").0, "100.000000");
    // Shares the first sale took cannot be sold again.
    let again = trade(3, "sale", "DE000RHW0017", "100.000001", "1.00", "0");
    let refused = second.ask(Tool::ProposeBooking, &again);
    assert_eq!(refused["status"], "refused");
    assert_eq!(
        refused["findings"][0],
        "only 100.000000 units of this are kept there"
    );
}

#[test]
fn what_cannot_be_paid_for_or_is_not_there_to_sell_is_refused_in_words() {
    let mut run = Run::start(Vec::new(), Vec::new());
    let dear = trade(1, "purchase", "DE000RHW0017", "1", "999999999.00", "0");
    let refused = run.ask(Tool::ProposeBooking, &dear);
    assert_eq!(refused["status"], "refused");
    assert!(
        refused["findings"][0]
            .as_str()
            .unwrap()
            .starts_with("this costs more than the")
    );
    let stranger = trade(2, "sale", "DE000NRD0015", "1", "10.00", "0");
    assert_eq!(
        run.ask(Tool::ProposeBooking, &stranger)["status"],
        "refused"
    );
    let mut unitless = trade(3, "sale", "DE000RHW0017", "1", "10.00", "0");
    unitless["reading"].as_object_mut().unwrap().remove("units");
    assert!(run.gateway.call(Tool::ProposeBooking, &unitless).is_err());
}

/// Found by the simulator: a fraction of a fund's unit makes cents that
/// the look-through splits between issuers, and `exposure` used to round
/// each issuer before adding them up.
#[test]
fn every_tool_gives_the_same_total_after_a_fraction_of_a_fund_is_sold() {
    let mut run = Run::start(Vec::new(), Vec::new());
    let mut sell = trade(1, "sale", "IE00WQETF011", "0.185", "13.90", "0");
    sell["custodian"] = json!(1);
    let proposed = run.ask(Tool::ProposeBooking, &sell);
    approve(&mut run, &proposed);
    let total = run.ask(Tool::Exposure, &json!({}))["total"].clone();
    assert_eq!(total, "158686.12");
    for by in ["country", "currency", "sector"] {
        assert_eq!(
            run.ask(Tool::Breakdown, &json!({ "by": by }))["total"],
            total,
            "by {by}"
        );
    }
}

/// A holding that was bought is in the journal. Writing it into the
/// office file as well would book it a second time, so the file is
/// refused, as any changed opening is.
#[test]
fn a_bought_holding_written_into_the_office_file_too_stops_the_restart() {
    let file = include_str!("../../../examples/office.json");
    let holding = CellId(3);
    let start = |file: &str, journal: &[Command]| {
        let (world, setup) = office::load(file).unwrap();
        let grant = Grant::new("copilot", holding, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &KEYS);
        gateway.resume_book(&setup, journal).map(|lacking| {
            let mut journal = journal.to_vec();
            journal.extend(lacking);
            (gateway, journal)
        })
    };
    let (mut gateway, mut journal) = start(file, &[]).unwrap();
    let buy = trade(1, "purchase", "IE00WQETF011", "10", "750.00", "0");
    let proposed = gateway.call(Tool::ProposeBooking, &buy).unwrap()["data"].clone();
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![holding],
    };
    let reservation = proposed["reservation"].as_u64().unwrap();
    gateway.decide(reservation, &ben, true, true).unwrap();
    journal.extend(gateway.drain_commands());

    // The same file opens it again, with the holding there.
    let (mut again, _) = start(file, &journal).unwrap();
    let nav = again.call(Tool::Nav, &json!({})).unwrap()["data"].clone();
    assert_eq!(nav["positions"][1]["units"], "10.000000");

    let mut changed: Value = serde_json::from_str(file).unwrap();
    let client = &mut changed["clients"][2];
    assert_eq!(client["cell"], 3);
    client["cash"]["EUR"] = json!("59250.00");
    let bought = json!({ "isin": "IE00WQETF011", "units": "10", "cost": "750.00" });
    client["holdings"].as_array_mut().unwrap().push(bought);
    let refused = start(&changed.to_string(), &journal).err().unwrap();
    assert!(refused.contains("opened differently"), "{refused}");
}

/// The units of a trade are a figure like its amount: a document can
/// vouch for them, and when none does, the reviewer is told.
#[test]
fn a_document_can_vouch_for_the_units_of_a_trade_and_is_missed_when_it_does_not() {
    let mut run = Run::start(Vec::new(), Vec::new());
    let cite = |needle: &str| {
        let from = fixture::NOTICE.find(needle).unwrap();
        json!({ "at": [from, from + needle.len()], "confidence": 99 })
    };
    let reading = json!({
        "kind": "sale", "isin": "DE000RHW0017", "units": "150", "amount": "330.00",
        "currency": "EUR", "effective": "2025-05-16",
    });
    let mut fields = json!({
        "isin": cite("DE000RHW0017"), "effective": cite("16.05.2025"),
        "amount": cite("330,00 EUR"), "units": cite("150"),
    });
    let rows = run.ask(Tool::Transactions, &json!({ "limit": 50 }));
    let memos: Vec<String> = rows["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["memo"].as_str().map(str::to_owned))
        .collect();
    // The agent cannot tell the memos apart; one of them is the notice.
    let propose = |run: &mut Run, id: u64, fields: &Value| {
        memos
            .iter()
            .filter_map(|memo| {
                let args = json!({ "id": id, "custodian": 0, "reading": reading,
                    "evidence": { "document": memo, "fields": fields } });
                run.gateway.call(Tool::ProposeBooking, &args).ok()
            })
            .map(|said| said["data"].clone())
            .find(|data| data["status"] == "reserved")
            .expect("the notice backs it")
    };
    let said = |data: &Value| data["findings"].to_string();
    let vouched = propose(&mut run, 1, &fields);
    assert!(!said(&vouched).contains("units"), "{vouched}");
    let id = vouched["reservation"].as_u64().unwrap();
    run.gateway.decide(id, &ben(), true, false).unwrap();

    fields.as_object_mut().unwrap().remove("units");
    let missed = propose(&mut run, 2, &fields);
    assert!(said(&missed).contains("units"), "{missed}");
}
