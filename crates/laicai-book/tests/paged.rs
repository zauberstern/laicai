//! The book on disk against the book in memory: the same commands, the same
//! replies and the same answers, whatever is in memory and whatever is not,
//! and after a crash at any moment.

use laicai_book::store::Sizes;
use laicai_book::store::disk::{Disk, FileDisk, MemDisk, MemFiles};
use laicai_book::{
    Account, Book, Command, Journal, Ledger, Mark, MemStorage, Opened, PagedBook, Posting, Transfer,
};
use laicai_core::{AccountId, CellId, Domain, TransferId};
use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const ACCOUNTS: u64 = 9;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// A history with a little of everything in it: identifiers that come back,
/// reservations settled soon, late, twice or never, chains that fail.
fn history(seed: u64, commands: usize) -> Vec<Command> {
    let mut rng = Rng(seed);
    let ledger = Ledger(1);
    let mut clock = 1;
    let mut last = 0_u64;
    let mut out = Vec::new();
    // Identifiers are scattered, so that every run spans all of them.
    let id = |n: u64| TransferId(u128::from(n.wrapping_mul(0x9e37_79b9_7f4a_7c15)) << 32 | 1);
    let accounts = (1..=ACCOUNTS)
        .map(|n| {
            let mut a = Account::new(AccountId(u128::from(n)), CellId(1), ledger, 1);
            a.flags.debits_must_not_exceed_credits = n % 4 == 0;
            a
        })
        .collect();
    out.push(Command::CreateAccounts {
        now: clock,
        accounts,
    });
    for _ in 1..commands {
        clock += 40;
        match rng.below(20) {
            0 => {
                out.push(Command::Expire { now: clock });
                continue;
            }
            1 => {
                let n = 100 + rng.below(50);
                let a = Account::new(AccountId(u128::from(n)), CellId(1), ledger, 2);
                out.push(Command::CreateAccounts {
                    now: clock,
                    accounts: vec![a],
                });
                continue;
            }
            _ => {}
        }
        let transfers = (0..=rng.below(6))
            .map(|_| {
                // Now and then, one there has been before.
                let n = if last > 0 && rng.below(12) == 0 {
                    1 + rng.below(last)
                } else {
                    last += 1;
                    last
                };
                let debit = 1 + rng.below(ACCOUNTS);
                let credit = 1 + (debit + rng.below(ACCOUNTS - 1)) % ACCOUNTS;
                let mut t = Transfer::new(
                    id(n),
                    AccountId(u128::from(debit)),
                    AccountId(u128::from(credit)),
                    u128::from(1 + rng.below(90)),
                    ledger,
                    20_260_101 + u32::try_from(rng.below(28)).unwrap(),
                );
                t.flags.linked = rng.below(7) == 0;
                match rng.below(8) {
                    0 | 1 => {
                        t.flags.pending = true;
                        t.timeout = rng.below(3) * 400;
                    }
                    2 | 3 => {
                        // Of any age, and most often not a reservation.
                        let of = id(1 + rng.below(last));
                        t.pending_id = Some(of);
                        t.amount = u128::from(rng.below(2) * 5);
                        t.flags.post_pending = rng.below(3) > 0;
                        t.flags.void_pending = !t.flags.post_pending;
                    }
                    _ => {}
                }
                t
            })
            .collect();
        out.push(Command::CreateTransfers {
            now: clock,
            transfers,
        });
    }
    settle_some(&mut out);
    out
}

/// Gives half of the posts and voids the accounts of the reservation they
/// name, without which none would ever succeed.
fn settle_some(commands: &mut [Command]) {
    let mut seen: Vec<Transfer> = Vec::new();
    for command in commands {
        let Command::CreateTransfers { transfers, .. } = command else {
            continue;
        };
        for t in transfers {
            if t.pending_id.is_some() {
                let open: Vec<&Transfer> = seen.iter().filter(|t| t.flags.pending).collect();
                let pick = usize::try_from(t.id.0 >> 40).unwrap();
                if let Some(of) = open.get(pick % open.len().max(1)) {
                    t.pending_id = Some(of.id);
                    (t.debit, t.credit) = (of.debit, of.credit);
                }
            }
            seen.push(t.clone());
        }
    }
}

const SMALL: Sizes = Sizes {
    stretch: 5,
    fanout: 2,
    cache: 3,
    threads: false,
};

fn agree(paged: &PagedBook, plain: &Book) {
    assert_eq!(paged.digest().unwrap(), plain.digest());
    assert_eq!(paged.check().unwrap(), Ok(()));
    assert!(paged.memory().accounts().eq(plain.accounts()));
    for account in plain.accounts() {
        let past: Result<Vec<Posting>, _> = paged.postings_of(account.id).collect();
        assert!(past.unwrap().into_iter().eq(plain.postings_of(account.id)));
        for (on, by) in [(20_260_110, 900), (20_260_120, u64::MAX), (u32::MAX, 2_000)] {
            assert_eq!(
                paged.credit_balance_as_of(account.id, on, by).unwrap(),
                plain.credit_balance_as_of(account.id, on, by)
            );
        }
    }
}

fn agree_on_transfers(paged: &PagedBook, plain: &Book, commands: &[Command]) {
    for command in commands {
        if let Command::CreateTransfers { transfers, .. } = command {
            for t in transfers {
                assert_eq!(paged.transfer(t.id).unwrap(), plain.transfer(t.id));
                assert_eq!(
                    paged.pending_state(t.id).unwrap(),
                    plain.pending_state(t.id)
                );
            }
        }
    }
}

/// Runs a history through both, comparing every reply.
fn both(commands: &[Command], disk: Arc<dyn Disk>, sizes: Sizes, look_every: usize) -> PagedBook {
    let Opened {
        book: mut paged,
        mark,
        ..
    } = PagedBook::open(disk, sizes).unwrap();
    assert_eq!(mark, Mark::START);
    let mut plain = Book::new();
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    for (i, command) in commands.iter().enumerate() {
        journal.append(command).unwrap();
        assert_eq!(paged.execute(command).unwrap(), plain.execute(command));
        paged.settle(journal.mark()).unwrap();
        // Not always at once: what is on the record comes first.
        if i % 3 > 0 {
            paged.publish().unwrap();
        }
        if i % look_every == 0 {
            agree(&paged, &plain);
        }
    }
    agree(&paged, &plain);
    agree_on_transfers(&paged, &plain, commands);
    paged
}

#[test]
fn it_answers_as_the_book_in_memory_does() {
    let mut accepted = 0;
    for seed in 0..12 {
        let commands = history(seed, 400);
        let sizes = Sizes {
            threads: seed % 2 == 1,
            ..SMALL
        };
        let paged = both(&commands, Arc::new(MemDisk::default()), sizes, 23);
        let levels = paged.levels();
        assert!(levels.len() >= 6, "{levels:?}");
        assert!(levels.iter().all(|runs| *runs < 4), "{levels:?}");
        let mut plain = Book::new();
        for command in &commands {
            plain.execute(command);
        }
        accepted += commands
            .iter()
            .flat_map(|c| match c {
                Command::CreateTransfers { transfers, .. } => transfers.as_slice(),
                _ => &[],
            })
            .filter(|t| t.flags.post_pending && plain.transfer(t.id).is_some())
            .count();
    }
    // Otherwise nothing old was ever asked for.
    assert!(accepted > 20, "{accepted} reservations settled");
}

#[test]
fn a_restart_reads_the_accounts_and_not_their_history() {
    let accounts = 200;
    let mut commands = vec![Command::CreateAccounts {
        now: 1,
        accounts: (1..=accounts)
            .map(|n| Account::new(AccountId(u128::from(n)), CellId(1), Ledger(1), 1))
            .collect(),
    }];
    let mut rng = Rng(3);
    for n in 0..2_000 {
        let debit = 1 + rng.below(accounts);
        let credit = 1 + (debit + rng.below(accounts - 1)) % accounts;
        let mut t = Transfer::new(
            TransferId(1 + n),
            AccountId(u128::from(debit)),
            AccountId(u128::from(credit)),
            1,
            Ledger(1),
            1,
        );
        t.effective = 1;
        commands.push(Command::CreateTransfers {
            now: 2,
            transfers: vec![t],
        });
    }
    let paged = both(&commands, Arc::new(MemDisk::default()), SMALL, 1_000);
    // Four thousand were written.
    assert!(
        paged.account_rows() < 4 * accounts,
        "{}",
        paged.account_rows()
    );
    assert!(paged.account_rows() >= accounts);
}

/// A disk that counts what is read from it.
#[derive(Debug, Default)]
struct Counting {
    disk: MemDisk,
    reads: AtomicU64,
    /// A file that is back after every removal, as it may be after a crash.
    keeps: Option<&'static str>,
}

impl Disk for Counting {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.disk.append(name, bytes)
    }
    fn sync(&self, name: &str) -> io::Result<()> {
        self.disk.sync(name)
    }
    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.disk.read(name, at, into)
    }
    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        self.disk.len(name)
    }
    fn names(&self) -> io::Result<Vec<String>> {
        self.disk.names()
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.disk.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        if self.keeps == Some(name) {
            return Ok(());
        }
        self.disk.remove(name)
    }
}

#[test]
fn history_being_cleared_when_the_machine_dies_still_opens() {
    let whole = MemDisk::default();
    drop(both(
        &history(5, 200),
        Arc::new(whole.clone()),
        SMALL,
        1_000,
    ));
    assert!(whole.names().unwrap().contains(&"checkpoint".to_owned()));
    let disk = Arc::new(Counting {
        disk: whole,
        keeps: Some("checkpoint"),
        ..Counting::default()
    });
    PagedBook::clear(&*disk).unwrap();
    let opened = PagedBook::open(disk, SMALL).unwrap();
    assert_eq!(opened.mark, Mark::START);
}

/// Most accounts are in few runs. Asking after one of them must not go down
/// the tree of every run there is.
#[test]
fn history_without_an_account_is_not_searched_for_it() {
    let disk = Arc::new(Counting::default());
    let sizes = Sizes {
        stretch: 1_000,
        fanout: 16,
        cache: 1,
        threads: false,
    };
    let opened = PagedBook::open(disk.clone(), sizes).unwrap();
    let mut paged = opened.book;
    let account = |n: u64| AccountId(u128::from(1 + n));
    // Only every second account ever moves.
    let accounts = 4_000;
    let all = (0..accounts).map(|n| Account::new(account(n), CellId(1), Ledger(1), 1));
    let mut commands = vec![Command::CreateAccounts {
        now: 1,
        accounts: all.collect(),
    }];
    for batch in 0..120 {
        let transfers = (0..100).map(|n| {
            let id = batch * 100 + n;
            let debit = 2 * (id % (accounts / 2));
            let credit = 2 * ((id + 7) % (accounts / 2));
            let id = TransferId(1 + u128::from(id));
            Transfer::new(id, account(debit), account(credit), 1, Ledger(1), 1)
        });
        commands.push(Command::CreateTransfers {
            now: accounts * (2 + batch),
            transfers: transfers.collect(),
        });
    }
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    for command in &commands {
        journal.append(command).unwrap();
        let reply = paged.execute(command).unwrap();
        assert!(reply.account_errors.is_empty() && reply.transfer_errors.is_empty());
        paged.settle(journal.mark()).unwrap();
        paged.publish().unwrap();
    }
    let runs = u64::try_from(paged.levels().iter().sum::<usize>()).unwrap();
    assert!(runs >= 5, "{runs} runs");

    let idle: Vec<_> = (0..accounts).filter(|n| n % 2 == 1).take(500).collect();
    let before = disk.reads.load(Ordering::Relaxed);
    for n in &idle {
        assert_eq!(paged.postings_of(account(*n)).count(), 0);
    }
    let reads = disk.reads.load(Ordering::Relaxed) - before;
    let asked = u64::try_from(idle.len()).unwrap() * runs;
    // The filter's index and a page of its bits, and now and then a false
    // alarm. The tree alone would take more than three.
    assert!(
        reads * 10 <= asked * 21,
        "{reads} pages read asking {asked} times"
    );
}

#[test]
fn a_real_directory_does_as_well() {
    let dir = std::env::temp_dir().join(format!("laicai-paged-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let commands = history(77, 300);
    let disk = FileDisk::open(&dir).unwrap();
    let whole = both(&commands, Arc::new(disk), SMALL, 100);
    let digest = whole.digest().unwrap();
    drop(whole);
    let Opened {
        book: again, mark, ..
    } = PagedBook::open(Arc::new(FileDisk::open(&dir).unwrap()), SMALL).unwrap();
    assert!(mark.position.commands > 250, "{mark:?}");
    let mut again = again;
    let from = usize::try_from(mark.position.commands).unwrap();
    for command in &commands[from..] {
        again.execute(command).unwrap();
    }
    assert_eq!(again.digest().unwrap(), digest);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Opens what a crash left and brings it up to the end of the journal.
fn restart(disk: MemFiles, journal: Vec<u8>) -> (PagedBook, u64) {
    resume(MemDisk::from(disk), journal)
}

fn resume(disk: MemDisk, journal: Vec<u8>) -> (PagedBook, u64) {
    let Opened {
        book: mut paged,
        mark,
        ..
    } = PagedBook::open(Arc::new(disk), SMALL).unwrap();
    let storage = MemStorage { bytes: journal };
    let (_, found) = Journal::open_from(storage, mark, None).unwrap();
    // One command to a batch here.
    for (command, end) in found.commands.iter().zip(found.ends) {
        paged.execute(command).unwrap();
        paged.settle(end).unwrap();
        paged.publish().unwrap();
    }
    (paged, mark.position.commands)
}

#[test]
fn a_crash_at_any_step_leaves_the_same_book() {
    let commands = history(5, 90);
    let run = |fuse: Option<u64>| {
        let disk = MemDisk::from(MemFiles {
            fuse,
            ..MemFiles::default()
        });
        let Opened {
            book: mut paged, ..
        } = PagedBook::open(Arc::new(disk.clone()), SMALL).unwrap();
        let mut plain = Book::new();
        let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
        for command in &commands {
            journal.append(command).unwrap();
            paged.execute(command).unwrap();
            plain.execute(command);
            if paged.settle(journal.mark()).is_err() || paged.publish().is_err() {
                break;
            }
        }
        let disk = disk.files().clone();
        (disk, journal.storage().bytes.clone(), plain)
    };
    let steps = run(None).0.steps;
    assert!(steps > 100_000, "{steps}");
    let mut begun = std::collections::BTreeSet::new();
    // Every step there is, less most of the bytes inside pages.
    for fuse in (0..steps).step_by(509) {
        let (disk, journal, plain) = run(Some(fuse));
        for keep in [false, true] {
            let (paged, from) = restart(disk.after_crash(keep), journal.clone());
            begun.insert(from);
            assert_eq!(paged.digest().unwrap(), plain.digest(), "at {fuse}");
            assert_eq!(paged.check().unwrap(), Ok(()));
        }
    }
    assert!(begun.len() > 10, "{begun:?}");
}

#[test]
fn no_flipped_bit_is_answered_from() {
    let commands = history(9, 60);
    let disk = MemDisk::default();
    let whole = both(&commands, Arc::new(disk.clone()), SMALL, 1_000);
    let digest = whole.digest().unwrap();
    drop(whole);
    let disk = disk.files().clone();
    let read = |disk: MemFiles| -> Result<_, laicai_book::store::StoreError> {
        let Opened {
            book: mut paged,
            mark,
            ..
        } = PagedBook::open(Arc::new(MemDisk::from(disk)), SMALL)?;
        let from = usize::try_from(mark.position.commands).unwrap();
        for command in &commands[from..] {
            paged.execute(command)?;
        }
        paged.digest()
    };
    assert_eq!(read(disk.clone()).unwrap(), digest);
    let mut refused = 0;
    for (name, bytes) in &disk.files {
        // Every bit of the checkpoint, and one in many of the pages, each
        // of which is covered by its digest whole.
        let every = if name == "checkpoint" { 1 } else { 997 };
        for bit in (0..bytes.len() * 8).step_by(every) {
            let mut hurt = disk.clone();
            hurt.files.get_mut(name).unwrap()[bit / 8] ^= 1 << (bit % 8);
            match read(hurt) {
                Err(_) => refused += 1,
                // A filter's page, or one in a run being merged.
                Ok(found) => assert_eq!(found, digest, "bit {bit} of {name}"),
            }
        }
    }
    assert!(refused > 1_000, "{refused}");
}

#[test]
fn a_checkpoint_counts_from_when_it_is_published() {
    let commands = history(3, 120);
    let disk = MemDisk::default();
    let open = || PagedBook::open(Arc::new(disk.clone()), SMALL).unwrap();
    let mut paged = open().book;
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    let mut published = None;
    for (i, command) in commands.iter().enumerate() {
        journal.append(command).unwrap();
        paged.execute(command).unwrap();
        paged.settle(journal.mark()).unwrap();
        let waiting = paged.unpublished();
        if i % 5 == 0 {
            paged.publish().unwrap();
            published = waiting.or(published);
        }
        // Somebody else, opening a copy of the directory now.
        let copy = MemDisk::from(disk.files().after_crash(true));
        let found = PagedBook::open(Arc::new(copy), SMALL).unwrap();
        assert_eq!(found.checkpoint, published);
    }
    assert!(published.is_some());
}

/// The journal has everything, so history in an earlier format is not read
/// but built again.
#[test]
fn history_from_an_earlier_release_is_built_again() {
    let commands = history(5, 120);
    let disk = MemDisk::default();
    let mut paged = PagedBook::open(Arc::new(disk.clone()), SMALL).unwrap().book;
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    for command in &commands {
        journal.append(command).unwrap();
        paged.execute(command).unwrap();
        paged.settle(journal.mark()).unwrap();
        paged.publish().unwrap();
    }
    // A journal that does not read has to leave history as it was: whoever
    // wrote it can still begin from it.
    let runs = |files: &MemFiles| {
        let names = files.files.keys().filter(|name| name.starts_with("run-"));
        names.cloned().collect::<BTreeSet<_>>()
    };
    let mut files = disk.files().clone();
    let mut older = 0;
    for bytes in files.files.values_mut() {
        if bytes.starts_with(b"LCK3") {
            let end = bytes.len() - 32;
            bytes[..4].copy_from_slice(b"LCK1");
            let sum = Domain::Checkpoint.hash(&bytes[..end]);
            bytes[end..].copy_from_slice(&sum.0);
            older += 1;
        }
    }
    assert!(older > 0);
    let before = runs(&files);
    let disk = MemDisk::from(files.clone());
    let opened = PagedBook::open(Arc::new(disk.clone()), SMALL).unwrap();
    assert!(opened.outdated && opened.checkpoint.is_none());
    drop(opened);
    assert_eq!(disk.files().files, files.files, "nothing is touched yet");

    let (again, from) = resume(disk.clone(), journal.storage().bytes.clone());
    assert_eq!(from, 0, "from the start of the journal");
    assert_eq!(again.check().unwrap(), Ok(()));
    let now = runs(&disk.files());
    assert!(!now.is_empty() && now.is_disjoint(&before), "old ones go");
    assert_eq!(again.digest().unwrap(), paged.digest().unwrap());
}

#[test]
fn transfers_with_low_ids_are_listed_wherever_they_are_kept() {
    let commands = history(5, 200);
    let mut memory = Book::new();
    let (mut paged, mut journal) = (
        PagedBook::open(Arc::new(MemDisk::default()), SMALL)
            .unwrap()
            .book,
        Journal::open(MemStorage::default()).unwrap().0,
    );
    let mut ids = BTreeSet::new();
    for command in &commands {
        memory.execute(command);
        journal.append(command).unwrap();
        paged.execute(command).unwrap();
        paged.settle(journal.mark()).unwrap();
        if let Command::CreateTransfers { transfers, .. } = command {
            ids.extend(transfers.iter().map(|t| t.id));
        }
    }
    assert!(
        paged.levels().iter().sum::<usize>() > 0,
        "{:?}",
        paged.levels()
    );
    let middle = *ids.iter().nth(ids.len() / 2).unwrap();
    let below: Vec<_> = ids
        .range(..middle)
        .filter_map(|id| memory.transfer(*id))
        .collect();
    assert!(below.len() > 1);
    assert_eq!(paged.transfers_below(middle).unwrap(), below);
}

#[test]
fn a_book_with_history_on_the_disk_does_not_speak_for_all_of_it() {
    // Reservations and their release, so that no movement is recorded.
    let usd = Ledger::currency(laicai_core::Currency::USD);
    let account = |id| Account::new(AccountId(id), laicai_core::CellId(1), usd, 1);
    // The first id has this upper half, and no other.
    let upper = 12_000_u64;
    let sizes = Sizes {
        stretch: 1_500,
        ..SMALL
    };
    let mut paged = PagedBook::open(Arc::new(MemDisk::default()), sizes)
        .unwrap()
        .book;
    let mut plain = Book::new();
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    let mut commands = vec![Command::CreateAccounts {
        now: 1,
        accounts: vec![account(1), account(2)],
    }];
    for n in 1..=2_000 {
        let half = if n == 1 { upper } else { 5 };
        let id = TransferId(u128::from(half) << 64 | u128::from(n));
        let mut reserved = Transfer::new(id, AccountId(1), AccountId(2), 1, usd, 20_260_101);
        reserved.flags.pending = true;
        let mut void = Transfer {
            id: TransferId(u128::from(n)),
            pending_id: Some(id),
            ..reserved.clone()
        };
        void.flags.pending = false;
        void.flags.void_pending = true;
        commands.push(Command::CreateTransfers {
            now: 2 * n + 10,
            transfers: vec![reserved, void],
        });
    }
    for command in &commands {
        journal.append(command).unwrap();
        assert_eq!(paged.execute(command).unwrap(), plain.execute(command));
        paged.settle(journal.mark()).unwrap();
        paged.publish().unwrap();
        if let Some(highest) = paged.memory().highest_under(upper) {
            assert!(highest >= 1, "there is a transfer with 1");
        }
    }
    assert_eq!(plain.highest_under(upper), Some(1));
}
