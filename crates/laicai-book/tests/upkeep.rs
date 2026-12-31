//! What the book does with its files: which it cuts, clears and removes, and
//! what it says when one is damaged.

use std::io;
use std::sync::{Arc, Mutex};
use std::thread::{ThreadId, current};

use laicai_book::journal::{encode_plainly, open_appendable};
use laicai_book::store::disk::{Disk, MemDisk};
use laicai_book::store::{Sizes, StoreError};
use laicai_book::{
    Account, Command, FileStorage, Journal, Ledger, Mark, MemStorage, PagedBook, Storage, Transfer,
    code,
};
use laicai_core::{AccountId, CellId, Currency, Domain, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
const SMALL: Sizes = Sizes {
    stretch: 4,
    fanout: 2,
    cache: 0,
    threads: false,
};

fn accounts(n: u128) -> Command {
    let accounts = (1..=n)
        .map(|i| Account::new(AccountId(i), CellId(1), EUR, code::CASH))
        .collect();
    Command::CreateAccounts { now: 1, accounts }
}

fn t(id: u128, debit: u128, credit: u128) -> Transfer {
    Transfer::new(
        TransferId(id),
        AccountId(debit),
        AccountId(credit),
        1,
        EUR,
        20_261_220,
    )
}

fn open(disk: &MemDisk, sizes: Sizes) -> PagedBook {
    PagedBook::open(Arc::new(disk.clone()), sizes).unwrap().book
}

fn send(book: &mut PagedBook, transfers: Vec<Transfer>) {
    let now = book.memory().clock();
    let reply = book
        .execute(&Command::CreateTransfers { now, transfers })
        .unwrap();
    assert_eq!(reply.transfer_errors, []);
}

fn keep(book: &mut PagedBook) {
    book.settle(Mark::START).unwrap();
    book.publish().unwrap();
}

#[test]
fn a_file_zeroes_ahead_only_after_small_writes_and_is_not_read_past_its_end() {
    let path = std::env::temp_dir().join(format!("laicai-upkeep-{}", std::process::id()));
    drop(open_appendable(&path).unwrap());
    let mut storage = FileStorage::open(&path).unwrap();
    storage.append(&vec![1; 100_000]).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 100_000);
    assert_eq!(storage.read_from(100_000).unwrap(), Vec::<u8>::new());
    assert_eq!(
        storage.read_from(100_001).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn reading_on_from_a_mark_does_not_look_at_what_comes_before() {
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    journal.append(&Command::Expire { now: 1 }).unwrap();
    let first = journal.mark();
    journal.append(&Command::Expire { now: 2 }).unwrap();
    let mut storage = journal.storage().clone();
    storage.bytes[10] ^= 1;
    let (_, found) = Journal::open_from(storage, first, None).unwrap();
    assert_eq!(found.commands, [Command::Expire { now: 2 }]);

    // The first format closed no frame, so one may end in a zero.
    let payload = encode_plainly(&Command::Expire { now: 7 });
    let len = u32::try_from(payload.len()).unwrap().to_le_bytes();
    let sum = Domain::Journal.hash_parts(&[&len, &payload]);
    let bytes = [&b"LCJ1"[..], &len, &sum.0, &payload].concat();
    assert_eq!(bytes.last(), Some(&0));
    let (journal, _) = Journal::open(MemStorage { bytes }).unwrap();
    let mark = journal.mark();
    let storage = journal.storage().clone();
    let (journal, found) = Journal::open_from(storage, mark, None).unwrap();
    assert_eq!(found.commands, []);
    assert_eq!(journal.mark(), mark);
}

/// Counts how often it is cut.
#[derive(Default)]
struct Counting(MemStorage, usize);

impl Storage for Counting {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.append(bytes)
    }
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>> {
        self.0.read_from(offset)
    }
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.1 += 1;
        self.0.truncate(len)
    }
}

#[test]
fn only_a_torn_tail_is_cut_and_one_of_the_second_format_is_torn() {
    let (mut journal, _) = Journal::open(Counting::default()).unwrap();
    journal.append(&Command::Expire { now: 1 }).unwrap();
    let clean = journal.storage().0.clone();
    let (journal, _) = Journal::open(Counting(clean, 0)).unwrap();
    assert_eq!(journal.storage().1, 0);

    let mut bytes = b"LCJ2".to_vec();
    bytes.extend(100_u32.to_le_bytes());
    bytes.extend([7; 20]);
    let (journal, found) = Journal::open(Counting(MemStorage { bytes }, 0)).unwrap();
    assert_eq!((found.commands.len(), found.torn_bytes), (0, 28));
    assert_eq!(journal.storage().1, 1);
}

#[test]
fn a_failure_of_history_is_told_once_to_readers_and_for_good_to_writers() {
    let disk = MemDisk::default();
    let mut book = open(&disk, SMALL);
    book.execute(&accounts(2)).unwrap();
    for n in 1..40 {
        send(&mut book, vec![t(n, 1, 2)]);
        keep(&mut book);
    }
    drop(book);
    let mut book = open(&disk, SMALL);
    for (name, bytes) in &mut disk.files().files {
        if name.starts_with("run-") {
            for b in bytes {
                *b ^= 1;
            }
        }
    }
    let mut statement = book.postings_of(AccountId(1));
    assert!(statement.by_ref().any(|p| p.is_err()));
    assert!(statement.next().is_none());
    drop(statement);

    disk.files().fuse = Some(0);
    for n in 100.. {
        assert!(n < 140, "the disk was never needed");
        send(&mut book, vec![t(n, 1, 2)]);
        if book.settle(Mark::START).is_err() || book.publish().is_err() {
            break;
        }
    }
    assert!(matches!(
        book.settle(Mark::START),
        Err(StoreError::Poisoned)
    ));
    assert!(matches!(book.publish(), Err(StoreError::Poisoned)));
}

#[test]
fn clearing_nothing_succeeds_and_no_level_is_made_before_it_is_needed() {
    PagedBook::clear(&MemDisk::default()).unwrap();
    let mut book = open(&MemDisk::default(), SMALL);
    book.execute(&accounts(2)).unwrap();
    for n in 1..80 {
        send(&mut book, vec![t(n, 1, 2)]);
        keep(&mut book);
        assert_ne!(book.levels().last(), Some(&0), "after {n}");
    }
    assert!(book.levels().len() > 2);
}

#[test]
fn a_stretch_takes_its_place_only_when_it_is_due() {
    let mut book = open(&MemDisk::default(), SMALL);
    book.execute(&accounts(2)).unwrap();
    keep(&mut book);
    // Four fill a stretch, and its run is due four later.
    for n in 1..=8 {
        assert_eq!(book.published(), None, "before {n}");
        send(&mut book, vec![t(n, 1, 2)]);
        keep(&mut book);
    }
    assert!(book.published().is_some());
}

/// Notes which threads remove files.
struct Removers(MemDisk, Arc<Mutex<Vec<ThreadId>>>);

impl Disk for Removers {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.0.append(name, bytes)
    }
    fn sync(&self, name: &str) -> io::Result<()> {
        self.0.sync(name)
    }
    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        self.0.read(name, at, into)
    }
    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        self.0.len(name)
    }
    fn names(&self) -> io::Result<Vec<String>> {
        self.0.names()
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.0.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.1.lock().unwrap().push(current().id());
        self.0.remove(name)
    }
}

#[test]
fn files_are_removed_on_another_thread_only_if_threads_are_wanted() {
    for threads in [false, true] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let disk = Arc::new(Removers(MemDisk::default(), seen.clone()));
        let sizes = Sizes { threads, ..SMALL };
        let mut book = PagedBook::open(disk, sizes).unwrap().book;
        book.execute(&accounts(2)).unwrap();
        for n in 1..60 {
            send(&mut book, vec![t(n, 1, 2)]);
            keep(&mut book);
        }
        drop(book);
        let seen = seen.lock().unwrap();
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|id| (*id != current().id()) == threads));
    }
}

#[test]
fn accounts_that_keep_changing_do_not_pile_up_on_disk() {
    let mut book = open(&MemDisk::default(), SMALL);
    book.execute(&accounts(16)).unwrap();
    for n in 0..400 {
        let pair = n % 8 * 2;
        send(&mut book, vec![t(n + 1, pair + 1, pair + 2)]);
        keep(&mut book);
    }
    assert!(book.account_rows() <= 64, "{}", book.account_rows());
}

#[test]
fn no_stretch_ends_before_the_journal_is_known_to_hold_it() {
    let disk = MemDisk::default();
    let mut book = open(&disk, SMALL);
    book.execute(&accounts(2)).unwrap();
    for n in 1..40 {
        send(&mut book, vec![t(n, 1, 2)]);
        book.settle_meanwhile().unwrap();
        book.publish().unwrap();
        assert_eq!(book.ends_next(), n >= 4);
    }
    let runs = |disk: &MemDisk| {
        let files = disk.files().files.clone();
        files.keys().filter(|name| name.starts_with("run-")).count()
    };
    assert_eq!(runs(&disk), 0);
    keep(&mut book);
    assert!(!book.ends_next());
    // What has begun is finished without a mark.
    for n in 40..44 {
        send(&mut book, vec![t(n, 1, 2)]);
        book.settle_meanwhile().unwrap();
        book.publish().unwrap();
    }
    assert!(runs(&disk) > 0 && book.published().is_some());
}
