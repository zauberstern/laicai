//! A journal is a promise about the future: whatever a released laicai
//! wrote, every later one has to read, and read to the same book.
//!
//! `golden/journal-v1.bin` was written by the first release and is not to
//! be regenerated, and nor are `golden/journal-v2.bin`, the same commands in
//! the format that chains its frames, and `golden/journal-v4.bin`, in the one
//! that numbers them within their batch. If a test here fails, the change under
//! review has altered the format or what a command means on replay; the
//! remedy is a new frame magic and a reader for all, not a new golden file.

use laicai_book::{
    Account, Command, DurableBook, Journal, Ledger, MemStorage, PendingState, Position, Transfer,
    code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const V1: &[u8] = include_bytes!("golden/journal-v1.bin");
const V2: &[u8] = include_bytes!("golden/journal-v2.bin");
const V4: &[u8] = include_bytes!("golden/journal-v4.bin");
const EUR: Ledger = Ledger::currency(Currency::EUR);

/// One of everything the format can say.
fn written() -> Vec<Command> {
    let pay = |id, from, to, amount| {
        Transfer::new(
            TransferId(id),
            AccountId(from),
            AccountId(to),
            amount,
            EUR,
            20_260_101,
        )
    };
    let mut post = pay(5, 1, 2, 40);
    post.pending_id = Some(TransferId(3));
    post.flags.post_pending = true;
    let mut void = pay(6, 1, 2, 0);
    void.pending_id = Some(TransferId(4));
    void.flags.void_pending = true;
    let mut tagged = pay(9, 2, 1, u128::from(u64::MAX) + 1);
    tagged.user_data = u128::MAX;
    tagged.code = code::CASH;
    vec![
        Command::CreateAccounts {
            now: 1,
            accounts: vec![
                Account::new(AccountId(1), CellId(7), EUR, code::CASH).non_negative(),
                Account::new(AccountId(2), CellId(7), EUR, code::CASH),
                Account::new(AccountId(u128::MAX), CellId(u32::MAX), EUR, u16::MAX),
            ],
        },
        Command::CreateTransfers {
            now: 10,
            transfers: vec![
                pay(1, 2, 1, 1_000),
                pay(2, 1, 2, 1).linked(),
                pay(3, 1, 2, 50).pending(0),
                pay(4, 1, 2, 60).pending(5),
                post,
                void,
                pay(7, 1, 2, 70).pending(1),
            ],
        },
        Command::Expire { now: 100 },
        Command::CreateTransfers {
            now: 200,
            transfers: vec![pay(8, 1, 2, 5_000), tagged],
        },
    ]
}

#[test]
fn a_journal_from_the_first_release_opens_to_the_same_book() {
    for golden in [V1, V2, V4] {
        opens_to_the_same_book(golden);
    }
}

fn opens_to_the_same_book(golden: &[u8]) {
    let storage = MemStorage {
        bytes: golden.to_vec(),
    };
    let (durable, torn) = DurableBook::open(storage).expect("a journal of ours");
    assert_eq!(torn, 0);
    let book = durable.book();
    assert_eq!(book.check(), Ok(()));
    // The overdraft was refused and the timed reservation lapsed, then as now.
    assert!(book.transfer(TransferId(8)).is_none());
    assert_eq!(
        book.pending_state(TransferId(7)),
        Some(PendingState::Expired)
    );
    assert_eq!(
        book.account(AccountId(1)).unwrap().credit_balance(),
        959 + (1 << 64)
    );
    assert_eq!(
        book.digest().to_hex(),
        "35d753b156d294a268e34f6327615845493423b89ff2c3b351488f8117708c77"
    );
}

#[test]
fn todays_writer_still_writes_the_same_bytes() {
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    journal.append_all(&written()).unwrap();
    assert!(
        journal.storage().bytes == V4,
        "the journal's bytes have changed"
    );
}

#[test]
fn all_formats_of_one_history_are_at_one_position() {
    let position = |golden: &[u8]| {
        let bytes = golden.to_vec();
        Journal::open(MemStorage { bytes }).unwrap().0.position()
    };
    let counted = written().iter().fold(Position::START, Position::then);
    assert_eq!(position(V1), counted);
    assert_eq!(position(V2), counted);
    assert_eq!(position(V4), counted);
}
