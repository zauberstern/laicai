//! What a portfolio was worth at the close of a day, the prices that say
//! so, and the return that is measured on those values.

use laicai_book::Command;
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_seal::archive::{Frame, frames};
use laicai_sim::fixture::{self, ADLER, RHEINWERK};
use laicai_wire::{Gateway, Keys, Taken, office};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

/// One family, one share and one in dollars. The share is priced on
/// three days; money comes on a day between two of them and goes on a
/// day after the last.
fn small() -> String {
    json!({
        "laicai_office": 1, "as_of": "2025-01-02",
        "issuers": [{ "id": 1, "name": "Rheinwerk AG" }, { "id": 2, "name": "Atlas Robotics Inc." }],
        "instruments": [
            { "id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG", "price": "100.00",
              "currency": "EUR", "issuer": 1, "prices": [
                { "date": "2025-01-10", "price": "110.00" },
                { "date": "2025-01-20", "price": "121.00" },
            ] },
            { "id": 2, "isin": "US00ATLAS005", "name": "Atlas Robotics Inc.", "price": "50.00",
              "currency": "USD", "issuer": 2 },
        ],
        "fx": [{ "from": "USD", "to": "EUR", "rate": "0.50" }],
        "clients": [{
            "cell": 1, "name": "Familie Sommerfeld", "base": "EUR", "cash": { "EUR": "1000.00" },
            "holdings": [{ "isin": "DE000RHW0017", "units": "10", "cost": "900.00" }],
            "transactions": [
                { "date": "2025-01-15", "received": "1105.00" },
                { "date": "2025-01-25", "paid": "500.00" },
            ],
        }],
    })
    .to_string()
}

fn gateway(file: &str) -> Gateway {
    let (world, _) = office::load(file).expect("the office loads");
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    Gateway::new(world, grant, Policy::shipped(), &KEYS)
}

fn ask(g: &mut Gateway, tool: Tool, args: &Value) -> Value {
    g.call(tool, args).expect("the call is answered")["data"].clone()
}

fn refused(g: &mut Gateway, tool: Tool, args: &Value) -> String {
    g.call(tool, args).expect_err("the call is refused").0
}

fn nav_on(g: &mut Gateway, day: &str) -> Value {
    ask(g, Tool::Nav, &json!({ "on": day }))
}

fn prices(lines: &[&str]) -> String {
    format!("date;isin;currency;price\n{}\n", lines.join("\n"))
}

#[test]
fn a_days_value_is_the_book_of_that_day_at_the_prices_of_that_day() {
    let mut g = gateway(&small());
    // What was held before the books open is not in them.
    assert_eq!(
        refused(&mut g, Tool::Nav, &json!({ "on": "2025-01-01" })),
        "the books open on 2025-01-02, and no day before it can be valued"
    );
    let opened = nav_on(&mut g, "2025-01-02");
    assert_eq!(
        (&opened["nav"], &opened["cash"], &opened["holdings"]),
        (&json!("2000.00"), &json!("1000.00"), &json!("1000.00"))
    );
    assert_eq!(opened["oldest_price"], "2025-01-02");
    // Ten shares at 110.00.
    let tenth = nav_on(&mut g, "2025-01-10");
    assert_eq!(tenth["nav"], "2100.00");
    assert_eq!(tenth["positions"][0]["value"], "1100.00");
    // The money that came on the fifteenth is there on the fifteenth and
    // not on the fourteenth, and the share is still at the tenth's price.
    assert_eq!(nav_on(&mut g, "2025-01-14")["cash"], "1000.00");
    let fifteenth = nav_on(&mut g, "2025-01-15");
    assert_eq!(fifteenth["cash"], "2105.00");
    assert_eq!(fifteenth["nav"], "3205.00");
    assert_eq!(fifteenth["on"], "2025-01-15");
    assert_eq!(fifteenth["oldest_price"], "2025-01-10");
    assert_eq!(nav_on(&mut g, "2025-01-25")["nav"], "2815.00");
    assert_eq!(
        refused(&mut g, Tool::Nav, &json!({ "on": "25.01.2025" })),
        "`on` must be a date, yyyy-mm-dd"
    );
}

#[test]
fn a_later_price_never_reaches_back() {
    let mut g = gateway(&small());
    // The nineteenth is valued at the tenth's 110.00, though the
    // twentieth's 121.00 is on file.
    let before = nav_on(&mut g, "2025-01-19");
    assert_eq!(before["holdings"], "1100.00");
    // A price for a later day changes no earlier day, and one for an
    // earlier day changes every day up to the next price.
    let later = g.receive_prices(&prices(&["2025-01-22;DE000RHW0017;EUR;150.00"]));
    assert_eq!(later.map(|p| (p.added, p.new)), Ok((1, true)));
    assert_eq!(nav_on(&mut g, "2025-01-19"), before);
    assert_eq!(nav_on(&mut g, "2025-01-21")["holdings"], "1210.00");
    assert_eq!(nav_on(&mut g, "2025-01-22")["holdings"], "1500.00");
    g.receive_prices(&prices(&["2025-01-12;DE000RHW0017;EUR;90.00"]))
        .unwrap();
    assert_eq!(nav_on(&mut g, "2025-01-11")["holdings"], "1100.00");
    assert_eq!(nav_on(&mut g, "2025-01-19")["holdings"], "900.00");
    assert_eq!(nav_on(&mut g, "2025-01-20")["holdings"], "1210.00");
}

#[test]
fn a_holding_with_no_price_yet_is_not_valued_at_nothing_or_at_a_later_one() {
    // The share's first price is for the end of June.
    let (mut world, setup) = fixture::office();
    let opening: Vec<_> = world.instruments.keys().copied().collect();
    world.prices = laicai_lens::prices::Prices::new();
    for id in opening {
        let day = if id == RHEINWERK {
            20_250_630
        } else {
            fixture::OPENED
        };
        let price = world.instruments[&id].price.minor();
        world.price_given(id, day, price);
    }
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    assert_eq!(
        refused(&mut g, Tool::Nav, &json!({ "on": "2025-03-31" })),
        "Rheinwerk AG has no price for 2025-03-31 or any day before it, so that day cannot be valued"
    );
    assert_eq!(nav_on(&mut g, "2025-06-30")["nav"], "408952.96");
    // And a return over days that cannot all be valued is not measured
    // on the ones that can.
    let why = refused(&mut g, Tool::Performance, &json!({}));
    assert!(
        why.starts_with("Rheinwerk AG has no price for 2025-01-02"),
        "{why}"
    );
    assert_eq!(
        ask(&mut g, Tool::Performance, &json!({ "from": "2025-06-30" }))["valuations"],
        3
    );
}

/// `nav` without its day and the price it reached back to.
fn bare(mut nav: Value) -> Value {
    let fields = nav.as_object_mut().unwrap();
    fields.remove("on");
    fields.remove("oldest_price");
    nav
}

#[test]
fn the_value_of_the_last_day_is_what_nav_says_now() {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    let now = ask(&mut g, Tool::Nav, &json!({}));
    assert_eq!(bare(nav_on(&mut g, "9999-12-31")), now);
    // And still after prices came: the latest of each is the price now.
    let file = prices(&[
        "2026-02-02;DE000RHW0017;EUR;131.00",
        "2026-02-03;DE000EUF1003;EUR;99.10",
        "2026-01-15;DE000ALP0012;EUR;40.00",
    ]);
    g.receive_prices(&file).unwrap();
    let after = ask(&mut g, Tool::Nav, &json!({}));
    assert_ne!(after["nav"], now["nav"]);
    // 150 x 11.00 - 1000 x 0.90 - 400 x 5.50
    assert_eq!(after["nav"], "407502.96");
    assert_eq!(bare(nav_on(&mut g, "9999-12-31")), after);
    assert_eq!(
        ask(&mut g, Tool::Custody, &json!({}))["total"],
        after["nav"]
    );
}

#[test]
fn a_return_is_measured_on_the_days_the_book_and_the_prices_give() {
    let mut g = gateway(&small());
    let args = json!({ "flows_at": "close", "values": true });
    let twr = ask(&mut g, Tool::Performance, &args);
    let day =
        |date: &str, value: &str, flow: &str| json!({ "date": date, "value": value, "flow": flow });
    assert_eq!(
        twr["values"],
        json!([
            // What the client brought, and what it was worth that evening.
            day("2025-01-02", "2000.00", "1900.00"),
            day("2025-01-10", "2100.00", "0.00"),
            day("2025-01-15", "3205.00", "1105.00"),
            day("2025-01-20", "3315.00", "0.00"),
            day("2025-01-25", "2815.00", "-500.00"),
        ])
    );
    // The fifteenth and the twenty-fifth have no price of their own.
    assert_eq!(
        (&twr["valuations"], &twr["carried_forward"]),
        (&json!(5), &json!(2))
    );
    // 2100/2000 x 2100/2100 x 3315/3205 x 3315/3315
    assert_eq!(twr["return_percent"], "8.60");
    // With money counted from the open of its day the same days link
    // otherwise: 2100/2000 x 3205/3205 x 3315/3205 x 2815/2815.
    let open = ask(&mut g, Tool::Performance, &json!({ "flows_at": "open" }));
    assert_eq!(open["return_percent"], "8.60");
    // 210.00 gained on 2000.00 and what 1105.00 was there for.
    let dietz = json!({ "flows_at": "close", "method": "modified_dietz" });
    assert_eq!(
        ask(&mut g, Tool::Performance, &dietz)["return_percent"],
        "8.47"
    );

    assert_eq!(
        refused(&mut g, Tool::Performance, &json!({})),
        "say whether money that came or went counts from the open or the close of its day: `flows_at`"
    );
    assert_eq!(
        refused(&mut g, Tool::Performance, &json!({ "flows_at": "noon" })),
        "`flows_at` must be open or close"
    );
    let short = json!({ "flows_at": "close", "from": "2025-01-21" });
    assert_eq!(
        refused(&mut g, Tool::Performance, &short),
        "a return needs two valuations on different days"
    );
}

#[test]
fn how_a_clients_returns_are_measured_is_not_chosen_with_the_question() {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    assert_eq!(
        refused(&mut g, Tool::Performance, &json!({ "flows_at": "open" })),
        "this client's returns are measured with money counted from the close of its day"
    );
    assert!(
        g.call(Tool::Performance, &json!({ "flows_at": "close" }))
            .is_ok()
    );
}

fn ben() -> Actor {
    Actor::Human {
        id: "ben".into(),
        cells: vec![ADLER],
    }
}

#[test]
fn a_capital_call_is_money_that_went_and_not_a_loss() {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    let before = ask(&mut g, Tool::Performance, &json!({}));
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "2500.00", "effective": "2026-02-10",
    });
    let proposal = json!({ "id": 1, "reading": call, "second_reading": call });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &proposal)["status"],
        "reserved"
    );
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");

    let after = ask(&mut g, Tool::Performance, &json!({ "values": true }));
    let last = after["values"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        last,
        json!({ "date": "2026-02-10", "value": "406452.96", "flow": "-2500.00" })
    );
    // One more day, on which nothing was gained or lost.
    assert_eq!(after["valuations"], 6);
    assert_eq!(after["return_percent"], before["return_percent"]);
}

#[test]
fn a_file_of_prices_books_nothing_and_is_taken_whole_or_not_at_all() {
    let mut g = gateway(&small());
    let (clock, worth) = (
        g.book().clock(),
        ask(&mut g, Tool::Nav, &json!({}))["nav"].clone(),
    );
    // The second line prices a dollar share in euros.
    let mixed = prices(&[
        "2025-02-03;DE000RHW0017;EUR;130.00",
        "2025-02-03;US00ATLAS005;EUR;55.00",
    ]);
    assert_eq!(
        g.take(&mixed).unwrap_err(),
        "line 3: US00ATLAS005 is priced in USD"
    );
    // The third line is no line.
    let torn = prices(&[
        "2025-02-03;DE000RHW0017;EUR;130.00",
        "2025-02-03;US00ATLAS005",
    ]);
    assert!(g.take(&torn).unwrap_err().starts_with("line 3: "));
    assert_eq!(ask(&mut g, Tool::Nav, &json!({}))["nav"], worth);

    // Securities the office does not have are counted and left.
    let good = prices(&[
        "2025-02-03;DE000RHW0017;EUR;130.00",
        "2025-02-03;US00ATLAS005;USD;55.00",
        "2025-02-03;FR0000000001;EUR;12.00",
    ]);
    let Ok(Taken::Prices(took)) = g.take(&good) else {
        panic!("a file of prices is taken as one");
    };
    assert_eq!(
        (took.added, took.corrected, took.unknown, took.new),
        (2, 0, 1, true)
    );
    assert_eq!(ask(&mut g, Tool::Nav, &json!({}))["nav"], "2905.00");
    assert_eq!(g.book().clock(), clock);
    assert_eq!(g.drain_commands(), []);
}

#[test]
fn the_same_file_twice_changes_nothing_and_an_old_file_cannot_undo_a_correction() {
    let mut g = gateway(&small());
    let first = prices(&["2025-02-03;DE000RHW0017;EUR;130.00"]);
    let corrected = prices(&["2025-02-03;DE000RHW0017;EUR;131.00"]);
    assert_eq!(
        g.receive_prices(&first).map(|p| (p.added, p.new)),
        Ok((1, true))
    );
    let took = g.receive_prices(&corrected).unwrap();
    assert_eq!((took.added, took.corrected, took.new), (0, 1, true));
    assert_eq!(nav_on(&mut g, "2025-02-03")["holdings"], "1310.00");
    // The first file again, as when the folder is read at the next start.
    let again = g.receive_prices(&first).unwrap();
    assert_eq!((again.added, again.corrected, again.new), (0, 0, false));
    assert_eq!(nav_on(&mut g, "2025-02-03")["holdings"], "1310.00");
}

/// The fixture office across restarts, with its log and journal.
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

    fn restart(mut self) -> Run {
        self.archive.extend(self.gateway.take_archive());
        self.journal.extend(self.gateway.drain_commands());
        Run::start(self.archive, self.journal)
    }
}

#[test]
fn prices_that_came_while_it_ran_are_there_after_a_restart() {
    let mut run = Run::start(Vec::new(), Vec::new());
    let first = prices(&["2026-02-02;DE000RHW0017;EUR;131.00"]);
    let corrected = prices(&["2026-02-02;DE000RHW0017;EUR;129.00"]);
    run.gateway.take(&first).unwrap();
    run.gateway.take(&corrected).unwrap();
    let nav = ask(&mut run.gateway, Tool::Nav, &json!({}));
    let year = ask(
        &mut run.gateway,
        Tool::Performance,
        &json!({ "values": true }),
    );
    assert_eq!(year["to"], "2026-02-02");

    // Neither file is handed in again, and the prices are there.
    let mut run = run.restart();
    assert_eq!(
        bare_clock(ask(&mut run.gateway, Tool::Nav, &json!({}))),
        bare_clock(nav.clone())
    );
    assert_eq!(
        ask(
            &mut run.gateway,
            Tool::Performance,
            &json!({ "values": true })
        ),
        year
    );
    // The folder is read again at a start, oldest name first. The file
    // that was corrected is known and does not come back.
    let again = run.gateway.take(&first);
    assert!(matches!(again, Ok(Taken::Prices(p)) if !p.new));
    assert_eq!(
        bare_clock(ask(&mut run.gateway, Tool::Nav, &json!({}))),
        bare_clock(nav.clone())
    );
    // Nor after another restart, which has nothing new in its log.
    let mut run = run.restart();
    assert_eq!(
        bare_clock(ask(&mut run.gateway, Tool::Nav, &json!({}))),
        bare_clock(nav)
    );
}

fn bare_clock(mut answer: Value) -> Value {
    answer.as_object_mut().unwrap().remove("as_of");
    answer
}

#[test]
fn a_correction_is_in_the_log_with_what_the_price_was() {
    let mut run = Run::start(Vec::new(), Vec::new());
    run.gateway
        .take(&prices(&[
            "2025-06-30;DE000RHW0017;EUR;125.00",
            "2025-06-30;DE000ALP0012;EUR;46.80",
        ]))
        .unwrap();
    let archive = run.gateway.take_archive();
    let events: Vec<Value> = frames(&archive)
        .flatten()
        .filter_map(|(_, frame)| match frame {
            Frame::Entry { payload, .. } => serde_json::from_slice(payload).ok(),
            Frame::Head { .. } => None,
        })
        .filter(|event: &Value| event["event"] == "prices")
        .collect();
    assert_eq!(events.len(), 1, "{events:?}");
    // Alpenbank's price was the one on file already and is not said again.
    assert_eq!(
        events[0]["prices"],
        json!([["DE000RHW0017", "2025-06-30", "125.00"]])
    );
    assert_eq!(
        events[0]["corrected"],
        json!([{ "isin": "DE000RHW0017", "date": "2025-06-30", "was": "124.50", "now": "125.00" }])
    );
    // The log ends on a signature, so the file is vouched for at once.
    assert!(matches!(
        frames(&archive).flatten().last(),
        Some((_, Frame::Head { .. }))
    ));
}

#[test]
fn a_corrected_price_restates_the_days_the_client_was_told_of() {
    let mut run = Run::start(Vec::new(), Vec::new());
    // September's close of the fund was 1.00 too high.
    run.gateway
        .take(&prices(&["2025-09-30;DE000EUF1003;EUR;100.90"]))
        .unwrap();
    let year = ask(&mut run.gateway, Tool::Performance, &json!({}));
    assert_eq!(
        year["restated"],
        json!([
            { "date": "2025-06-30",
              "was": { "value": "411417.96", "flow": "0.00" },
              "now": { "value": "411767.96", "flow": "0.00" } },
            { "date": "2025-09-30",
              "was": { "value": "412432.96", "flow": "0.00" },
              "now": { "value": "411432.96", "flow": "0.00" } },
        ])
    );
}

#[test]
fn the_office_file_gives_one_price_a_day_and_hands_in_no_values() {
    let at = |file: &str| {
        let wrong = office::load(file).unwrap_err();
        (wrong.at, wrong.why)
    };
    let good = small();
    let twice = good.replace(r#""date":"2025-01-20""#, r#""date":"2025-01-10""#);
    assert_ne!(twice, good);
    assert_eq!(at(&twice).0, "office.instruments[0].prices[1].date");
    // `price` is the price of the day the file is as of.
    let opening = good.replace(r#""date":"2025-01-10""#, r#""date":"2025-01-02""#);
    assert_eq!(at(&opening).0, "office.instruments[0].prices[0].date");
    let negative = good.replace(r#""price":"110.00""#, r#""price":"-110.00""#);
    assert_eq!(at(&negative).0, "office.instruments[0].prices[0].price");
    let fine = good.replace(r#""price":"110.00""#, r#""price":"110.001""#);
    assert_eq!(at(&fine).0, "office.instruments[0].prices[0].price");

    let handed = good.replace(
        r#""base":"EUR""#,
        r#""base":"EUR","valuations":{"flows_at":"close","known":[{"date":"2025-01-02","value":"2000.00"}]}"#,
    );
    let (place, why) = at(&handed);
    assert_eq!(place, "office.clients[0].valuations.known");
    assert!(why.starts_with("values are no longer handed in"), "{why}");
}

fn fixture_gateway() -> Gateway {
    let (world, setup) = fixture::office();
    let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
    let mut g = Gateway::new(world, grant, Policy::shipped(), &KEYS);
    g.resume_book(&setup, &[]).unwrap();
    g
}

#[test]
fn units_a_split_made_are_not_valued_at_the_price_from_before() {
    let mut g = fixture_gateway();
    // Two for one on the second of February: 150 shares become 300.
    let reading = json!({
        "kind": "split", "currency": "EUR", "isin": "DE000RHW0017", "from": 1, "to": 2,
        "price": "60.00", "cash_in_lieu": "0.00", "effective": "2026-02-02",
    });
    let proposal = json!({ "id": 1, "reading": reading, "second_reading": reading });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &proposal)["status"],
        "reserved"
    );
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");

    // The day before is what it was, and from the split on nothing is
    // said until the share has a price again: 300 at 120.00 would be
    // 18,000.00 that nobody has.
    assert_eq!(nav_on(&mut g, "2026-02-01")["nav"], "408952.96");
    let why = "Rheinwerk AG was split on 2026-02-02 and has no price for that day or since, so 2026-02-10 cannot be valued";
    assert_eq!(
        refused(&mut g, Tool::Nav, &json!({ "on": "2026-02-10" })),
        why
    );
    g.receive_prices(&prices(&["2026-02-05;DE000ALP0012;EUR;45.50"]))
        .unwrap();
    let year = refused(&mut g, Tool::Performance, &json!({}));
    assert!(
        year.starts_with("Rheinwerk AG was split on 2026-02-02"),
        "{year}"
    );

    g.receive_prices(&prices(&["2026-02-03;DE000RHW0017;EUR;60.00"]))
        .unwrap();
    assert_eq!(
        refused(&mut g, Tool::Nav, &json!({ "on": "2026-02-02" })),
        why.replace("2026-02-10", "2026-02-02")
    );
    assert_eq!(nav_on(&mut g, "2026-02-10")["nav"], "408952.96");
    assert_eq!(
        ask(&mut g, Tool::Performance, &json!({ "from": "2026-02-03" }))["return_percent"],
        "0.00"
    );
}

#[test]
fn cash_at_two_banks_is_worth_on_the_last_day_what_it_is_worth_now() {
    // 100.01 dollars at each of two banks, at half a euro to the dollar:
    // each is 50.00 on its own, half to even, and both at once would be
    // 100.01.
    let file = json!({
        "laicai_office": 1, "as_of": "2025-01-02",
        "custodians": [{ "id": 1, "name": "Nordsee Privatbank" }, { "id": 2, "name": "Limmat Bank" }],
        "fx": [{ "from": "USD", "to": "EUR", "rate": "0.50" }],
        "clients": [{
            "cell": 1, "name": "Familie Sommerfeld", "base": "EUR",
            "custody": [
                { "at": 1, "cash": { "USD": "100.01" } },
                { "at": 2, "cash": { "USD": "100.01" } },
            ],
        }],
    })
    .to_string();
    let mut g = gateway(&file);
    let now = ask(&mut g, Tool::Nav, &json!({}));
    assert_eq!(now["nav"], "100.00");
    assert_eq!(bare(nav_on(&mut g, "2030-01-01")), now);
    assert_eq!(ask(&mut g, Tool::Custody, &json!({}))["total"], now["nav"]);
}

#[test]
fn a_booking_dated_before_the_books_open_does_not_move_where_a_return_begins() {
    let mut g = fixture_gateway();
    let before = [
        ask(&mut g, Tool::Performance, &json!({ "values": true })),
        ask(
            &mut g,
            Tool::Performance,
            &json!({ "method": "modified_dietz" }),
        ),
    ];
    // A call the fund made the summer before, entered late.
    let call = json!({
        "kind": "capital_call", "fund": 40, "currency": "EUR",
        "amount": "2500.00", "effective": "2024-06-03",
    });
    let proposal = json!({ "id": 1, "reading": call, "second_reading": call });
    assert_eq!(
        ask(&mut g, Tool::ProposeBooking, &proposal)["status"],
        "reserved"
    );
    g.decide(1, &ben(), true, true)
        .expect("an adviser may post it");

    let after = ask(&mut g, Tool::Performance, &json!({ "values": true }));
    assert_eq!(after["from"], "2025-01-02");
    assert_eq!(after["valuations"], 5);
    // Every day is 2,500.00 lower, the first too, so nothing was lost.
    assert_eq!(after["values"][0]["value"], "406200.00");
    assert_eq!(after["values"][4]["value"], "406452.96");
    let dietz = ask(
        &mut g,
        Tool::Performance,
        &json!({ "method": "modified_dietz" }),
    );
    assert_eq!(dietz["return_percent"], before[1]["return_percent"]);
    assert_eq!(after["return_percent"], before[0]["return_percent"]);
}

#[test]
fn only_a_figure_that_changed_is_shown_as_restated() {
    // The client was told three figures: one for a day before the books
    // open, the opening day's without the money that came that day, and
    // one that is right.
    let told = r#""base":"EUR","valuations":{"flows_at":"close","reported":[
        {"date":"2024-12-31","value":"1950.00"},
        {"date":"2025-01-02","value":"2000.00"},
        {"date":"2025-01-10","value":"2100.00"}]}"#;
    let file = small().replace(r#""base":"EUR""#, told);
    let mut g = gateway(&file);
    let year = ask(&mut g, Tool::Performance, &json!({}));
    assert!(year.get("restated").is_none(), "{year}");
    // Told of a period that starts on a day money came, the money counts.
    let later = ask(&mut g, Tool::Performance, &json!({ "from": "2025-01-10" }));
    assert!(later.get("restated").is_none(), "{later}");
    let wrong = file.replace(r#""value":"2100.00""#, r#""value":"2100.00","flow":"5.00""#);
    let year = ask(&mut gateway(&wrong), Tool::Performance, &json!({}));
    assert_eq!(year["restated"][0]["date"], "2025-01-10", "{year}");
}

#[test]
fn the_same_prices_written_another_way_are_the_same_file() {
    let mut g = gateway(&small());
    let first = "date;isin;currency;price\n2025-02-03;DE000RHW0017;EUR;130.00\n2025-02-03;US00ATLAS005;USD;55.00\n";
    g.receive_prices(first).unwrap();
    g.receive_prices(&prices(&["2025-02-03;DE000RHW0017;EUR;131.00"]))
        .unwrap();
    // The vendor sends the first day again: other line ends, another
    // order, commas, a decimal written out further.
    let resent = "Date,ISIN,Currency,Price\r\n2025-02-03,us00atlas005,USD,55.0\r\n2025-02-03,DE000RHW0017,EUR,130.000\r\n";
    let again = g.receive_prices(resent).unwrap();
    assert_eq!((again.added, again.corrected, again.new), (0, 0, false));
    assert_eq!(
        nav_on(&mut g, "2025-02-03")["positions"][0]["value"],
        "1310.00"
    );
}

/// What a draft is told of figures that stand beside another day than their
/// own: the figure, and what it was served for.
fn elsewhere(g: &mut Gateway, draft: &str) -> Vec<(String, Value)> {
    let said = ask(g, Tool::VerifyClaims, &json!({ "text": draft }));
    assert_eq!(said["unsupported"], json!([]), "{draft}");
    let found = said["for_another_day"].as_array().unwrap();
    let one = |found: &Value| {
        let (at, text) = (&found["at"], found["text"].as_str().unwrap());
        assert!(draft[usize::try_from(at.as_u64().unwrap()).unwrap()..].starts_with(text));
        (text.to_owned(), found["served_for"].clone())
    };
    found.iter().map(one).collect()
}

#[test]
fn a_figure_is_held_to_the_day_it_was_served_for() {
    let mut g = gateway(&small());
    assert_eq!(nav_on(&mut g, "2025-01-10")["nav"], "2100.00");
    assert_eq!(nav_on(&mut g, "2025-01-15")["nav"], "3205.00");
    let marked = |g: &mut Gateway, draft: &str, figure: &str, day: &str| {
        let told = (figure.to_owned(), json!([day]));
        assert_eq!(elsewhere(g, draft), [told], "{draft}");
    };
    for fine in [
        "On 2025-01-15 the portfolio was worth 3,205.00 EUR.",
        "Am 15.01.2025 waren es 3.205 Euro, am 10.01.2025 noch 2.100 Euro.",
        // Nothing says which day is meant.
        "The portfolio is worth 2,100.00 EUR.",
        "It was worth 2,100.00 EUR. We met on 2025-01-15.",
        "It was worth 2,100.00 EUR\non 2025-01-15 we met",
    ] {
        assert_eq!(elsewhere(&mut g, fine), [], "{fine}");
    }
    let wrong = "On 2025-01-15 the portfolio was worth 2,100.00 EUR.";
    marked(&mut g, wrong, "2,100.00 EUR", "2025-01-10");
    let wrong = "Zum 10.01.2025 betrug das Vermögen 3,2 Tsd. Euro. Alles Gute!";
    assert_eq!(elsewhere(&mut g, wrong).len(), 1, "{wrong}");

    // What the portfolio is worth now is not what it was worth then, once
    // then was asked for. Before that nobody can tell.
    assert_eq!(ask(&mut g, Tool::Nav, &json!({}))["nav"], "2815.00");
    let today = "On 2025-01-25 the portfolio was worth 2,815.00 EUR.";
    assert_eq!(elsewhere(&mut g, today), []);
    let wrong = "On 2025-01-15 the portfolio was worth 2,815.00 EUR.";
    marked(&mut g, wrong, "2,815.00 EUR", "now");
    let wrong = "We present: on 2025-01-15 it was 2,815.00 EUR.";
    marked(&mut g, wrong, "2,815.00 EUR", "now");
    // Unless the sentence itself says that it speaks of today.
    let both = "Der aktuelle Wert ist 2.815 Euro, am 15.01.2025 waren es 3.205 Euro.";
    assert_eq!(elsewhere(&mut g, both), []);
    let both = "On 2025-01-15 it was 3,205.00 EUR, and now it is 2,815.00 EUR.";
    assert_eq!(elsewhere(&mut g, both), []);
    // The same figure for two days is right for both.
    assert_eq!(nav_on(&mut g, "2025-01-25")["nav"], "2815.00");
    assert_eq!(elsewhere(&mut g, today), []);

    // A payment is of its own day.
    ask(&mut g, Tool::Transactions, &json!({}));
    assert_eq!(elsewhere(&mut g, "Paid out on 2025-01-25: 500.00 EUR."), []);
    let wrong = "Paid out on 2025-01-15: 500.00 EUR.";
    marked(&mut g, wrong, "500.00 EUR", "2025-01-25");
    // Or of the period it fell in, which what the whole was worth is not.
    let fine = "Between 2025-01-10 and 2025-01-31 you were paid 500.00 EUR.";
    assert_eq!(elsewhere(&mut g, fine), []);
    let wrong = "From 2025-01-10 to 2025-01-31 it was 3,205.00 EUR.";
    marked(&mut g, wrong, "3,205.00 EUR", "2025-01-15");
    let wrong = "From 2025-01-01 to 2025-01-10 you were paid 500.00 EUR.";
    marked(&mut g, wrong, "500.00 EUR", "2025-01-25");
    for fine in [
        "Since 2025-01-10 you were paid 500.00 EUR.",
        "Bis zum 31.01.2025 gingen 500 Euro an Sie.",
    ] {
        assert_eq!(elsewhere(&mut g, fine), [], "{fine}");
    }
    for wrong in [
        "Seit dem 26.01.2025 gingen 500 Euro an Sie.",
        "By 2025-01-20 you were paid 500.00 EUR.",
        "In the letter of 2025-01-31 it was 500.00 EUR.",
    ] {
        assert_eq!(elsewhere(&mut g, wrong).len(), 1, "{wrong}");
    }
}

#[test]
fn what_is_tried_on_a_copy_does_not_move_a_figure_off_its_day() {
    let mut g = gateway(&small());
    nav_on(&mut g, "2025-01-15");
    assert_eq!(ask(&mut g, Tool::Nav, &json!({}))["nav"], "2815.00");
    let sale = json!({
        "kind": "sale", "isin": "DE000RHW0017", "currency": "EUR",
        "units": "1", "amount": "100.00", "effective": "2025-02-03",
    });
    let tried = ask(
        &mut g,
        Tool::WhatIf,
        &json!({ "events": [{ "reading": sale }] }),
    );
    assert_eq!(tried["now"]["nav"], "2815.00", "{tried}");
    let wrong = "On 2025-01-15 the portfolio was worth 2,815.00 EUR.";
    let told = ("2,815.00 EUR".to_owned(), json!(["now"]));
    assert_eq!(elsewhere(&mut g, wrong), [told]);
}

#[test]
fn a_figure_served_for_many_days_names_the_last_few() {
    let mut g = gateway(&small());
    for day in 25..=31 {
        nav_on(&mut g, &format!("2025-01-{day}"));
    }
    let worth = nav_on(&mut g, "2025-01-31")["nav"].clone();
    let draft = format!("On 2025-01-02 it was {} EUR.", worth.as_str().unwrap());
    let said = ask(&mut g, Tool::VerifyClaims, &json!({ "text": draft }));
    let found = &said["for_another_day"][0];
    assert_eq!(found["served_for"].as_array().unwrap().len(), 5, "{said}");
    assert_eq!(found["served_for"][4], "2025-01-31");
    assert_eq!(found["and_earlier"], 2);
}

#[test]
fn a_figure_once_served_for_no_day_fits_any() {
    let mut g = gateway(&small());
    let known = ask(&mut g, Tool::Overview, &json!({}));
    assert!(known.to_string().contains("2815.00"), "{known}");
    assert_eq!(nav_on(&mut g, "2025-01-15")["nav"], "3205.00");
    assert_eq!(nav_on(&mut g, "2025-01-25")["nav"], "2815.00");
    // What the overview says of today is no reason to forget the day.
    ask(&mut g, Tool::Custody, &json!({}));
    let draft = "On 2025-01-15 it was 2,815.00 EUR.";
    let found = elsewhere(&mut g, draft);
    assert_eq!(found[0].1, json!(["now", "2025-01-25"]));
    // A limit belongs to no day.
    ask(&mut g, Tool::Exposure, &json!({ "limit_percent": 37 }));
    assert_eq!(elsewhere(&mut g, "On 2025-01-15 the limit was 37 %."), []);
}

#[test]
fn a_return_is_held_to_its_period_and_a_sum_to_the_days_of_its_parts() {
    let mut g = gateway(&small());
    let january = json!({ "from": "2025-01-02", "to": "2025-01-20", "flows_at": "close" });
    let told = ask(&mut g, Tool::Performance, &january);
    let rate = told["return_percent"].as_str().unwrap().to_owned();
    let of = |from: &str, to: &str| format!("From {from} to {to} it returned {rate} %.");
    assert_eq!(elsewhere(&mut g, &of("2025-01-02", "2025-01-20")), []);
    assert_eq!(elsewhere(&mut g, &format!("By 2025-01-20: {rate} %.")), []);
    for (from, to) in [("2025-01-10", "2025-01-20"), ("2025-01-02", "2025-01-25")] {
        let found = elsewhere(&mut g, &of(from, to));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, json!(["2025-01-02 to 2025-01-20"]));
    }

    for wrong in [
        format!("From 2025-01-02 it returned {rate} % until 2025-01-10."),
        format!("Seit dem 02.01.2025 waren es {rate} %, Stand 10.01.2025."),
    ] {
        assert_eq!(elsewhere(&mut g, &wrong).len(), 1, "{wrong}");
    }
    // Since its first day, and not by then.
    let since = format!("Since 2025-01-02 it returned {rate} %.");
    assert_eq!(elsewhere(&mut g, &since), []);
    let by = format!("By 2025-01-02 it had returned {rate} %.");
    assert_eq!(elsewhere(&mut g, &by).len(), 1);
    // Two returns in one sentence, each by its own end.
    let shorter = json!({ "from": "2025-01-02", "to": "2025-01-10", "flows_at": "close" });
    let other = ask(&mut g, Tool::Performance, &shorter)["return_percent"].clone();
    let other = other.as_str().unwrap();
    let two = format!("By 2025-01-10 it was {other} % and by 2025-01-20 {rate} %.");
    assert_eq!(elsewhere(&mut g, &two), []);
    let twice = format!("By 20.01.2025 (January 20, 2025) it was {rate} %.");
    assert_eq!(elsewhere(&mut g, &twice), []);

    nav_on(&mut g, "2025-01-10");
    nav_on(&mut g, "2025-01-15");
    let of = json!(["2100.00", "3205.00"]);
    ask(
        &mut g,
        Tool::Calculate,
        &json!({ "op": "difference", "of": of }),
    );
    let grew = "Between 2025-01-10 and 2025-01-15 it came to 1,105.00 EUR less.";
    assert_eq!(elsewhere(&mut g, &grew.replace("1,105", "-1,105")), []);
    let share = json!({ "op": "share", "of": ["1000.00", "2100.00"] });
    assert_eq!(ask(&mut g, Tool::Calculate, &share)["result"], "47.62");
    assert_eq!(elsewhere(&mut g, "Cash on 2025-01-10: 47.62 %."), []);
    let found = elsewhere(&mut g, "Cash on 2025-01-15: 47.62 %.");
    assert_eq!(found, [("47.62 %".to_owned(), json!(["2025-01-10"]))]);
}
