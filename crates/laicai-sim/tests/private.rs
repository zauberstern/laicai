//! Holdings without a price: a buyout fund part-way through its life, a
//! young dollar fund under water, and a farm nobody has valued. What was
//! promised, called and sent back is the book's and exact; what the stake
//! is worth is the manager's and dated.

use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_wire::{Gateway, Keys, office};
use serde_json::{Value, json};

const FILE: &str = include_str!("../../../examples/three-banks.json");
const FAMILY: CellId = CellId(1);

fn gateway(file: &str) -> Gateway {
    let (world, _) = office::load(file).expect("the office loads");
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let grant = Grant::new("copilot", FAMILY, &Tool::ALL, 1_000, 1);
    Gateway::new(world, grant, Policy::shipped(), &keys)
}

fn ask(g: &mut Gateway, tool: Tool, args: &Value) -> Value {
    g.call(tool, args).expect("the call is answered")["data"].clone()
}

fn holding(report: &Value, fund: u64) -> Value {
    report["holdings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["fund"] == fund)
        .unwrap_or_else(|| panic!("no holding {fund}: {report}"))
        .clone()
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![FAMILY],
    }
}

#[test]
fn a_fund_mid_life_shows_what_the_book_knows_and_what_the_manager_said() {
    let mut g = gateway(FILE);
    let report = ask(&mut g, Tool::PrivateAssets, &json!({}));
    let buyout = holding(&report, 40);
    assert_eq!(buyout["name"], "Kiefernweg Buyout Fonds III");
    assert_eq!(buyout["committed"], "500000.00");
    assert_eq!(buyout["called"], "375000.00");
    assert_eq!(buyout["distributed"], "150000.00");
    // 500,000 less 375,000 called, plus the 20,000 that may be called again.
    assert_eq!(buyout["unfunded"], "145000.00");
    assert_eq!(
        buyout["valued"],
        json!({
            "on": "2024-09-30", "stated": "395000.00",
            "flows_since": 0, "carried_forward": "395000.00",
        })
    );
    assert_eq!(
        (&buyout["dpi"], &buyout["rvpi"], &buyout["tvpi"]),
        (&json!("0.40"), &json!("1.05"), &json!("1.45"))
    );
    // 14.850688...% by fifty-digit arithmetic done elsewhere.
    assert_eq!(buyout["rate_percent"], "14.85");
    assert_eq!(buyout["exact_to_the_last_digit"], true);

    // Four and a half months in and five per cent down is a poor year.
    let young = holding(&report, 41);
    assert_eq!(young["currency"], "USD");
    assert_eq!(young["rate_percent"], "-12.27");
    assert_eq!(young["tvpi"], "0.95");

    // The farm pays rent and has never been valued. No rate is made up.
    let farm = holding(&report, 42);
    assert_eq!(farm["distributed"], "123000.00");
    assert_eq!(farm["dpi"], "0.15");
    assert_eq!(farm["unfunded"], "0.00");
    assert!(farm.get("valued").is_none() && farm.get("rate_percent").is_none());
    assert_eq!(
        farm["rate_unmeasured"],
        "nobody has said what the stake is worth"
    );
}

#[test]
fn what_can_still_be_called_is_set_against_the_cash_there_is() {
    let mut g = gateway(FILE);
    let report = ask(&mut g, Tool::PrivateAssets, &json!({}));
    // 145,000 euros and 150,000 dollars at 0.92.
    assert_eq!(report["unfunded"], "283000.00");
    // 84,000 and 12,500 in euros, 40,000 dollars.
    assert_eq!(report["cash"], "133300.00");
    assert_eq!(report["uncovered"], "149700.00");
    // 395,000 euros and 47,500 dollars; the farm adds nothing nobody stated.
    assert_eq!(report["carried_forward"], "438700.00");
    // Listed wealth is a different figure and is not changed by any of this.
    let nav = ask(&mut g, Tool::Nav, &json!({}));
    assert_eq!(ask(&mut g, Tool::Custody, &json!({}))["total"], nav["nav"]);
}

#[test]
fn a_capital_call_is_paid_from_one_bank_and_carries_the_valuation_forward() {
    let mut g = gateway(FILE);
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "50000.00", "effective": "2025-02-14",
    });
    let proposal = json!({ "id": 1, "custodian": 1, "reading": call, "second_reading": call });
    let answer = ask(&mut g, Tool::ProposeBooking, &proposal);
    assert_eq!(answer["status"], "reserved", "{answer}");
    // Reserved is not called: the promise is untouched until a person posts.
    let waiting = holding(&ask(&mut g, Tool::PrivateAssets, &json!({})), 40);
    assert_eq!(waiting["called"], "375000.00");
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");

    let after = holding(&ask(&mut g, Tool::PrivateAssets, &json!({})), 40);
    assert_eq!(after["called"], "425000.00");
    assert_eq!(after["unfunded"], "95000.00");
    assert_eq!(after["committed"], "500000.00");
    assert_eq!(
        after["valued"],
        json!({
            "on": "2024-09-30", "stated": "395000.00",
            "flows_since": 1, "carried_forward": "445000.00",
        })
    );
    // 13.453197...% by the same fifty-digit arithmetic.
    assert_eq!(after["rate_percent"], "13.45");
    let banks = ask(&mut g, Tool::Custody, &json!({}));
    assert_eq!(banks["custodians"][0]["cash"], "34000.00");
    assert_eq!(banks["custodians"][1]["cash"], "12500.00");
}

#[test]
fn a_call_is_refused_beyond_the_promise_or_from_a_stranger() {
    let mut g = gateway(FILE);
    let propose = |g: &mut Gateway, id: u64, fund: u64, amount: &str| {
        let call = json!({
            "kind": "capital_call", "fund": fund, "currency": "EUR",
            "amount": amount, "effective": "2025-02-14",
        });
        g.call(
            Tool::ProposeBooking,
            &json!({ "id": id, "custodian": 1, "reading": call, "second_reading": call }),
        )
    };
    let beyond = propose(&mut g, 1, 40, "145000.01").unwrap()["data"].clone();
    assert_eq!(beyond["status"], "refused", "{beyond}");
    assert!(beyond.to_string().contains("still uncalled"), "{beyond}");
    // The farm is fully drawn.
    let drawn = propose(&mut g, 2, 42, "1.00").unwrap()["data"].clone();
    assert_eq!(drawn["status"], "refused", "{drawn}");
    // Fund 99 is nobody's.
    assert!(
        propose(&mut g, 3, 99, "1.00")
            .unwrap_err()
            .0
            .contains("private holding")
    );
    // The dollar fund does not call in euros.
    let wrong = propose(&mut g, 4, 41, "1.00").unwrap()["data"].clone();
    assert_eq!(wrong["status"], "refused", "{wrong}");
}

#[test]
fn a_recallable_distribution_can_be_called_again() {
    let mut g = gateway(FILE);
    let paid = json!({
        "kind": "distribution", "fund": 40, "currency": "EUR",
        "amount": "40000.00", "recallable": "15000.00", "effective": "2025-03-31",
    });
    let proposal = json!({ "id": 1, "custodian": 2, "reading": paid, "second_reading": paid });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &proposal)["status"],
        "reserved"
    );
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");
    let after = holding(&ask(&mut g, Tool::PrivateAssets, &json!({})), 40);
    assert_eq!(after["distributed"], "190000.00");
    assert_eq!(after["unfunded"], "160000.00");
    assert_eq!(after["valued"]["carried_forward"], "355000.00");
    assert_eq!(
        ask(&mut g, Tool::Custody, &json!({}))["custodians"][1]["cash"],
        "52500.00"
    );
}

/// An office with one client and one commitment, with this history.
fn one_fund(called: &Value, distributed: &Value, valued: &Value) -> String {
    json!({
        "laicai_office": 1, "as_of": "2025-01-02",
        "private_holdings": [{ "id": 40, "name": "Kiefernweg Buyout Fonds III", "currency": "EUR" }],
        "clients": [{
            "cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "cash": { "EUR": "1000.00" },
            "commitments": [{
                "to": 40, "committed": "100000.00",
                "called": called, "distributed": distributed, "valued": valued,
            }],
        }],
    })
    .to_string()
}

#[test]
fn when_two_rates_fit_neither_is_named() {
    // Paid 16, got 100 a year later, paid 100 a year after that, and the
    // stake is now worth nothing: 25 % fits, and so does 400 %.
    let file = one_fund(
        &json!([
            { "date": "2021-01-01", "amount": "16.00" },
            { "date": "2023-01-01", "amount": "100.00" },
        ]),
        &json!([{ "date": "2022-01-01", "amount": "100.00" }]),
        &json!([{ "date": "2023-01-01", "value": "0.00" }]),
    );
    let report = ask(&mut gateway(&file), Tool::PrivateAssets, &json!({}));
    let fund = holding(&report, 40);
    assert!(fund.get("rate_percent").is_none(), "{fund}");
    assert_eq!(
        fund["rate_unmeasured"],
        "more than one rate fits these cash flows"
    );
}

#[test]
fn the_office_file_is_held_to_what_a_commitment_can_be() {
    let call = json!([{ "date": "2021-01-01", "amount": "1000.00" }]);
    let none = json!([]);
    let at = |file: &str| office::load(file).unwrap_err().at;
    let good = one_fund(&call, &none, &none);
    assert!(office::load(&good).is_ok());
    let commitment = "office.clients[0].commitments[0]";
    // More called than promised: the book itself refuses the overdraft.
    let over = one_fund(
        &json!([{ "date": "2021-01-01", "amount": "100000.01" }]),
        &none,
        &none,
    );
    assert_eq!(at(&over), format!("{commitment}.called[0]"));
    // A call dated after the office opens is a booking, not history.
    let later = one_fund(
        &json!([{ "date": "2025-01-03", "amount": "1.00" }]),
        &none,
        &none,
    );
    assert_eq!(at(&later), format!("{commitment}.called[0]"));
    // More recallable than was paid.
    let recall = json!([{ "date": "2022-01-01", "amount": "10.00", "recallable": "10.01" }]);
    assert_eq!(
        at(&one_fund(&call, &recall, &none)),
        format!("{commitment}.distributed[0].recallable")
    );
    // Two valuations for one day.
    let twice = json!([
        { "date": "2024-06-30", "value": "1.00" }, { "date": "2024-06-30", "value": "2.00" },
    ]);
    assert_eq!(
        at(&one_fund(&call, &none, &twice)),
        format!("{commitment}.valued")
    );
    assert_eq!(
        at(&good.replace(r#""to":40"#, r#""to":41"#)),
        format!("{commitment}.to")
    );
}

#[test]
fn the_first_screen_is_its_parts_side_by_side_and_no_more_than_them() {
    let mut g = gateway(FILE);
    let screen = ask(&mut g, Tool::Overview, &json!({}));
    let nav = ask(&mut g, Tool::Nav, &json!({}));
    let cents = |v: &Value| -> i128 { v.as_str().unwrap().replace('.', "").parse().unwrap() };
    assert_eq!(screen["listed"], nav["nav"]);
    assert_eq!(screen["private"], "438700.00");
    assert_eq!(cents(&screen["wealth"]), cents(&nav["nav"]) + 43_870_000);
    assert_eq!(screen["uncovered"], "149700.00");
    assert_eq!(screen["custodians"].as_array().unwrap().len(), 3);
    assert_eq!(screen["issuers"][0]["issuer"], "Rheinwerk AG");
    assert_eq!(holding(&screen, 40)["rate_percent"], "14.85");

    // A session that may not read private holdings does not get them by
    // asking for the page they are on.
    let (world, _) = office::load(FILE).unwrap();
    let keys = Keys {
        notary: [1; 32],
        pseudonyms: [2; 32],
    };
    let narrow = Grant::new(
        "copilot",
        FAMILY,
        &[Tool::Overview, Tool::Nav, Tool::Custody, Tool::Exposure],
        1_000,
        1,
    );
    let mut g = Gateway::new(world, narrow, Policy::shipped(), &keys);
    let refused = g.call(Tool::Overview, &json!({})).unwrap_err().0;
    assert!(refused.contains("private_assets"), "{refused}");
}
