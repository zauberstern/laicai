//! What the books said before can be said again: a statement as it was
//! known at the time, and an answer an agent was once given.

use laicai_book::{Command, Transfer, code};
use laicai_core::{Currency, Rounding, TransferId};
use laicai_flow::{Actor, Grant, Policy, Tool};
use laicai_gate::chart;
use laicai_seal::archive::{self, Frame};
use laicai_seal::{Log, Notary};
use laicai_sim::fixture::{self, ADLER, BRANDT};
use laicai_wire::past::{Again, Question, archived, reproduce, statement};
use laicai_wire::{Gateway, Keys};
use serde_json::{Value, json};

const KEYS: Keys = Keys {
    notary: [1; 32],
    pseudonyms: [2; 32],
};

/// An office, everything its book was ever told, and its agent.
struct Office {
    gateway: Gateway,
    journal: Vec<Command>,
}

impl Office {
    fn open() -> Office {
        let (world, journal) = fixture::office();
        let grant = Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1);
        Office {
            gateway: Gateway::new(world, grant, Policy::shipped(), &KEYS),
            journal,
        }
    }

    /// Asks as an agent would at `now`, and returns the answer.
    fn ask(&mut self, now: u64, tool: Tool, arguments: &Value) -> Value {
        self.gateway.advance(now);
        let answer = self.gateway.call(tool, arguments).unwrap();
        self.journal.extend(self.gateway.drain_commands());
        answer["data"].clone()
    }

    /// Books a fee of ten euros, proposed and approved.
    fn fee(&mut self, now: u64, id: u64) {
        let fee = json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
        let args = json!({ "id": id, "reading": fee, "second_reading": fee });
        assert_eq!(
            self.ask(now, Tool::ProposeBooking, &args)["status"],
            "reserved"
        );
        let ben = Actor::Human {
            id: "ben".into(),
            cells: vec![ADLER],
        };
        self.gateway.show(ADLER, "ben");
        self.gateway.decide(id, &ben, true, true).unwrap();
        self.journal.extend(self.gateway.drain_commands());
    }

    fn again(&self, now: u64, tool: Tool, arguments: &Value, answer: &Value) -> Again {
        let question = Question {
            cell: ADLER,
            tool,
            arguments: arguments.clone(),
            salt: None,
        };
        reproduce(
            fixture::office().0,
            &self.journal,
            &question,
            now,
            answer,
            &KEYS,
        )
        .unwrap()
    }
}

/// Every tool the books alone can answer for, with arguments.
fn questions() -> Vec<(Tool, Value)> {
    vec![
        (Tool::Nav, json!({})),
        (Tool::Custody, json!({})),
        (
            Tool::Reconcile,
            json!({ "custodian": 0, "positions": [], "cash": [] }),
        ),
        (Tool::PrivateAssets, json!({})),
        (Tool::Overview, json!({})),
        (Tool::Breakdown, json!({ "by": "country" })),
        (Tool::Performance, json!({ "method": "time_weighted" })),
        (
            Tool::CheckTrade,
            json!({ "isin": "DE000RHW0017", "amount": "5000.00" }),
        ),
        (
            Tool::WhatIf,
            json!({ "events": [{ "reading": {
                "kind": "purchase", "isin": "DE000RHW0017", "currency": "EUR",
                "units": "10", "amount": "500.00", "effective": "2026-06-02",
            } }] }),
        ),
        (Tool::Exposure, json!({ "top": 5 })),
        (Tool::Transactions, json!({ "limit": 10 })),
    ]
}

#[test]
fn an_answer_is_reproduced_from_the_journal_after_the_books_have_moved_on() {
    let mut office = Office::open();
    let mut given = Vec::new();
    // The same questions before a booking, in the very second of it, and
    // after it.
    for now in [10_000, 20_000, 30_000] {
        for (tool, arguments) in questions() {
            let answer = office.ask(now, tool, &arguments);
            given.push((now, tool, arguments, answer));
        }
        office.fee(now, now);
    }
    // The books really did move: the first and last answers differ.
    assert_ne!(given[0].3["cash"], given[20].3["cash"]);

    for (now, tool, arguments, answer) in &given {
        let again = office.again(*now, *tool, arguments, answer);
        assert!(
            matches!(again, Again::Same { .. }),
            "{} at {now}: {again:?}",
            tool.name()
        );
    }
}

#[test]
fn a_changed_answer_or_another_price_does_not_reproduce() {
    let mut office = Office::open();
    let nav = office.ask(10_000, Tool::Nav, &json!({}));

    let mut forged = nav.clone();
    forged["cash"] = json!("1.00");
    let Again::Different { instead: Ok(books) } =
        office.again(10_000, Tool::Nav, &json!({}), &forged)
    else {
        panic!("a forged answer reproduced");
    };
    assert_eq!(books, nav);

    // What became true later was not true then.
    office.fee(20_000, 1);
    let later = office.ask(30_000, Tool::Nav, &json!({}));
    assert_ne!(later["cash"], nav["cash"]);
    let mut early = later;
    early["as_of"] = nav["as_of"].clone();
    let again = office.again(10_000, Tool::Nav, &json!({}), &early);
    assert!(matches!(again, Again::Different { .. }), "{again:?}");

    let (mut world, _) = fixture::office();
    let raised = world.instruments.iter().map(|(id, i)| {
        let tenth_more = i
            .price
            .scale(laicai_core::Ppb::percent(110), Rounding::HalfEven);
        (*id, tenth_more.unwrap())
    });
    for (id, price) in raised.collect::<Vec<_>>() {
        assert!(world.instruments.reprice(id, price));
    }
    let question = Question {
        cell: ADLER,
        tool: Tool::Nav,
        arguments: json!({}),
        salt: None,
    };
    let again = reproduce(world, &office.journal, &question, 10_000, &nav, &KEYS).unwrap();
    assert!(matches!(again, Again::Different { .. }), "{again:?}");
}

#[test]
fn what_the_books_alone_cannot_answer_is_said_to_be_so() {
    let mut office = Office::open();
    let checked = office.ask(
        10_000,
        Tool::VerifyClaims,
        &json!({ "text": "4,6 Mio. Euro" }),
    );
    let args = json!({ "text": "4,6 Mio. Euro" });
    assert_eq!(
        office.again(10_000, Tool::VerifyClaims, &args, &checked),
        Again::NotFromTheBooks
    );
    // A journal that stops short of the answer is not evidence against it.
    let nav = office.ask(20_000, Tool::Nav, &json!({}));
    office.journal.pop();
    assert_eq!(
        office.again(20_000, Tool::Nav, &json!({}), &nav),
        Again::TooEarly
    );
}

#[test]
fn a_question_is_recognised_by_the_key_its_answer_is_filed_under() {
    let mut office = Office::open();
    let result = office.gateway.call(Tool::Exposure, &json!({ "top": 5 }));
    let key = result.unwrap()["receipt"]["key"].clone();
    let key = laicai_core::Digest::from_hex(key.as_str().unwrap()).unwrap();
    let entries = archive::frames(office.gateway.archive()).filter_map(|f| match f.unwrap().1 {
        Frame::Entry { payload, .. } => Question::logged(payload),
        Frame::Head { .. } => None,
    });
    let logged = entries.last().unwrap();
    assert!(logged.is(&key));
    let asked = |cell, tool, arguments| Question {
        cell,
        tool,
        arguments,
        salt: logged.salt.clone(),
    };
    assert!(asked(ADLER, Tool::Exposure, json!({ "top": 5 })).is(&key));
    assert!(!asked(ADLER, Tool::Exposure, json!({ "top": 6 })).is(&key));
    assert!(!asked(ADLER, Tool::Nav, json!({ "top": 5 })).is(&key));
    assert!(!asked(BRANDT, Tool::Exposure, json!({ "top": 5 })).is(&key));
    // Another client's agent has hashes made with this key on its receipts,
    // and may guess all of the question.
    let guess = Question {
        salt: None,
        ..logged.clone()
    };
    assert!(!guess.is(&key));
}

#[test]
fn a_statement_reads_the_same_after_the_day_it_is_for_was_restated() {
    let mut office = Office::open();
    office.gateway.advance(10_000);
    let reported_at = office.gateway.book().clock();
    let day = 20_260_331;
    let before = statement(office.gateway.books(), ADLER, day, reported_at).unwrap();
    let cash = chart::cash(ADLER, Currency::EUR);
    let of = |lines: &[laicai_wire::past::Line]| *lines.iter().find(|l| l.account == cash).unwrap();
    assert_eq!(of(&before).then, of(&before).now);

    // In April a payment of 5.00 turns up that belonged in March, and one
    // of 7.00 arrives that belongs to April.
    let ledger = laicai_book::Ledger::currency(Currency::EUR);
    let capital = chart::account(ADLER, ledger, code::CAPITAL, 0);
    let late = |id, amount, effective| {
        Transfer::new(TransferId(id), capital, cash, amount, ledger, effective)
    };
    let reply = office.gateway.execute(Command::CreateTransfers {
        now: 20_000,
        transfers: vec![
            late(u128::MAX, 500, 20_260_330),
            late(u128::MAX - 1, 700, 20_260_401),
        ],
    });
    let reply = reply.unwrap();
    assert!(reply.transfer_errors.is_empty(), "{reply:?}");

    let after = statement(office.gateway.books(), ADLER, day, reported_at).unwrap();
    assert_eq!(of(&after).then, of(&before).then);
    assert_eq!(of(&after).now, of(&before).then + 500);
    let today = statement(office.gateway.books(), ADLER, u32::MAX, u64::MAX).unwrap();
    assert_eq!(of(&today).then, of(&before).then + 1200);
    // Another client's statement did not notice.
    assert!(
        statement(office.gateway.books(), BRANDT, day, reported_at)
            .unwrap()
            .iter()
            .all(|line| line.then == line.now)
    );
}

#[test]
fn a_statement_quoted_by_an_answers_own_clock_does_not_change_later() {
    let mut office = Office::open();
    let as_of = office.ask(10_000, Tool::Nav, &json!({}))["as_of"].clone();
    let as_of = as_of.as_u64().unwrap();
    let before = statement(office.gateway.books(), ADLER, u32::MAX, as_of).unwrap();
    // Booked at once, with the clock still where the answer left it.
    let cash = chart::cash(ADLER, Currency::EUR);
    let ledger = laicai_book::Ledger::currency(Currency::EUR);
    let capital = chart::account(ADLER, ledger, code::CAPITAL, 0);
    let paid = Transfer::new(
        TransferId(u128::MAX),
        capital,
        cash,
        500,
        ledger,
        20_260_330,
    );
    let reply = office.gateway.execute(Command::CreateTransfers {
        now: as_of,
        transfers: vec![paid],
    });
    let reply = reply.unwrap();
    assert!(reply.transfer_errors.is_empty(), "{reply:?}");
    let after = statement(office.gateway.books(), ADLER, u32::MAX, as_of).unwrap();
    let then = |lines: &[laicai_wire::past::Line]| -> Vec<i128> {
        lines.iter().map(|line| line.then).collect()
    };
    assert_eq!(then(&after), then(&before));
    assert_ne!(after, before);
}

#[test]
fn an_answer_given_after_the_machines_clock_was_set_back_still_reproduces() {
    // The server runs until 20,000, stops, and starts again at 15,000.
    // Its book has been to 20,000 and does not go back.
    let mut office = Office::open();
    let mut log = Log::new(Notary::from_seed(&[1; 32]));
    let mut bytes = Vec::new();
    let mut given = Vec::new();
    for (book_at, signed_at) in [
        (10_000, 10_000),
        (17_000, 17_000),
        (20_000, 20_000),
        (20_000, 15_000),
        (30_000, 30_000),
    ] {
        let answer = office.ask(book_at, Tool::Nav, &json!({}));
        let payload = laicai_core::canon::to_string(&answer).unwrap();
        let key = laicai_core::Domain::Receipt.hash(b"nav");
        log.append(key, payload.as_bytes());
        archive::write_entry(&mut bytes, &key, payload.as_bytes());
        archive::write_head(&mut bytes, &log.sign(signed_at));
        given.push(answer);
    }
    archive::audit(&bytes, &log.public()).unwrap();
    for (index, answer) in (0..).zip(&given) {
        let entry = archived(&bytes, index).unwrap();
        assert_eq!(
            &serde_json::from_slice::<Value>(entry.payload).unwrap(),
            answer
        );
        let again = office.again(entry.at, Tool::Nav, &json!({}), answer);
        assert!(
            matches!(again, Again::Same { .. }),
            "entry {index}: {again:?}"
        );
    }
    assert_eq!(archived(&bytes, 5), None);
}

#[test]
fn a_book_that_is_ahead_of_every_signed_head_still_reproduces_its_answers() {
    // At 20,000 a request that signs nothing moves the book, and the
    // server comes back with its machine's clock at 11,000. No head in the
    // archive says how far the book had got.
    let mut office = Office::open();
    let early = office.ask(10_000, Tool::Exposure, &json!({ "top": 5 }));
    office.fee(12_000, 1);
    office.gateway.advance(20_000);
    office.journal.extend(office.gateway.drain_commands());
    let given: Vec<_> = questions()
        .into_iter()
        .map(|(tool, arguments)| {
            let answer = office.ask(11_000, tool, &arguments);
            (tool, arguments, answer)
        })
        .collect();
    office.fee(30_000, 2);
    for (tool, arguments, answer) in &given {
        let again = office.again(11_000, *tool, arguments, answer);
        let Again::Same { late, .. } = again else {
            panic!("{}: {again:?}", tool.name());
        };
        // An answer that says what the book's clock read is looked for
        // there. For any other, that the book was ahead is a finding.
        assert_eq!(late, answer.get("as_of").is_none(), "{}", tool.name());
    }
    // An answer in its own time is not called late.
    let again = office.again(10_000, Tool::Exposure, &json!({ "top": 5 }), &early);
    assert!(
        matches!(again, Again::Same { late: false, .. }),
        "{again:?}"
    );
}

/// Before `nav` and `custody` answered briefly they listed every position,
/// in the order of the office file, and counted none. An answer in the
/// log from then is still what the journal gives.
#[test]
fn an_answer_from_before_the_short_ones_still_reproduces() {
    let mut office = Office::open();
    let whole = json!({ "top": 200 });
    // As the release before would have given them.
    let mut nav = office.ask(1_000, Tool::Nav, &whole);
    let fields = nav.as_object_mut().unwrap();
    fields.remove("holdings");
    fields.remove("held");
    let listed = fields["positions"].as_array_mut().unwrap();
    listed.sort_by_key(|p| p["isin"] != "DE000RHW0017");
    let mut custody = office.ask(1_000, Tool::Custody, &whole);
    for bank in custody["custodians"].as_array_mut().unwrap() {
        bank.as_object_mut().unwrap().remove("held");
    }
    office.fee(2_000, 1);

    for (tool, answer) in [(Tool::Nav, &nav), (Tool::Custody, &custody)] {
        let again = office.again(1_000, tool, &json!({}), answer);
        assert!(matches!(again, Again::Same { .. }), "{tool:?}: {again:?}");
        // And it is still held to its figures.
        let mut forged = answer.clone();
        let position = match tool {
            Tool::Nav => &mut forged["positions"][0],
            _ => &mut forged["custodians"][0]["positions"][0],
        };
        position["value"] = json!("1.00");
        let again = office.again(1_000, tool, &json!({}), &forged);
        assert!(
            matches!(again, Again::Different { .. }),
            "{tool:?}: {again:?}"
        );
    }
}

#[test]
fn an_answer_given_after_a_banks_file_came_reproduces_but_for_the_file() {
    let mut office = Office::open();
    let file = format!(
        "{{1:F01SIMBDEFFAXXX0000000000}}{{2:O5350700SIMBDEFFAXXX0000N}}{{4:\n:16R:GENL\n\
         :98A::STAT//20270601\n:97A::SAFE//{}\n:16S:GENL\n\
         :16R:FIN\n:35B:ISIN IE00WQETF011\n:93B::AGGR//UNIT/1,\n:16S:FIN\n-}}",
        fixture::ACCOUNT
    );
    assert!(office.gateway.receive(&file).unwrap().new);
    let limit = json!({ "limit": 3 });
    let listed = office.ask(1_000, Tool::Transactions, &limit);
    let handle = listed["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["date"] == "2027-06-01")
        .expect("the file is listed")["document"]
        .clone();
    let by_file = json!({ "document": handle });
    let report = office.ask(1_000, Tool::Reconcile, &by_file);
    assert_eq!(report["clean"], false, "{report}");
    office.fee(2_000, 1);

    // The journal does not say which files had come: the bookings are
    // held to it, the list of documents is not.
    let again = office.again(1_000, Tool::Transactions, &limit, &listed);
    assert!(matches!(again, Again::Same { .. }), "{again:?}");
    let mut forged = listed.clone();
    forged["transactions"][0]["amount"] = json!("1.00");
    let again = office.again(1_000, Tool::Transactions, &limit, &forged);
    assert!(matches!(again, Again::Different { .. }), "{again:?}");
    // And what a file was compared with is not the books' alone to say.
    let again = office.again(1_000, Tool::Reconcile, &by_file, &report);
    assert!(matches!(again, Again::NotFromTheBooks), "{again:?}");
}
