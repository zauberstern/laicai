//! The record of a circle's clearings, and the book it is held to.

use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Ledger, Reply, Transfer};
use laicai_core::{AccountId, CellId, Currency, TransferId, canon};
use laicai_flow::{Actor, Policy};
use laicai_wire::gateway::receipt_from;
use laicai_wire::netting::{Choice, Members, Netting, Pile, Ruling};

const CELL: CellId = CellId(12);
const TODAY: u32 = 20_261_225;

fn members(currency: Currency) -> Members {
    let names = (1..=3).map(|n| (n, format!("party {n}")));
    Members::new(CELL, currency, names.collect())
}

fn run(book: &mut Book, commands: &[Command]) {
    for command in commands {
        assert_eq!(book.execute(command), Reply::default());
    }
}

/// Three who owe each other, `least` round the whole loop.
fn circle(least: u128) -> (Netting, Book) {
    let members = members(Currency::EUR);
    let mut pile = Pile::default();
    for (number, ends) in (1..).zip([(1, 2), (2, 3), (3, 1)]) {
        let amount = least + u128::from(number) - 1;
        let added = pile.add(&members, number, ends, amount, 20_261_201);
        assert_eq!(added, Ok(()));
    }
    let netting = Netting::new(members, &[7; 32]);
    let mut book = Book::new();
    let admit = netting.admit(&book, 1);
    run(&mut book, &admit);
    let (debts, new) = netting.owe(&book, &pile, 1).unwrap();
    assert_eq!(new, 3);
    run(&mut book, &debts);
    (netting, book)
}

/// Has the most cancelled, and returns the archive.
fn cleared(netting: &mut Netting, book: &mut Book) -> Vec<u8> {
    let agent = Actor::Agent {
        id: "agent".into(),
        cell: CELL,
    };
    let person = Actor::Human {
        id: "mara".into(),
        cells: vec![CELL],
    };
    let rules = Policy::shipped();
    let proposed = netting.propose(&rules, book, &agent, &Choice::Cash(BTreeMap::new()), 2);
    let (number, mut archive) = proposed.unwrap();
    let ruling = Ruling::Approve(TODAY);
    let decided = netting.decide(&rules, book, number, ruling, &person, 3);
    let decided = decided.unwrap();
    archive.extend(decided.archive);
    run(book, &[decided.outcome.unwrap().unwrap()]);
    archive
}

#[test]
fn a_statement_has_the_receipt_of_its_own_entry_before_and_after_a_restart() {
    let (mut netting, mut book) = circle(50);
    let archive = cleared(&mut netting, &mut book);
    let mut again = Netting::new(members(Currency::EUR), &[7; 32]);
    assert_eq!(again.resume(&archive), Ok(5));
    for netting in [&netting, &again] {
        let statements = netting.statements(1, None).unwrap();
        assert_eq!(statements.len(), 3);
        for s in statements {
            let receipt = receipt_from(&s["receipt"]).unwrap();
            let payload = canon::to_string(&s["statement"]).unwrap();
            let verified = receipt.verify(payload.as_bytes(), &netting.notary());
            assert_eq!(verified, Ok(()));
        }
    }
    assert_eq!(again.unfinished(&book, 4), Ok(None));
}

#[test]
fn a_record_is_of_one_circle_and_goes_with_one_book() {
    let (mut netting, mut book) = circle(50);
    let archive = cleared(&mut netting, &mut book);
    // The same parties owing dollars.
    let mut dollars = Netting::new(members(Currency::USD), &[7; 32]);
    assert!(dollars.resume(&archive).is_err());
    assert!(dollars.owns(&book).is_err());
    // The same circle, where another clearing was approved.
    let (mut other, mut other_book) = circle(60);
    cleared(&mut other, &mut other_book);
    assert_eq!(other.unfinished(&other_book, 4), Ok(None));
    assert!(other.unfinished(&book, 4).is_err());
    assert!(netting.unfinished(&other_book, 4).is_err());
}

#[test]
fn a_book_with_more_in_it_than_a_circle_is_not_taken() {
    let (netting, book) = circle(50);
    assert_eq!(netting.owns(&book), Ok(()));
    assert_eq!(netting.owns(&Book::new()), Ok(()));
    // Another purpose, another currency, another cell.
    let foreign = [
        (Currency::EUR, CELL, 1),
        (Currency::USD, CELL, 60),
        (Currency::EUR, CellId(13), 60),
    ];
    for (currency, cell, code) in foreign {
        let mut mixed = book.clone();
        let ledger = Ledger::currency(currency);
        let id = AccountId(u128::from(cell.0) << 96 | u128::from(ledger.0) << 64 | 99 << 32);
        let command = Command::CreateAccounts {
            now: mixed.clock(),
            accounts: vec![Account::new(id, cell, ledger, code)],
        };
        run(&mut mixed, &[command]);
        assert!(netting.owns(&mixed).is_err(), "{currency} {cell:?} {code}");
    }
    // Something was settled and never set off.
    let accounts: Vec<AccountId> = book.accounts().map(|a| a.id).collect();
    let mut taken = 0;
    for (from, to) in accounts
        .iter()
        .flat_map(|a| accounts.iter().map(move |b| (*a, *b)))
    {
        let ledger = Ledger::currency(Currency::EUR);
        let stray = Transfer::new(TransferId(5), from, to, 1, ledger, TODAY);
        let mut uneven = book.clone();
        let command = Command::CreateTransfers {
            now: uneven.clock(),
            transfers: vec![stray],
        };
        if uneven.execute(&command) == Reply::default() {
            assert!(netting.owns(&uneven).unwrap_err().contains("sound"));
            taken += 1;
        }
    }
    assert!(taken > 0);
}

#[test]
fn what_is_shown_is_what_the_book_says() {
    let (mut netting, mut book) = circle(50);
    cleared(&mut netting, &mut book);
    let shown = netting.show(&book).unwrap();
    assert_eq!(shown["owed"], "0.03");
    assert_eq!(shown["open_debts"], 2);
    assert_eq!(shown["clearings"], 1);
}
