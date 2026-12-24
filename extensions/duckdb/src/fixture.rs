//! A made-up book, for the checks: the tests of this crate and
//! `check.sh`, which asks DuckDB about the same files.

use std::sync::Arc;

use laicai_book::model::code;
use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Account, Command, DurablePages, FileStorage, Ledger, Transfer};
use laicai_core::{AccountId, CellId, Currency, InstrumentId, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);

/// One client: capital and two cash accounts in euros, one position, and `many`
/// payments between the first two, with a refusal and a reservation.
pub fn commands(many: u128) -> Vec<Command> {
    let shares = Ledger::instrument(InstrumentId(7));
    let accounts = vec![
        Account::new(AccountId(1), CellId(1), EUR, code::CAPITAL),
        Account::new(AccountId(2), CellId(1), EUR, code::CASH).non_negative(),
        Account::new(AccountId(3), CellId(1), EUR, code::CASH).non_negative(),
        Account::new(AccountId(4), CellId(1), shares, code::EXTERNAL),
        Account::new(AccountId(5), CellId(1), shares, code::POSITION),
    ];
    let mut all = vec![
        Command::CreateAccounts {
            now: 1_000,
            accounts,
        },
        Command::CreateTransfers {
            now: 2_000,
            transfers: vec![
                Transfer::new(
                    TransferId(1),
                    AccountId(1),
                    AccountId(2),
                    500_000_000,
                    EUR,
                    20_260_102,
                ),
                // More than is there: refused, and in the journal all the same.
                Transfer::new(
                    TransferId(2),
                    AccountId(3),
                    AccountId(2),
                    1,
                    EUR,
                    20_260_102,
                ),
                Transfer::new(
                    TransferId(3),
                    AccountId(4),
                    AccountId(5),
                    12_500_000,
                    shares,
                    20_260_105,
                )
                .with_code(code::POSITION),
                Transfer::new(
                    TransferId(4),
                    AccountId(2),
                    AccountId(3),
                    700,
                    EUR,
                    20_260_106,
                )
                .pending(0),
            ],
        },
    ];
    let mut id = 10;
    let mut now = 1_000_000;
    while id < 10 + many {
        let transfers = (id..(id + 500).min(10 + many))
            .map(|id| {
                let day = 20_260_101 + u32::try_from(id % 28).expect("a made-up book is written");
                Transfer::new(
                    TransferId(id),
                    AccountId(2),
                    AccountId(3),
                    1 + id % 9,
                    EUR,
                    day,
                )
            })
            .collect();
        all.push(Command::CreateTransfers { now, transfers });
        id += 500;
        now += 1_000_000;
    }
    all
}

/// Writes a journal of `commands` as a server does, with settled
/// history beside it. Says where the two are.
pub fn written(dir: &std::path::Path, commands: &[Command]) -> (String, String) {
    let (journal, history) = (dir.join("books.journal"), dir.join("history"));
    let storage = FileStorage::open(&journal).expect("a made-up book is written");
    let disk = Arc::new(FileDisk::open(&history).expect("a made-up book is written"));
    let mut pages =
        DurablePages::open(storage, disk, Sizes::default()).expect("a made-up book is written");
    for command in commands {
        pages.submit(command).expect("a made-up book is written");
    }
    drop(pages);
    (
        journal
            .to_str()
            .expect("a made-up book is written")
            .to_owned(),
        history
            .to_str()
            .expect("a made-up book is written")
            .to_owned(),
    )
}
