//! What the journal does with bytes that are not what it wrote.
//!
//! A crash while appending leaves a *prefix* of what was being written,
//! perhaps followed by blocks the file system reserved and never filled,
//! which read as zeros. While writing into space zeroed beforehand it leaves
//! any of the sectors being written, and zeros for the others. Nothing else
//! is a crash. These tests go through every case there is for a small
//! journal rather than a sample of them.

use laicai_book::{
    Account, Command, DurableBook, FileStorage, Journal, JournalError, Ledger, MemStorage,
    Position, Transfer, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
const V1: &[u8] = include_bytes!("golden/journal-v1.bin");
const V2: &[u8] = include_bytes!("golden/journal-v2.bin");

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
    for (which, bytes) in [
        ("today's", written().0),
        ("the second", V2.to_vec()),
        ("the first", V1.to_vec()),
    ] {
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
fn a_journal_of_an_earlier_release_is_carried_on_in_todays_format() {
    for earlier in [V1, V2] {
        is_carried_on(earlier);
    }
}

fn is_carried_on(earlier: &[u8]) {
    let bytes = earlier.to_vec();
    let (mut book, torn) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert_eq!(torn, 0);
    let mut next = payment(500);
    if let Command::CreateTransfers { now, .. } = &mut next {
        *now = 1_000;
    }
    assert!(book.submit(&next).is_ok());
    let bytes = book.journal_mut().storage().bytes.clone();
    assert!(
        bytes.starts_with(earlier),
        "what was written is not rewritten"
    );
    let (again, _) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert_eq!(again.book().digest(), book.book().digest());
}

/// A payment of so many transfers.
fn payments(id: u128, count: u128) -> Command {
    let Command::CreateTransfers { now, transfers } = payment(id) else {
        unreachable!()
    };
    let one = |i| Transfer {
        id: TransferId(id * 1000 + i),
        ..transfers[0].clone()
    };
    Command::CreateTransfers {
        now,
        transfers: (0..count).map(one).collect(),
    }
}

const SECTOR: usize = 512;

/// Journals whose last batch is `last`, after others whose sizes put its
/// start everywhere in a sector it can matter, and how much came before.
fn placed(last: &[Command]) -> impl Iterator<Item = (Vec<u8>, usize, usize)> {
    (0..40_u128).map(move |more| {
        let mut journal = Journal::open(MemStorage::default()).unwrap().0;
        journal.append(&accounts()).unwrap();
        for i in 0..more {
            journal.append(&Command::Expire { now: 1 }).unwrap();
            if i % 7 == 0 {
                journal.append(&payments(100 + i, 1 + i % 3)).unwrap();
            }
        }
        let (before, commands) = (journal.storage().bytes.len(), journal.position().commands);
        journal.append_all(last).unwrap();
        let bytes = journal.storage().bytes.clone();
        (bytes, before, usize::try_from(commands).unwrap())
    })
}

fn blank(bytes: &mut [u8], sector: usize, from: usize) {
    let end = bytes.len().min((sector + 1) * SECTOR);
    bytes[from.max(sector * SECTOR)..end].fill(0);
}

#[test]
fn any_sectors_of_a_write_into_zeroed_space_may_be_missing() {
    any_sectors_may_be_missing(&[payments(1, 3), payment(2), payments(3, 4), payment(4)]);
    // Enough at a time to be packed.
    any_sectors_may_be_missing(&[payment(1), payments(2, 500), payments(3, 9)]);
}

fn any_sectors_may_be_missing(batch: &[Command]) {
    let mut starts = std::collections::BTreeSet::new();
    for (whole, before, commands) in placed(batch) {
        starts.insert(before % SECTOR);
        let sectors: Vec<usize> = (before / SECTOR..=(whole.len() - 1) / SECTOR).collect();
        for missing in 1..1_usize << sectors.len() {
            let mut bytes = whole.clone();
            for (i, sector) in sectors.iter().enumerate() {
                if missing >> i & 1 == 1 {
                    blank(&mut bytes, *sector, before);
                }
            }
            bytes.resize(whole.len().next_multiple_of(4096) + 4096, 0);
            let found = open(&bytes)
                .unwrap_or_else(|e| panic!("sectors {missing:b} missing from {before}: {e}"));
            assert_eq!(found.len(), commands, "{missing:b} missing from {before}");
        }
    }
    assert!(starts.len() > 30, "it began in {} places", starts.len());
}

#[test]
fn damage_in_front_of_zeroed_space_is_no_crash() {
    for last in [
        vec![payment(1)],
        vec![payment(1), payments(2, 6)],
        vec![payments(1, 300)],
    ] {
        for (whole, before, _) in placed(&last).step_by(13) {
            let mut bytes = whole.clone();
            bytes.resize(whole.len() + 5000, 0);
            assert!(open(&bytes).is_ok());
            for bit in before * 8..whole.len() * 8 {
                bytes[bit / 8] ^= 1 << (bit % 8);
                assert!(
                    open(&bytes).is_err(),
                    "bit {bit} was flipped, and it opened"
                );
                bytes[bit / 8] ^= 1 << (bit % 8);
            }
        }
    }
}

/// A sector that comes to read as zeros after it was written is damage if a
/// later batch shows that this one was finished.
#[test]
fn a_sector_lost_behind_a_later_batch_is_no_crash() {
    let last = [payment(3), payments(4, 9)];
    for (mut whole, before, _) in placed(&[payments(1, 600), payment(2)]) {
        let written = whole.len();
        let mut journal = Journal::open(MemStorage { bytes: whole }).unwrap().0;
        journal.append_all(&last).unwrap();
        whole = journal.storage().bytes.clone();
        whole.resize(whole.len() + 5000, 0);
        for sector in before / SECTOR..written / SECTOR {
            let mut bytes = whole.clone();
            blank(&mut bytes, sector, before);
            assert!(
                open(&bytes).is_err(),
                "sector {sector} was lost, and it opened"
            );
        }
    }
}

/// Two batches damaged at once can leave frames that look like the rest of
/// one torn batch. Their count gives them away.
#[test]
fn what_is_left_of_a_later_batch_is_not_taken_for_the_rest_of_a_torn_one() {
    let mut tried = 0;
    // The second batch ends about a byte later each time.
    for count in 8..1_500 {
        let mut journal = Journal::open(MemStorage::default()).unwrap().0;
        let mut ends = Vec::new();
        for batch in [
            vec![accounts()],
            vec![payment(1), payments(2, count)],
            vec![payment(3), payment(4), payment(5)],
        ] {
            journal.append_all(&batch).unwrap();
            ends.push(journal.storage().bytes.len());
        }
        let mut bytes = journal.storage().bytes.clone();
        // The sector with the end of the second batch in it, if it also has
        // the beginning of the third and nothing after that.
        let sector = ends[1] / SECTOR;
        let one = (bytes.len() - ends[1]) / 3;
        if (ends[0] + one..ends[1]).contains(&(sector * SECTOR))
            && (ends[1]..ends[1] + one).contains(&((sector + 1) * SECTOR))
        {
            blank(&mut bytes, sector, ends[0]);
            assert!(open(&bytes).is_err(), "{count} payments");
            tried += 1;
        }
    }
    assert!(tried > 10, "{tried} such places");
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

#[test]
fn a_journal_file_is_zeroed_ahead_and_reads_back() {
    let dir = std::env::temp_dir().join(format!("laicai-ahead-{}", std::process::id()));
    let _ = std::fs::remove_file(&dir);
    let len = || usize::try_from(std::fs::metadata(&dir).unwrap().len()).unwrap();
    let start = || Journal::open(FileStorage::open(&dir).unwrap()).unwrap();
    let (mut journal, _) = start();
    journal.append(&accounts()).unwrap();
    let ahead = len();
    assert!(ahead > 1 << 20, "nothing was written ahead");
    let mut commands = vec![accounts()];
    for id in 1..=20 {
        commands.push(payment(id));
        journal.append(&payment(id)).unwrap();
        assert_eq!(len(), ahead, "the file grew for a small batch");
    }
    // One that does not fit, and one after it.
    for (id, count) in [(21, 60_000), (22, 1)] {
        commands.push(payments(id, count));
        journal.append(&payments(id, count)).unwrap();
    }
    let end = journal.mark();
    drop(journal);
    for _ in 0..2 {
        let (journal, found) = start();
        assert_eq!((journal.mark(), found.torn_bytes), (end, 0));
        assert_eq!(found.commands, commands);
        assert_eq!(len() as u64, end.offset, "what was never used is cut off");
    }
    // Each start cuts off the zeros the last one left, and writes from there.
    for id in 23..26 {
        let (mut journal, found) = start();
        assert_eq!(found.commands, commands);
        commands.push(payment(id));
        journal.append(&payment(id)).unwrap();
    }
    assert_eq!(start().1.commands, commands);
    std::fs::remove_file(&dir).unwrap();
}

#[test]
fn zeros_where_the_journal_was_are_not_where_a_checkpoint_left_it() {
    // The space zeroed ahead makes a file long enough whatever it holds.
    for whole in [written().0, V1.to_vec()] {
        let storage = MemStorage {
            bytes: whole.clone(),
        };
        let mark = Journal::open(storage).unwrap().0.mark();
        let open_at = |mut bytes: Vec<u8>| {
            bytes.resize(whole.len() + 4_096, 0);
            Journal::open_from(MemStorage { bytes }, mark, None)
        };
        let (journal, found) = open_at(whole.clone()).unwrap();
        assert_eq!((found.commands.len(), journal.mark()), (0, mark));
        for lost in [1, 50, whole.len() / 2, whole.len()] {
            let short = whole[..whole.len() - lost].to_vec();
            if whole[short.len()..].iter().all(|b| *b == 0) {
                // The first format ends in zeros: nothing was lost.
                continue;
            }
            assert!(
                matches!(open_at(short), Err(JournalError::Lost { .. })),
                "{lost} bytes lost"
            );
        }
    }
}

/// A sector of zeros is how a crash is told from damage, so no record may
/// hold one. Rows without an identifier could, and the book refuses them.
#[test]
fn a_record_that_could_pass_for_a_crash_is_not_written() {
    let command = Command::CreateTransfers {
        now: 1,
        transfers: vec![nothing(); 7],
    };
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    assert!(matches!(journal.append(&command), Err(JournalError::Blank)));
    // Nothing was written, and the journal goes on.
    journal.append(&accounts()).unwrap();
    assert_eq!(open(&journal.storage().bytes).unwrap(), [accounts()]);
}

fn nothing() -> Transfer {
    let mut transfer = Transfer::new(TransferId(0), AccountId(0), AccountId(0), 0, Ledger(0), 0);
    transfer.code = 0;
    transfer
}

/// Packing takes each field down to how far it is from the least there is,
/// so rows that are all alike but one are nearly all zeros. That may not
/// look like sectors that were never written either.
#[test]
fn packed_rows_that_are_nearly_all_zeros_do_not_pass_for_a_crash() {
    for (rows, odd) in [(300, 0), (300, 299), (600, 256), (2_000, 1_000)] {
        let mut transfers = vec![nothing(); rows];
        let last = &mut transfers[odd];
        (last.id, last.debit) = (TransferId(u128::MAX), AccountId(u128::MAX));
        (last.amount, last.user_data) = (u128::MAX, u128::MAX);
        let mut opened = vec![Account::new(AccountId(0), CellId(0), Ledger(0), 0); rows];
        opened[odd] = Account::new(AccountId(u128::MAX), CellId(u32::MAX), EUR, code::CASH);
        let commands = [
            Command::CreateTransfers { now: 1, transfers },
            Command::CreateAccounts {
                now: 1,
                accounts: opened,
            },
        ];
        let mut journal = Journal::open(MemStorage::default()).unwrap().0;
        journal.append_all(&commands).unwrap();
        let bytes = &journal.storage().bytes;
        let zeros = bytes.split(|b| *b != 0).map(<[u8]>::len).max();
        assert!(zeros < Some(256), "{zeros:?} zeros in a row");
        assert_eq!(open(bytes).unwrap(), commands);
    }
}

/// Packing rows that have nothing in common must not cost them their place.
#[test]
fn the_largest_batch_fits_whatever_is_in_it() {
    let mut state = 1_u128;
    let mut any = || {
        state = state
            .wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
            .wrapping_add(0x5851_f42d_4c95_7f2d_1405_7b7e_f767_814f);
        state ^ (state >> 64)
    };
    let mut transfers = Vec::new();
    for _ in 0..(8 << 20) / 115 {
        let low = any().to_le_bytes();
        let four = |at: usize| u32::from_le_bytes(low[at..at + 4].try_into().unwrap());
        let mut t = Transfer::new(
            TransferId(any()),
            AccountId(any()),
            AccountId(any()),
            any(),
            Ledger(four(0)),
            four(4),
        );
        t.pending_id = Some(TransferId(any() | 1));
        t.user_data = any();
        t.code = u16::from_le_bytes([low[8], low[9]]);
        t.timeout = u64::from(four(12)) << 32 | u64::from(four(0));
        t.flags.linked = low[10] & 1 == 1;
        t.flags.pending = low[10] & 2 == 2;
        transfers.push(t);
    }
    let command = Command::CreateTransfers { now: 1, transfers };
    let mut journal = Journal::open(MemStorage::default()).unwrap().0;
    journal.append(&command).unwrap();
    let found = open(&journal.storage().bytes).unwrap();
    // Not assert_eq: eight megabytes would be printed.
    let same = found == [command];
    assert!(same);
}
