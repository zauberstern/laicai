//! Refusals and edges of the book, its journal and its history on disk.

use std::sync::Arc;

use laicai_book::journal::{MAX_FRAME, decode, encode, encode_plainly, whole_len};
use laicai_book::store::disk::{Disk, MemDisk};
use laicai_book::store::{Sizes, StoreError};
use laicai_book::{
    Account, Book, Command, Journal, JournalError, Ledger, Mark, MemStorage, PagedBook,
    PendingState, Position, Transfer, TransferError, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
const USD: Ledger = Ledger::currency(Currency::USD);

fn acct(id: u128) -> Account {
    Account::new(AccountId(id), CellId(1), EUR, code::CASH)
}

fn t(id: u128, debit: u128, credit: u128, amount: u128) -> Transfer {
    Transfer::new(
        TransferId(id),
        AccountId(debit),
        AccountId(credit),
        amount,
        EUR,
        20_261_220,
    )
}

fn pending(mut t: Transfer, timeout: u64) -> Transfer {
    t.flags.pending = true;
    t.timeout = timeout;
    t
}

fn settling(mut t: Transfer, of: u128, post: bool) -> Transfer {
    t.pending_id = Some(TransferId(of));
    t.flags.post_pending = post;
    t.flags.void_pending = !post;
    t
}

fn open(accounts: Vec<Account>) -> Command {
    Command::CreateAccounts { now: 1, accounts }
}

fn book() -> Book {
    let mut b = Book::new();
    b.execute(&open(vec![acct(1), acct(2), acct(3)]));
    b
}

fn run(b: &mut Book, transfers: Vec<Transfer>) -> Vec<(usize, TransferError)> {
    let now = b.clock();
    let reply = b.execute(&Command::CreateTransfers { now, transfers });
    b.check().unwrap();
    reply.transfer_errors
}

fn one(b: &mut Book, transfer: Transfer) -> Option<TransferError> {
    run(b, vec![transfer]).first().map(|e| e.1)
}

#[test]
fn transfers_and_resolutions_of_the_wrong_shape_are_each_named() {
    use TransferError::*;
    let mut b = book();
    assert_eq!(one(&mut b, pending(t(1, 1, 2, 50), 0)), None);
    assert_eq!(one(&mut b, t(2, 1, 2, 5)), None);
    for (a, c, d) in [
        (true, true, false),
        (true, false, true),
        (false, true, true),
    ] {
        let mut x = t(9, 1, 2, 1);
        (x.flags.pending, x.flags.post_pending, x.flags.void_pending) = (a, c, d);
        assert_eq!(one(&mut b, x), Some(FlagsAreMutuallyExclusive));
    }
    let mut dollars = t(9, 1, 2, 1);
    dollars.ledger = USD;
    let mut named = t(9, 1, 2, 1);
    named.pending_id = Some(TransferId(1));
    let mut unnamed = settling(t(9, 1, 2, 0), 1, true);
    unnamed.pending_id = None;
    let mut other_ledger = settling(t(9, 1, 2, 0), 1, true);
    other_ledger.ledger = USD;
    for (transfer, error) in [
        (t(0, 1, 2, 1), IdMustNotBeZero),
        (t(9, 1, 2, 0), AmountMustNotBeZero),
        (t(9, 1, 1, 1), AccountsMustBeDifferent),
        (t(9, 7, 2, 1), DebitAccountNotFound),
        (t(9, 1, 7, 1), CreditAccountNotFound),
        (dollars, LedgerMustMatch),
        (named, PendingIdMustBeEmpty),
        (unnamed, PendingIdRequired),
        (settling(t(9, 1, 2, 0), 8, true), PendingTransferNotFound),
        (settling(t(9, 1, 2, 0), 2, true), PendingTransferNotPending),
        (
            settling(t(9, 3, 2, 0), 1, true),
            PendingTransferHasDifferentAccounts,
        ),
        (
            settling(t(9, 1, 3, 0), 1, true),
            PendingTransferHasDifferentAccounts,
        ),
        (other_ledger, LedgerMustMatch),
        (settling(t(9, 1, 2, 49), 1, false), ExceedsPendingAmount),
    ] {
        assert_eq!(one(&mut b, transfer), Some(error));
    }
    assert_eq!(one(&mut b, settling(t(3, 1, 2, 50), 1, false)), None);
    assert_eq!(
        one(&mut b, settling(t(9, 1, 2, 0), 1, true)),
        Some(PendingTransferAlreadyVoided)
    );
}

#[test]
fn deadlines_fall_exactly_on_time_and_the_clock_never_goes_back() {
    let mut b = book();
    run(
        &mut b,
        vec![pending(t(1, 1, 2, 5), 10), pending(t(2, 1, 2, 5), 0)],
    );
    let due = b.transfer(TransferId(1)).unwrap().timestamp + 10;
    assert_eq!(b.execute(&Command::Expire { now: due - 1 }).expired, []);
    assert_eq!(
        b.execute(&Command::Expire { now: due }).expired,
        [TransferId(1)]
    );
    assert_eq!(b.clock(), due);
    let stale = Command::CreateTransfers {
        now: due - 1,
        transfers: vec![t(3, 1, 2, 1)],
    };
    assert_eq!(
        b.execute(&stale).transfer_errors,
        [(0, TransferError::TimestampMustNotRegress)]
    );
    assert_eq!(b.execute(&Command::Expire { now: u64::MAX }).expired, []);
    assert_eq!(b.pending_state(TransferId(2)), Some(PendingState::Open));
}

#[test]
fn a_copy_may_take_whole_batches_and_no_more_than_were_vouched_for() {
    let commands = [open(vec![acct(1)]), Command::Expire { now: 5 }];
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    journal.append(&commands[0]).unwrap();
    let first = journal.mark();
    journal.append_all(&[]).unwrap();
    assert_eq!(journal.mark(), first);
    journal.append(&commands[1]).unwrap();
    let second = journal.mark();
    let bytes = journal.storage().bytes.clone();
    let at = |v: Option<Position>, b: &[u8]| whole_len(b, v).map(|n| n as u64);
    assert_eq!(at(None, &bytes).unwrap(), second.offset);
    assert_eq!(at(Some(first.position), &bytes).unwrap(), first.offset);
    assert_eq!(at(None, &bytes[..bytes.len() - 1]).unwrap(), first.offset);
    assert!(matches!(
        at(Some(second.position), &bytes[..bytes.len() - 1]),
        Err(JournalError::Lost {
            vouched: 2,
            found: 1
        })
    ));
    let other = Position::START.then(&commands[1]);
    assert!(matches!(
        at(Some(other), &bytes),
        Err(JournalError::Rewritten { vouched: 1 })
    ));
    // Read on from the second batch, and asked about one before it.
    let storage = MemStorage {
        bytes: bytes.clone(),
    };
    assert!(matches!(
        Journal::open_from(storage, second, Some(first.position)),
        Err(JournalError::Unvouched {
            vouched: 1,
            found: 2
        })
    ));
    let storage = MemStorage {
        bytes: bytes[..usize::try_from(first.offset).unwrap() - 1].to_vec(),
    };
    assert!(matches!(
        Journal::open_from(storage, second, None),
        Err(JournalError::Lost {
            vouched: 2,
            found: 0
        })
    ));
}

#[test]
fn only_exactly_a_command_decodes_and_only_a_frame_of_one_is_written() {
    let accounts: Vec<Account> = (1..=20)
        .map(|i| {
            let mut a = acct(i);
            a.flags.debits_must_not_exceed_credits = i % 2 == 0;
            a.flags.credits_must_not_exceed_debits = i % 3 == 0;
            a
        })
        .collect();
    let command = open(accounts);
    let packed = encode(&command);
    assert!(packed.len() < encode_plainly(&command).len());
    assert_eq!(decode(&packed), Some(command.clone()));
    for bytes in [packed.clone(), encode_plainly(&command)] {
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(decode(&long), None);
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
    }
    // The stretch must be closed by its mark, and too few rows are not packed.
    let mut unclosed = packed.clone();
    *unclosed.last_mut().unwrap() ^= 1;
    assert_eq!(decode(&unclosed), None);
    let mut few = packed.clone();
    few[9..13].copy_from_slice(&7_u32.to_le_bytes());
    assert_eq!(decode(&few), None);
    // A field wider than the field can be.
    let mut wide = packed;
    wide[13] = 129;
    assert_eq!(decode(&wide), None);

    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    let many = open(vec![acct(1); MAX_FRAME / 27 + 1]);
    assert!(matches!(journal.append(&many), Err(JournalError::TooLarge)));
    let many = Command::CreateTransfers {
        now: 1,
        transfers: vec![t(1, 1, 2, 1); MAX_FRAME / 115 + 1],
    };
    assert!(matches!(journal.append(&many), Err(JournalError::TooLarge)));
    assert_eq!(journal.mark(), Mark::START);
}

const SMALL: Sizes = Sizes {
    stretch: 4,
    fanout: 2,
    cache: 8,
    threads: false,
};

/// A disk with history on it, published.
fn history() -> (MemDisk, PagedBook) {
    let disk = MemDisk::default();
    let mut book = PagedBook::open(Arc::new(disk.clone()), SMALL).unwrap().book;
    book.execute(&open(vec![acct(1), acct(2)])).unwrap();
    for n in 0..60_u128 {
        let now = book.memory().clock();
        let transfers = vec![t(n + 1, 1, 2, 1)];
        book.execute(&Command::CreateTransfers { now, transfers })
            .unwrap();
        book.settle(Mark::START).unwrap();
        book.publish().unwrap();
    }
    assert!(book.published().is_some());
    (disk, book)
}

#[test]
fn opening_and_clearing_touch_only_what_history_wrote() {
    let (disk, book) = history();
    drop(book);
    for name in ["run-999999", "keep.txt"] {
        disk.append(name, b"x").unwrap();
    }
    let open_it = || PagedBook::open(Arc::new(disk.clone()), SMALL);
    let book = open_it().unwrap().book;
    let names = disk.names().unwrap();
    assert!(!names.contains(&"run-999999".to_owned()));
    assert!(names.contains(&"keep.txt".to_owned()));
    drop(book);
    // A run the checkpoint names, one byte longer than it says.
    let run = names.iter().find(|n| n.starts_with("run-")).unwrap();
    disk.append(run, b"x").unwrap();
    assert!(matches!(open_it(), Err(StoreError::Damaged { .. })));
    PagedBook::clear(&disk).unwrap();
    assert_eq!(disk.names().unwrap(), ["keep.txt"]);
    assert!(open_it().unwrap().book.account(AccountId(1)).is_none());
}

#[test]
#[should_panic(expected = "a paged book is executed through its pages")]
fn a_book_with_history_on_disk_is_not_executed_by_itself() {
    let (_, paged) = history();
    paged.memory().clone().execute(&Command::Expire { now: 9 });
}
