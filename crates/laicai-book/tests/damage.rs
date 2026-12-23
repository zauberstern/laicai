//! What the journal does with bytes that are not what it wrote.
//!
//! A crash while appending leaves a *prefix* of what was being written,
//! perhaps followed by blocks the file system reserved and never filled,
//! which read as zeros. Nothing else is a crash. These tests go through
//! every case there is for a small journal rather than a sample of them.

use laicai_book::{
    Account, Command, DurableBook, Journal, JournalError, Ledger, MemStorage, Position, Transfer,
    code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
const V1: &[u8] = include_bytes!("golden/journal-v1.bin");

fn accounts() -> Command {
    Command::CreateAccounts {
        now: 1,
        accounts: (1..=2)
            .map(|id| Account::new(AccountId(id), CellId(1), EUR, code::CASH))
            .collect(),
    }
}

fn payment(id: u128) -> Command {
    Command::CreateTransfers {
        now: 10 * u64::try_from(id).unwrap(),
        transfers: vec![Transfer::new(
            TransferId(id),
            AccountId(1),
            AccountId(2),
            100,
            EUR,
            20_260_101,
        )],
    }
}

/// Four commands, each acknowledged before the next.
fn written() -> (Vec<u8>, Vec<Command>) {
    let commands = vec![accounts(), payment(1), payment(2), payment(3)];
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    for command in &commands {
        journal.append(command).unwrap();
    }
    (journal.storage().bytes.clone(), commands)
}

fn open(bytes: &[u8]) -> Result<Vec<Command>, JournalError> {
    let storage = MemStorage {
        bytes: bytes.to_vec(),
    };
    Journal::open(storage).map(|(_, found)| found.commands)
}

#[test]
fn no_flipped_bit_anywhere_is_taken_for_a_crash() {
    for (which, bytes) in [("today's", written().0), ("the first", V1.to_vec())] {
        for bit in 0..bytes.len() * 8 {
            let mut damaged = bytes.clone();
            damaged[bit / 8] ^= 1 << (bit % 8);
            assert!(
                open(&damaged).is_err(),
                "bit {bit} of {} in {which} format was flipped and the journal opened",
                bytes.len() * 8
            );
        }
    }
}

#[test]
fn a_crash_at_any_byte_keeps_what_was_whole_and_opens() {
    let (bytes, commands) = written();
    let mut best = 0;
    for cut in 0..=bytes.len() {
        let found = open(&bytes[..cut]).unwrap_or_else(|e| panic!("cut at {cut}: {e}"));
        assert_eq!(found[..], commands[..found.len()], "cut at {cut}");
        assert!(found.len() >= best, "a longer file held less");
        best = found.len();
    }
    assert_eq!(best, commands.len());
}

#[test]
fn blocks_reserved_and_never_written_are_a_crash() {
    let (bytes, commands) = written();
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    for command in &commands[..3] {
        journal.append(command).unwrap();
    }
    let whole = journal.storage().bytes.len();
    // The file grew to its full length; its last blocks did not arrive.
    for cut in whole..bytes.len() {
        let mut zeroed = bytes[..cut].to_vec();
        zeroed.resize(bytes.len().next_multiple_of(4096), 0);
        let found = open(&zeroed).unwrap_or_else(|e| panic!("zeros from {cut}: {e}"));
        assert!(found.len() >= 3, "zeros from {cut}");
        assert_eq!(found[..], commands[..found.len()], "zeros from {cut}");
    }
}

#[test]
fn a_frame_taken_out_moved_or_repeated_is_refused() {
    let (bytes, commands) = written();
    let ends: Vec<usize> = (1..=commands.len())
        .map(|n| {
            let mut journal = Journal::open(MemStorage::default()).unwrap().0;
            for command in &commands[..n] {
                journal.append(command).unwrap();
            }
            journal.storage().bytes.len()
        })
        .collect();
    let part = |n: usize| &bytes[if n == 0 { 0 } else { ends[n - 1] }..ends[n]];
    let missing = [part(0), part(2), part(3)].concat();
    let swapped = [part(0), part(2), part(1), part(3)].concat();
    let repeated = [part(0), part(1), part(1), part(2), part(3)].concat();
    for (what, journal) in [
        ("missing", missing),
        ("swapped", swapped),
        ("repeated", repeated),
    ] {
        assert!(open(&journal).is_err(), "a frame is {what} and it opened");
    }
}

#[test]
fn a_batch_survives_whole_or_not_at_all() {
    let commands = [accounts(), payment(1), payment(2), payment(3)];
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    journal.append(&commands[0]).unwrap();
    let before = journal.storage().bytes.len();
    journal.append_all(&commands[1..]).unwrap();
    let bytes = journal.storage().bytes.clone();
    for cut in before..bytes.len() {
        assert_eq!(open(&bytes[..cut]).unwrap().len(), 1, "cut at {cut}");
    }
    assert_eq!(open(&bytes).unwrap().len(), 4);
}

#[test]
fn a_journal_of_the_first_release_is_carried_on_in_todays_format() {
    let (mut book, torn) = DurableBook::open(MemStorage { bytes: V1.to_vec() }).unwrap();
    assert_eq!(torn, 0);
    let mut next = payment(500);
    if let Command::CreateTransfers { now, .. } = &mut next {
        *now = 1_000;
    }
    assert!(book.submit(&next).is_ok());
    let bytes = book.journal_mut().storage().bytes.clone();
    assert!(bytes.starts_with(V1), "what was written is not rewritten");
    let (again, _) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert_eq!(again.book().digest(), book.book().digest());
}

/// Where a journal of these commands stands.
fn position(commands: &[Command]) -> Position {
    commands.iter().fold(Position::START, Position::then)
}

#[test]
fn a_journal_that_lost_its_end_is_refused_by_whoever_vouched_for_it() {
    let (bytes, commands) = written();
    let vouched = position(&commands);
    for cut in 0..bytes.len() {
        let storage = MemStorage {
            bytes: bytes[..cut].to_vec(),
        };
        assert!(
            matches!(
                Journal::open_vouched(storage, vouched),
                Err(JournalError::Lost { vouched: 4, .. })
            ),
            "cut at {cut}"
        );
    }
}

#[test]
fn one_batch_nobody_vouched_for_is_a_crash_and_two_are_not() {
    let (bytes, commands) = written();
    let open = |vouched| {
        let bytes = bytes.clone();
        Journal::open_vouched(MemStorage { bytes }, vouched)
    };
    let (_, all) = open(position(&commands)).unwrap();
    assert_eq!((all.commands.len(), all.unvouched.len()), (4, 0));

    let (mut journal, found) = open(position(&commands[..3])).unwrap();
    assert_eq!(found.commands, commands[..3]);
    assert_eq!(found.unvouched, commands[3..]);
    // It is gone from the file as well, and the journal goes on from there.
    journal.append(&payment(9)).unwrap();
    let (_, after) = Journal::open(journal.storage().clone()).unwrap();
    assert_eq!(after.commands.len(), 4);
    assert_eq!(after.commands[3], payment(9));

    assert!(matches!(
        open(position(&commands[..2])),
        Err(JournalError::Unvouched {
            vouched: 2,
            found: 4
        })
    ));
}

#[test]
fn another_history_of_the_same_length_is_refused() {
    let (bytes, mut commands) = written();
    commands[2] = payment(7);
    assert!(matches!(
        Journal::open_vouched(MemStorage { bytes }, position(&commands)),
        Err(JournalError::Rewritten { vouched: 4 })
    ));
}
