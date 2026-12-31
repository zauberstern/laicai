//! A day's files from two banks, handed to a server that is running:
//! filed as they came, held against the book, and what they report
//! proposed for a person without a figure passing through the agent.

use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_wire::bank::Kind;
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const OFFICE: &str = include_str!("../../../examples/three-banks.json");
const HOLDINGS: &str = include_str!("../../../examples/inbox/nordsee-20261223-holdings.fin");
const MOVEMENTS: &str = include_str!("../../../examples/inbox/nordsee-20261223-movements.fin");
const CASH: &str = include_str!("../../../examples/inbox/nordsee-20261223-cash.fin");
const OTHER_HOLDINGS: &str = include_str!("../../../examples/inbox/limmat-20261223-holdings.fin");
const OTHER_CASH: &str = include_str!("../../../examples/inbox/limmat-20261223-cash.fin");
const DAY: [&str; 5] = [HOLDINGS, MOVEMENTS, CASH, OTHER_HOLDINGS, OTHER_CASH];

const FAMILY: CellId = CellId(1);
const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

fn gateway() -> Gateway {
    gateway_of(OFFICE)
}

fn gateway_of(office: &str) -> Gateway {
    let (world, _) = office::load(office).expect("the office loads");
    let grant = Grant::new("copilot", FAMILY, &Tool::ALL, u64::MAX, 1);
    Gateway::new(world, grant, Policy::shipped(), &KEYS)
}

fn ask(g: &mut Gateway, tool: Tool, args: &Value) -> Value {
    g.call(tool, args).expect("the call is answered")["data"].clone()
}

fn refusal(g: &mut Gateway, tool: Tool, args: &Value) -> String {
    g.call(tool, args).expect_err("it is refused").0
}

/// The handles of the client's documents, by what `read_document` says
/// each is and the custodian it is from.
fn filed(g: &mut Gateway) -> Vec<(String, u64, String)> {
    let listed = ask(g, Tool::Transactions, &json!({ "limit": 50 }));
    listed["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let handle = row["document"].as_str().unwrap().to_owned();
            let read = ask(g, Tool::ReadDocument, &json!({ "document": handle }));
            let kind = read["kind"].as_str().unwrap().to_owned();
            (kind, read["custodian"].as_u64().unwrap(), handle)
        })
        .collect()
}

fn handle(g: &mut Gateway, kind: &str, custodian: u64) -> String {
    let found = filed(g)
        .into_iter()
        .find(|(k, c, _)| k == kind && *c == custodian);
    found.expect("it was filed").2
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![FAMILY],
    }
}

#[test]
fn a_days_files_are_filed_with_the_client_whose_account_they_name() {
    let mut g = gateway();
    for file in DAY {
        let received = g.receive(file).unwrap();
        assert!(received.new);
        assert_eq!((received.cell, received.date), (FAMILY, 20_261_223));
    }
    assert_eq!(g.receive(CASH).unwrap().kind, Kind::Cash);
    let kinds: Vec<(String, u64)> = filed(&mut g).into_iter().map(|(k, c, _)| (k, c)).collect();
    assert_eq!(kinds.len(), 5);
    assert!(kinds.contains(&("movements_statement".into(), 2)));
    assert!(kinds.contains(&("cash_statement".into(), 3)));
    // Nothing is booked for a file.
    assert_eq!(g.drain_commands(), []);

    let stranger = HOLDINGS.replace("4400-118-07", "4400-118-08");
    assert_eq!(
        g.receive(&stranger).unwrap_err(),
        "the account it names is not one the office file has"
    );
    assert!(g.receive("Dividende Rheinwerk AG").is_err());
}

#[test]
fn the_same_file_twice_changes_nothing() {
    let mut g = gateway();
    for file in DAY {
        g.receive(file).unwrap();
    }
    let (documents, log) = (filed(&mut g), g.archive().len());
    for file in DAY {
        assert!(!g.receive(file).unwrap().new);
    }
    assert_eq!(filed(&mut g), documents);
    // Reading them was logged; receiving them again was not.
    let asked = g.archive().len();
    for file in DAY {
        g.receive(file).unwrap();
    }
    assert_eq!(g.archive().len(), asked);
    assert!(asked > log);
}

#[test]
fn a_file_is_held_against_the_book_and_only_for_what_it_covers() {
    let mut g = gateway();
    for file in DAY {
        g.receive(file).unwrap();
    }
    // The second bank's files agree with the book, each for its part: a
    // statement of holdings says nothing of cash, nor one of dollars of euros.
    for kind in ["holdings_statement", "cash_statement"] {
        let document = handle(&mut g, kind, 3);
        let report = ask(&mut g, Tool::Reconcile, &json!({ "document": document }));
        assert_eq!(report["clean"], true, "{report}");
        assert_eq!(
            (&report["custodian"], &report["agreed"]),
            (&json!(3), &json!(1))
        );
        assert_eq!(
            (&report["kind"], &report["dated"]),
            (&json!(kind), &json!("2026-12-23"))
        );
    }
    // The first bank bought twenty shares the book does not know of.
    let document = handle(&mut g, "holdings_statement", 2);
    let report = ask(&mut g, Tool::Reconcile, &json!({ "document": document }));
    assert_eq!(report["agreed"], 1);
    assert_eq!(
        report["breaks"],
        json!([{ "kind": "position", "isin": "DE000ALP0012", "name": "Alpenbank AG", "book": "900.000000" }])
    );
    let cash = handle(&mut g, "cash_statement", 2);
    let report = ask(&mut g, Tool::Reconcile, &json!({ "document": cash }));
    assert_eq!(
        report["breaks"],
        json!([{ "kind": "cash", "currency": "EUR", "book": "12500.00" }])
    );
    // What the file says is not something the agent was told, so it is
    // not something the agent can be backed on.
    let claim = json!({ "text": "Die Bank weist 11.585,10 EUR aus, das Buch 12.500,00 EUR." });
    let checked = ask(&mut g, Tool::VerifyClaims, &claim).to_string();
    assert!(
        checked.contains("11.585,10") && !checked.contains("12.500,00"),
        "{checked}"
    );
    // Nor is a security the office has never heard of named back.
    let strange = HOLDINGS.replace("DE000ALP0012", "XX0000SECRET");
    g.receive(&strange).unwrap();
    let listed = ask(&mut g, Tool::Transactions, &json!({ "limit": 1 }));
    let report = ask(
        &mut g,
        Tool::Reconcile,
        &json!({ "document": listed["documents"][0]["document"] }),
    );
    assert!(!report.to_string().contains("SECRET"), "{report}");
    assert!(
        report["breaks"].to_string().contains("unknown_instrument"),
        "{report}"
    );

    let both = json!({ "document": cash, "cash": [] });
    assert!(refusal(&mut g, Tool::Reconcile, &both).contains("not both"));
    let elsewhere = json!({ "document": cash, "custodian": 3 });
    assert!(refusal(&mut g, Tool::Reconcile, &elsewhere).contains("is from custodian 2"));
    let moved = handle(&mut g, "movements_statement", 2);
    let said = refusal(&mut g, Tool::Reconcile, &json!({ "document": moved }));
    assert!(said.contains("reports movements"), "{said}");
}

#[test]
fn what_a_file_reports_is_proposed_without_its_figures_and_closes_the_difference() {
    let mut g = gateway();
    for file in DAY {
        g.receive(file).unwrap();
    }
    let moved = handle(&mut g, "movements_statement", 2);
    let read = ask(&mut g, Tool::ReadDocument, &json!({ "document": moved }));
    assert_eq!(read["movements"], 1);
    let one = json!({ "document": moved, "movement": 1 });
    let read = ask(&mut g, Tool::ReadDocument, &one);
    assert_eq!(
        (&read["kind"], &read["custodian"]),
        (&json!("purchase"), &json!(2))
    );
    assert!(!read.to_string().contains("914"), "{read}");
    let none = json!({ "document": moved, "movement": 2 });
    assert_eq!(
        refusal(&mut g, Tool::ReadDocument, &none),
        "the file has 1 movements"
    );

    let plan = |id: u64, custodian: u64| {
        json!({
            "steps": [
                { "name": "file", "tool": "read_document", "arguments": one },
                { "name": "booking", "tool": "propose_booking", "arguments": {
                    "id": id, "custodian": custodian,
                    "reading": { "$from": "file", "at": "/reading" },
                    "evidence": { "$from": "file", "at": "/evidence" },
                } },
            ],
            "return": ["booking"],
        })
    };
    // At another bank than the one that sent the file, it is refused.
    let wrong = ask(&mut g, Tool::RunPlan, &plan(1, 1))["results"][0]["data"].clone();
    assert_eq!(wrong["status"], "refused", "{wrong}");
    let booking = ask(&mut g, Tool::RunPlan, &plan(2, 2))["results"][0]["data"].clone();
    assert_eq!(booking["status"], "reserved", "{booking}");
    // A bank's file is text from outside: it waits for a person who read it.
    assert_eq!(booking["route"], "review");
    assert!(g.decide(2, &ben(), false, true).is_err());
    g.decide(2, &ben(), true, true).unwrap();

    for kind in ["holdings_statement", "cash_statement"] {
        let document = handle(&mut g, kind, 2);
        let report = ask(&mut g, Tool::Reconcile, &json!({ "document": document }));
        assert_eq!(report["clean"], true, "{report}");
    }
}

#[test]
fn a_reading_the_file_does_not_report_is_refused_whatever_it_cites() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    let reading = json!({
        "kind": "purchase", "isin": "DE000ALP0012", "units": "20", "amount": "914.90",
        "currency": "EUR", "effective": "2026-12-23",
    });
    let propose = |g: &mut Gateway, id: u64, reading: &Value| {
        let args = json!({ "id": id, "custodian": 2, "reading": reading,
            "evidence": { "document": moved, "fields": {} } });
        ask(g, Tool::ProposeBooking, &args)
    };
    for (n, (field, value)) in [
        ("kind", "sale"),
        ("units", "200"),
        ("amount", "91.49"),
        ("effective", "2026-12-24"),
        ("isin", "DE000RHW0017"),
        ("costs", "5.00"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut forged = reading.clone();
        forged[field] = json!(value);
        let said = propose(&mut g, 10 + n as u64, &forged);
        assert_eq!(said["status"], "refused", "{field}: {said}");
        assert_eq!(
            said["findings"],
            json!(["the bank's file reports no such movement"])
        );
    }
    assert_eq!(propose(&mut g, 1, &reading)["status"], "reserved");
}

#[test]
fn a_restart_files_the_inbox_again_and_logs_nothing_twice() {
    let mut first = gateway();
    for file in DAY {
        first.receive(file).unwrap();
    }
    // The log's head is signed with the next answer.
    ask(&mut first, Tool::Nav, &json!({}));
    let archive = first.take_archive();

    let mut second = gateway();
    second.resume_log(&archive).unwrap();
    for file in DAY {
        assert!(second.receive(file).unwrap().new, "new to this run");
    }
    assert!(second.take_archive().is_empty(), "and not to the log");
    assert_eq!(filed(&mut second).len(), 5);
}

#[test]
fn a_statement_of_the_euro_account_says_nothing_of_the_dollars_kept_there() {
    let mut office: Value = serde_json::from_str(OFFICE).unwrap();
    office["clients"][0]["custody"][2]["cash"]["EUR"] = json!("75.00");
    let mut g = gateway_of(&office.to_string());
    g.receive(OTHER_CASH).unwrap();
    let document = handle(&mut g, "cash_statement", 3);
    let report = ask(&mut g, Tool::Reconcile, &json!({ "document": document }));
    assert_eq!(
        (&report["clean"], &report["agreed"]),
        (&json!(true), &json!(1)),
        "{report}"
    );
    // Given by hand, a statement is taken to be the whole of it.
    let by_hand = json!({ "custodian": 3, "cash": [{ "currency": "USD", "amount": "40000.00" }],
        "positions": [{ "isin": "US00ATLAS005", "units": "150" }] });
    assert_eq!(ask(&mut g, Tool::Reconcile, &by_hand)["clean"], false);
}

/// A plan that reads movement `n` of `file` and proposes it as `id`.
fn plan(file: &str, n: u64, id: u64) -> Value {
    json!({
        "steps": [
            { "name": "file", "tool": "read_document", "arguments": { "document": file, "movement": n } },
            { "name": "booking", "tool": "propose_booking", "arguments": {
                "id": id, "custodian": 2,
                "reading": { "$from": "file", "at": "/reading" },
                "evidence": { "$from": "file", "at": "/evidence" },
            } },
        ],
        "return": ["booking"],
    })
}

fn booking(g: &mut Gateway, file: &str, n: u64, id: u64) -> Value {
    ask(g, Tool::RunPlan, &plan(file, n, id))["results"][0]["data"].clone()
}

#[test]
fn a_movement_the_bank_reports_once_is_booked_once() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    assert_eq!(booking(&mut g, &moved, 1, 1)["status"], "reserved");
    // While it waits, and once it is booked.
    let again = booking(&mut g, &moved, 1, 2);
    assert_eq!(again["status"], "refused", "{again}");
    assert_eq!(
        again["findings"],
        json!(["the bank reports this movement once, and proposal 1 is of it"])
    );
    // The reviewer is shown that the bank reported it.
    assert!(g.waiting(FAMILY)[0]["bank_movement"].is_string());
    g.decide(1, &ben(), true, true).unwrap();
    assert_eq!(booking(&mut g, &moved, 1, 3)["status"], "refused");
    // The week's file reports it too, in other bytes. It is one movement.
    let weekly = MOVEMENTS
        .replace("SEME//M261223A", "SEME//W2652")
        .replace("STAT//20261223/20261223", "STAT//20261221/20261227");
    assert!(g.receive(&weekly).unwrap().new);
    let listed = ask(&mut g, Tool::Transactions, &json!({ "limit": 1 }));
    let weekly = listed["documents"][0]["document"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(weekly, moved);
    assert_eq!(booking(&mut g, &weekly, 1, 4)["status"], "refused");
}

#[test]
fn a_movement_is_known_by_its_figures_whatever_the_agent_says_it_read() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    g.receive(HOLDINGS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    let holdings = handle(&mut g, "holdings_statement", 2);
    let mut plan = |id: u64, custodian: u64, more: Value| {
        let mut booking = json!({
            "id": id, "custodian": custodian, "reading": { "$from": "file", "at": "/reading" },
        });
        let more = more.as_object().unwrap().clone();
        booking.as_object_mut().unwrap().extend(more);
        let args = json!({ "return": ["booking"], "steps": [
            { "name": "file", "tool": "read_document",
              "arguments": { "document": moved, "movement": 1 } },
            { "name": "booking", "tool": "propose_booking", "arguments": booking },
        ] });
        let done = ask(&mut g, Tool::RunPlan, &args);
        done["results"][0]["data"].clone()
    };
    let elsewhere = plan(1, 1, json!({}));
    assert_eq!(elsewhere["status"], "refused", "{elsewhere}");
    assert_eq!(plan(2, 2, json!({}))["status"], "reserved");
    let once = json!(["the bank reports this movement once, and proposal 2 is of it"]);
    assert_eq!(plan(3, 2, json!({}))["findings"], once);
    // Another file as the evidence, or none of them named at all.
    let other = json!({ "evidence": { "document": holdings, "fields": {} } });
    assert_eq!(plan(4, 2, other)["status"], "refused");
    let own = json!({ "evidence": { "$from": "file", "at": "/evidence" } });
    assert_eq!(plan(5, 2, own)["findings"], once);
    assert!(g.waiting(FAMILY)[0]["bank_movement"].is_string());
}

#[test]
fn a_reviewer_is_told_of_a_trade_that_the_file_behind_it_does_not_report() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    let mut propose = |id: u64, costs: &str| {
        let reading = json!({
            "kind": "purchase", "isin": "DE000ALP0012", "units": "20", "amount": "914.90",
            "currency": "EUR", "effective": "2026-12-23", "costs": costs,
        });
        let args = json!({ "id": id, "custodian": 2, "reading": reading, "sources": [moved] });
        let told = ask(&mut g, Tool::ProposeBooking, &args);
        assert_eq!(told["status"], "reserved", "{told}");
        g.decide(id, &ben(), false, false).unwrap();
        told["findings"]
            .to_string()
            .contains("reports no such trade")
    };
    assert!(!propose(1, "0.00"));
    assert!(propose(2, "0.01"));
}

#[test]
fn nothing_an_agent_can_ask_changes_while_a_sealed_amount_waits() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    let look = |g: &mut Gateway| {
        let trade = json!({ "isin": "DE000RHW0017", "side": "buy", "units": "1" });
        let mut seen: Vec<String> = [
            (Tool::Nav, json!({})),
            (Tool::Exposure, json!({})),
            (Tool::Transactions, json!({})),
            (Tool::Custody, json!({})),
            (Tool::PrivateAssets, json!({})),
            (Tool::Performance, json!({})),
            (Tool::Overview, json!({})),
            (Tool::CheckTrade, trade),
        ]
        .iter()
        .map(|(tool, args)| {
            let said = format!("{:?}", g.call(*tool, args).map(|a| a["data"].clone()));
            // Which entry of the log it goes by.
            let parts = said.split("\"as_of\": Number(").enumerate();
            let parts = parts.map(|(n, part)| match part.split_once(')') {
                Some((_, rest)) if n > 0 => rest,
                _ => part,
            });
            parts.collect()
        })
        .collect();
        for (kind, units, amount) in [
            ("purchase", "1", "99999999.00"),
            ("sale", "99999999", "1.00"),
        ] {
            let args = json!({ "id": 900, "custodian": 2, "reading": {
                "kind": kind, "isin": "DE000RHW0017", "units": units, "amount": amount,
                "currency": "EUR", "effective": "2026-12-23" } });
            let told = ask(g, Tool::ProposeBooking, &args);
            assert_eq!(told["status"], "refused");
            seen.push(told["findings"].to_string());
        }
        seen
    };
    // The first look is worked out in full, and says so.
    look(&mut g);
    let before = look(&mut g);
    assert!(
        before
            .iter()
            .any(|said| said.contains("the 12500.00 EUR in cash"))
    );
    assert_eq!(booking(&mut g, &moved, 1, 1)["status"], "reserved");
    let (after, reads) = (look(&mut g), before.len() - 2);
    for (after, before) in after[..reads].iter().zip(&before) {
        assert_eq!(after, before);
    }
    // How much is left is what was there, less the sealed amount.
    for told in &after[reads..] {
        assert!(!told.contains(|c: char| c.is_ascii_digit()), "{told}");
    }
}

#[test]
fn two_texts_of_one_bank_and_day_have_two_names() {
    let mut g = gateway();
    let again = MOVEMENTS.replace("SEME//M261223A", "SEME//M261223B");
    g.receive(MOVEMENTS).unwrap();
    g.receive(&again).unwrap();
    let files: Vec<String> = filed(&mut g).into_iter().map(|(_, _, h)| h).collect();
    let args = json!({ "id": 1, "custodian": 2, "sources": files, "reading": {
        "kind": "fee", "amount": "1.00", "currency": "EUR", "effective": "2026-12-23" } });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &args)["status"],
        "reserved"
    );
    let by = g.waiting(FAMILY)[0]["shaped_by"].clone();
    assert_eq!(by.as_array().unwrap().len(), 2, "{by}");
}

#[test]
fn a_trade_that_two_banks_report_is_one_at_each() {
    let mut g = gateway();
    // The same trade in the account at the third bank.
    let theirs = MOVEMENTS.replace("4400-118-07", "CH-0835-220417-USD");
    assert_ne!(theirs, MOVEMENTS);
    g.receive(MOVEMENTS).unwrap();
    g.receive(&theirs).unwrap();
    let (two, three) = (
        handle(&mut g, "movements_statement", 2),
        handle(&mut g, "movements_statement", 3),
    );
    let reading = json!({
        "kind": "purchase", "isin": "DE000ALP0012", "units": "20", "amount": "914.90",
        "currency": "EUR", "effective": "2026-12-23",
    });
    let mut propose = |id: u64, sources: Value| {
        let args = json!({ "id": id, "custodian": 2, "reading": reading, "sources": sources });
        ask(&mut g, Tool::ProposeBooking, &args)["status"].clone()
    };
    assert_eq!(propose(1, json!([three])), "refused");
    assert_eq!(propose(2, json!([three, two])), "reserved");
}

#[test]
fn what_a_plan_learned_from_a_reconciled_file_is_marked_as_that() {
    let mut g = gateway();
    g.receive(HOLDINGS).unwrap();
    let file = handle(&mut g, "holdings_statement", 2);
    // Straight from the report, and by way of a step between.
    let direct = json!({ "$from": "report", "at": "/breaks/0/isin" });
    let around = json!({ "$from": "nav", "at": "/positions/0/isin" });
    for (id, isin) in [(1, direct), (2, around)] {
        let plan = json!({ "return": ["booking"], "steps": [
            { "name": "report", "tool": "reconcile", "arguments": { "document": file } },
            { "name": "nav", "tool": "nav", "arguments": { "top": { "$from": "report", "at": "/agreed" } } },
            { "name": "booking", "tool": "propose_booking", "arguments": {
                "id": id, "custodian": 2, "reading": {
                    "kind": "purchase", "isin": isin, "units": "2", "amount": "91.49",
                    "currency": "EUR", "effective": "2026-12-23",
                },
            } },
        ] });
        let done = ask(&mut g, Tool::RunPlan, &plan);
        assert_eq!(done["results"][0]["data"]["status"], "reserved", "{done}");
        let waiting = g.waiting(FAMILY);
        let brief = waiting.iter().find(|w| w["reservation"] == id).unwrap();
        let by = brief["shaped_by"][0].as_str().unwrap();
        assert!(
            by.starts_with("document of 2026-12-23 from custodian 2, holdings_statement ("),
            "{by}"
        );
    }
}

#[test]
fn a_movement_whose_proposal_was_declined_can_be_proposed_again() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    assert_eq!(booking(&mut g, &moved, 1, 1)["status"], "reserved");
    g.decide(1, &ben(), false, false).unwrap();
    let again = booking(&mut g, &moved, 1, 2);
    assert_eq!(again["status"], "reserved", "{again}");
}

#[test]
fn a_movement_that_is_no_plain_trade_is_counted_and_left_to_a_person() {
    let mut g = gateway();
    let reversed = MOVEMENTS.replace(":22H::REDE//RECE", ":22H::REDE//RECE\n:25D::MOVE//REVE");
    g.receive(&reversed).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    let read = ask(&mut g, Tool::ReadDocument, &json!({ "document": moved }));
    assert_eq!(read["movements"], 1);
    let one = json!({ "document": moved, "movement": 1 });
    let read = ask(&mut g, Tool::ReadDocument, &one);
    assert_eq!(read, json!({ "kind": "other_movement", "custodian": 2 }));
    let said = refusal(&mut g, Tool::RunPlan, &plan(&moved, 1, 1));
    assert!(
        said.contains("step `file`") && said.contains("for a person"),
        "{said}"
    );
    // And saying it is a purchase does not make it one.
    let reading = json!({
        "kind": "purchase", "isin": "DE000ALP0012", "units": "20", "amount": "914.90",
        "currency": "EUR", "effective": "2026-12-23",
    });
    let args = json!({ "id": 1, "custodian": 2, "reading": reading,
        "evidence": { "document": moved, "fields": {} } });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &args)["status"],
        "refused"
    );
}

#[test]
fn a_file_is_one_that_came_as_a_file() {
    // A notice in the office file worded like a bank's statement.
    let mut office: Value = serde_json::from_str(OFFICE).unwrap();
    let notice = json!({ "date": "2026-12-23", "text": MOVEMENTS });
    match office["clients"][0].get_mut("documents") {
        Some(Value::Array(documents)) => documents.push(notice),
        _ => office["clients"][0]["documents"] = json!([notice]),
    }
    let mut g = gateway_of(&office.to_string());
    let listed = ask(&mut g, Tool::Transactions, &json!({ "limit": 50 }));
    let lookalike = listed["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["date"] == "2026-12-23")
        .expect("the notice is listed")["document"]
        .clone();
    let read = json!({ "document": lookalike });
    let said = refusal(&mut g, Tool::ReadDocument, &read);
    assert!(said.contains("not a notice this reader can read"), "{said}");
    let said = refusal(&mut g, Tool::Reconcile, &json!({ "document": lookalike }));
    assert!(said.contains("is not a bank's statement"), "{said}");
    let reading = json!({
        "kind": "purchase", "isin": "DE000ALP0012", "units": "20", "amount": "914.90",
        "currency": "EUR", "effective": "2026-12-23",
    });
    let args = json!({ "id": 1, "custodian": 2, "reading": reading,
        "evidence": { "document": lookalike, "fields": {} } });
    // Held to its places like any notice, and it cites none: what waits
    // is not marked as something a bank reported.
    ask(&mut g, Tool::ProposeBooking, &args);
    assert!(
        g.waiting(FAMILY)
            .iter()
            .all(|w| w["bank_movement"].is_null())
    );
}

#[test]
fn a_refused_step_does_not_say_what_the_file_said() {
    let mut g = gateway();
    g.receive(MOVEMENTS).unwrap();
    let moved = handle(&mut g, "movements_statement", 2);
    for leak in ["/reading/amount", "/reading/isin", "/reading/units"] {
        let mut plan = plan(&moved, 1, 1);
        plan["steps"][1]["arguments"]["sources"] = json!([{ "$from": "file", "at": leak }]);
        let said = refusal(&mut g, Tool::RunPlan, &plan);
        assert!(said.contains("step `booking` was refused"), "{said}");
        for figure in ["914", "DE000ALP0012", "20"] {
            assert!(!said.contains(figure), "{said}");
        }
    }
    // A refusal of a step that was given nothing sealed still says why.
    let mut plan = plan(&moved, 1, 1);
    plan["steps"][1]["arguments"] = json!({ "id": 0 });
    let said = refusal(&mut g, Tool::RunPlan, &plan);
    assert!(said.contains("`id` is required"), "{said}");
}

#[test]
fn a_file_about_two_accounts_is_filed_with_neither() {
    let mut g = gateway();
    let other = ":16S:SUBSAFE\n:16R:SUBSAFE\n:97A::SAFE//CH-0835-220417-USD\n:16S:SUBSAFE\n-}";
    let both = HOLDINGS.replace(":16S:SUBSAFE\n-}", other);
    assert_ne!(both, HOLDINGS);
    let said = g.receive(&both).unwrap_err();
    assert!(said.contains("more than one account"), "{said}");
    assert_eq!(g.documents_of(FAMILY), 0);
}
