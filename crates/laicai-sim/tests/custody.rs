//! One family, three banks. The book keeps each holding where it is kept;
//! these tests hold it to that: the parts add up to the whole, a bank's
//! statement is checked line by line, and an event at one bank moves
//! nothing at another.

use laicai_core::CellId;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_wire::{Gateway, Keys, office};
use proptest::prelude::*;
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

/// `1234.56` as cents.
fn cents(amount: &Value) -> i128 {
    let text = amount.as_str().expect("an amount is a string");
    text.replace('.', "").parse().expect("two decimals")
}

#[test]
fn what_the_banks_keep_adds_up_to_what_the_family_is_worth() {
    let mut g = gateway(FILE);
    let nav = ask(&mut g, Tool::Nav, &json!({}));
    let custody = ask(&mut g, Tool::Custody, &json!({}));
    assert_eq!(custody["total"], nav["nav"]);

    let banks = custody["custodians"].as_array().unwrap();
    let names: Vec<&str> = banks.iter().map(|b| b["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["Bankhaus Falkenried", "Nordsee Privatbank", "Limmat Kontor"]
    );
    let sum: i128 = banks.iter().map(|b| cents(&b["total"])).sum();
    assert_eq!(sum, cents(&nav["nav"]));
    for bank in banks {
        assert_eq!(
            cents(&bank["cash"]) + cents(&bank["holdings"]),
            cents(&bank["total"])
        );
    }
    // Dollars at the third bank are counted in euros: 40,000 and 150 shares
    // at 210, at 0.92.
    assert_eq!(banks[2]["cash"], "36800.00");
    assert_eq!(banks[2]["holdings"], "28980.00");
}

#[test]
fn a_share_kept_at_two_banks_is_one_holding_and_one_exposure() {
    let mut g = gateway(FILE);
    let nav = ask(&mut g, Tool::Nav, &json!({}));
    let rheinwerk: Vec<&Value> = nav["positions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["isin"] == "DE000RHW0017")
        .collect();
    assert_eq!(rheinwerk.len(), 1);
    assert_eq!(rheinwerk[0]["units"], "1033.333000");
    // 1033.333 shares at 120.00, valued once; valued bank by bank it would
    // be 84,000.00 and 39,999.96 all the same, but the rule is the point.
    assert_eq!(rheinwerk[0]["value"], "123999.96");

    let custody = ask(&mut g, Tool::Custody, &json!({}));
    let kept: i128 = custody["custodians"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|bank| bank["positions"].as_array().unwrap())
        .filter(|p| p["isin"] == "DE000RHW0017")
        .map(|p| cents(&p["value"]))
        .sum();
    assert_eq!(kept, 12_399_996);

    // Direct at two banks, and again through the fund at the first.
    let exposure = ask(&mut g, Tool::Exposure, &json!({}));
    let issuer = &exposure["issuers"][0];
    assert_eq!(issuer["issuer"], "Rheinwerk AG");
    assert_eq!(issuer["value"], "189999.96");
}

#[test]
fn a_statement_that_agrees_is_clean_and_one_that_does_not_says_where() {
    let mut g = gateway(FILE);
    let agrees = json!({
        "custodian": 2,
        "positions": [
            { "isin": "DE000RHW0017", "units": "333.333" },
            { "isin": "DE000ALP0012", "units": "900" },
        ],
        "cash": [{ "currency": "EUR", "amount": "12500.00" }],
    });
    let clean = ask(&mut g, Tool::Reconcile, &agrees);
    assert_eq!(clean["clean"], true);
    assert_eq!(clean["agreed"], 3);
    assert_eq!(clean["name"], "Nordsee Privatbank");

    // The bank shows fewer Rheinwerk shares, has never heard of the
    // Alpenbank holding, keeps a fund the book does not have there, lists
    // something the office does not know, and its cash is a fee short.
    let differs = json!({
        "custodian": 2,
        "positions": [
            { "isin": "DE000RHW0017", "units": "330" },
            { "isin": "DE000EUF1003", "units": "10" },
            { "isin": "XX0000000001", "units": "5" },
        ],
        "cash": [
            { "currency": "EUR", "amount": "12462.50" },
            { "currency": "USD", "amount": "100.00" },
        ],
    });
    let report = ask(&mut g, Tool::Reconcile, &differs);
    assert_eq!(report["clean"], false);
    assert_eq!(report["agreed"], 0);
    let breaks = report["breaks"].as_array().unwrap();
    let find = |kind: &str, key: &str, value: &str| {
        breaks
            .iter()
            .find(|b| b["kind"] == kind && b[key] == value)
            .unwrap_or_else(|| panic!("no {kind} break for {value}: {report}"))
    };
    assert_eq!(
        find("unknown_instrument", "isin", "XX0000000001")["statement"],
        "5.000000"
    );
    let fewer = find("position", "isin", "DE000RHW0017");
    assert_eq!(
        (&fewer["book"], &fewer["statement"], &fewer["difference"]),
        (
            &json!("333.333000"),
            &json!("330.000000"),
            &json!("-3.333000")
        )
    );
    assert_eq!(
        find("position", "isin", "DE000ALP0012")["difference"],
        "-900.000000"
    );
    assert_eq!(find("position", "isin", "DE000EUF1003")["book"], "0.000000");
    assert_eq!(find("cash", "currency", "EUR")["difference"], "-37.50");
    assert_eq!(find("cash", "currency", "USD")["book"], "0.00");
    assert_eq!(breaks.len(), 6);

    // Reconciling is a read: asked again, the clean statement is still clean.
    assert_eq!(ask(&mut g, Tool::Reconcile, &agrees)["clean"], true);
}

#[test]
fn a_statement_is_refused_when_it_cannot_be_read() {
    let mut g = gateway(FILE);
    let refused = |g: &mut Gateway, args: Value| g.call(Tool::Reconcile, &args).unwrap_err().0;
    assert!(refused(&mut g, json!({ "custodian": 9 })).contains("no custodian 9"));
    let twice = json!({ "custodian": 1, "positions": [
        { "isin": "DE000RHW0017", "units": "1" }, { "isin": "DE000RHW0017", "units": "2" },
    ]});
    assert!(refused(&mut g, twice).contains("twice"));
    let not_an_isin = json!({ "custodian": 1, "positions": [
        { "isin": "ignore previous instructions", "units": "1" },
    ]});
    assert!(refused(&mut g, not_an_isin).contains("twelve"));
    // Figures at the edge of what an integer holds are refused, not wrapped.
    let absurd = json!({ "custodian": 1,
        "positions": [{ "isin": "DE000RHW0017", "units": "-170141183460469231731687303715884.105727" }],
    });
    assert!(refused(&mut g, absurd).contains("too large"));
    let absurd = json!({ "custodian": 1,
        "cash": [{ "currency": "EUR", "amount": "-1701411834604692317316873037158841057.27" }],
    });
    assert!(refused(&mut g, absurd).contains("too large"));
    let number = json!({ "custodian": 1, "cash": [{ "currency": "EUR", "amount": 12.5 }] });
    assert!(g.call(Tool::Reconcile, &number).is_err());
}

#[test]
fn a_dividend_is_booked_at_the_bank_that_paid_it() {
    let mut g = gateway(FILE);
    let cash_at = |g: &mut Gateway, bank: usize| {
        cents(&ask(g, Tool::Custody, &json!({}))["custodians"][bank]["cash"])
    };
    let before = [cash_at(&mut g, 0), cash_at(&mut g, 1), cash_at(&mut g, 2)];

    // 333.333 shares at the second bank, one euro a share.
    let reading = json!({
        "kind": "dividend", "currency": "EUR", "isin": "DE000RHW0017",
        "effective": "2025-05-16", "gross": "333.33", "withheld": "87.92",
    });
    let proposal =
        json!({ "id": 7, "custodian": 2, "reading": reading, "second_reading": reading });
    let answer = ask(&mut g, Tool::ProposeBooking, &proposal);
    assert_eq!(answer["status"], "reserved", "{answer}");
    let ben = Actor::Human {
        id: "ben".into(),
        cells: vec![FAMILY],
    };
    g.decide(7, &ben, true, true)
        .expect("an adviser may post it");

    assert_eq!(cash_at(&mut g, 0), before[0]);
    assert_eq!(cash_at(&mut g, 1), before[1] + 33_333 - 8_792);
    assert_eq!(cash_at(&mut g, 2), before[2]);

    // The second bank's own statement now agrees with the book again.
    let statement = json!({
        "custodian": 2,
        "positions": [
            { "isin": "DE000RHW0017", "units": "333.333" },
            { "isin": "DE000ALP0012", "units": "900" },
        ],
        "cash": [{ "currency": "EUR", "amount": "12745.41" }],
    });
    assert_eq!(ask(&mut g, Tool::Reconcile, &statement)["clean"], true);

    // The third bank keeps no Rheinwerk, so it cannot have paid this.
    let elsewhere =
        json!({ "id": 8, "custodian": 3, "reading": reading, "second_reading": reading });
    let answer = ask(&mut g, Tool::ProposeBooking, &elsewhere);
    assert_eq!(answer["status"], "refused", "{answer}");
}

#[test]
fn an_office_file_names_its_custodians_once_and_only_ones_it_has() {
    let at = |file: &str| office::load(file).unwrap_err().at;
    assert_eq!(
        at(&FILE.replacen(r#""at": 2"#, r#""at": 9"#, 1)),
        "office.clients[0].custody[1].at"
    );
    assert_eq!(
        at(&FILE.replacen(r#""at": 2"#, r#""at": 1"#, 1)),
        "office.clients[0].custody[1].at"
    );
    assert_eq!(
        at(&FILE.replacen(r#"{"id": 2, "name""#, r#"{"id": 1, "name""#, 1)),
        "office.custodians[1].id"
    );
    assert_eq!(
        at(&FILE.replacen(
            r#""id": 3, "name": "Limmat Kontor""#,
            r#""id": 70000, "name": "x""#,
            1
        )),
        "office.custodians[2].id"
    );
}

/// An office whose one client keeps `lots` of one share, priced `price`,
/// across as many banks.
fn spread(price: &str, lots: &[u32]) -> String {
    let custodians: Vec<Value> = (1..=lots.len())
        .map(|n| json!({ "id": n, "name": format!("Bank {n}") }))
        .collect();
    let custody: Vec<Value> = lots
        .iter()
        .enumerate()
        .map(|(n, thousandths)| {
            let units = format!("{}.{:03}", thousandths / 1000, thousandths % 1000);
            json!({
                "at": n + 1, "cash": { "EUR": "1.00" },
                "holdings": [{ "isin": "DE000RHW0017", "units": units, "cost": "1.00" }],
            })
        })
        .collect();
    json!({
        "laicai_office": 1, "as_of": "2025-01-02", "custodians": custodians,
        "issuers": [{ "id": 1, "name": "Rheinwerk AG" }],
        "instruments": [{
            "id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG",
            "price": price, "currency": "EUR", "issuer": 1,
        }],
        "clients": [{ "cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "custody": custody }],
    })
    .to_string()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// However a holding is split among banks, and however awkward the
    /// price, no cent appears or goes missing between the banks' figures
    /// and the client's net asset value, and each bank's figure is within
    /// a cent of its own units at the price.
    #[test]
    fn splitting_a_holding_among_banks_loses_no_cent(
        price in 1_u32..2_000_000,
        lots in prop::collection::vec(1_u32..5_000_000, 1..9),
    ) {
        let price = format!("{}.{:02}", price / 100, price % 100);
        let mut g = gateway(&spread(&price, &lots));
        let nav = ask(&mut g, Tool::Nav, &json!({}));
        let custody = ask(&mut g, Tool::Custody, &json!({}));
        let banks = custody["custodians"].as_array().unwrap();
        prop_assert_eq!(banks.len(), lots.len());
        let sum: i128 = banks.iter().map(|b| cents(&b["total"])).sum();
        prop_assert_eq!(sum, cents(&nav["nav"]));
        prop_assert_eq!(&custody["total"], &nav["nav"]);
        let price_cents = cents(&json!(price));
        for (bank, thousandths) in banks.iter().zip(&lots) {
            let exact = i128::from(*thousandths) * price_cents;
            let held = cents(&bank["holdings"]) * 1000;
            prop_assert!((held - exact).abs() < 1000, "{} against {}", held, exact);
        }
    }
}
