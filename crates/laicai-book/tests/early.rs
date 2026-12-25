//! What a book says of an account before all of it is back is what it will
//! say of it then, or nothing.

use laicai_book::store::Sizes;
use laicai_book::store::disk::MemDisk;
use laicai_book::{
    Account, Answer, Book, Command, DurableBook, DurablePages, Journal, Ledger, MemStorage,
    PagedBook, Starting, Transfer,
};
use laicai_core::{AccountId, CellId, TransferId};
use std::sync::Arc;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    /// Once in so many times, and never if that is zero.
    fn once_in(&mut self, n: u64) -> bool {
        n > 0 && self.below(n) == 0
    }
}

/// How often there is something that others can depend on: once in so many
/// transfers, or never.
#[derive(Clone, Copy, Debug, Default)]
struct Odd {
    repeated: u64,
    pending: u64,
    linked: u64,
    limited: bool,
    enormous: u64,
    early: u64,
    /// Whether identifiers come in any order.
    scattered: bool,
    /// Whether there are only small batches.
    small: bool,
}

const ACCOUNTS: u64 = 40;

fn history(seed: u64, commands: usize, odd: Odd) -> Vec<Command> {
    let mut rng = Rng(seed);
    let account = |n: u64, limited: bool| {
        let mut a = Account::new(
            AccountId(n.into()),
            CellId(1),
            Ledger(1 + u32::from(n == 7)),
            1,
        );
        a.flags.debits_must_not_exceed_credits = limited && n.is_multiple_of(5);
        a.flags.credits_must_not_exceed_debits = limited && n.is_multiple_of(11);
        a
    };
    let id = |n: u64| {
        let n = if odd.scattered {
            n.wrapping_mul(0x9e37_79b9_7f4a_7c15)
        } else {
            n
        };
        TransferId(u128::from(n) << 8 | 1)
    };
    // Some are opened late, and some never.
    let first = (1..=ACCOUNTS - 10)
        .map(|n| account(n, odd.limited))
        .collect();
    let mut out = vec![Command::CreateAccounts {
        now: 1,
        accounts: first,
    }];
    let (mut clock, mut last) = (100, 0);
    for _ in 1..commands {
        clock += 9_000;
        let now = if rng.once_in(odd.early) {
            clock - 10_000
        } else {
            clock
        };
        if rng.once_in(30) {
            let accounts = (0..=rng.below(12)).map(|_| account(1 + rng.below(ACCOUNTS), false));
            out.push(Command::CreateAccounts {
                now,
                accounts: accounts.collect(),
            });
            continue;
        }
        if rng.once_in(50) {
            out.push(Command::Expire { now });
            continue;
        }
        let rows = if odd.small {
            1 + rng.below(6)
        } else if rng.once_in(40) {
            // More than one thread reads at a time.
            5_000
        } else {
            [1, 1, 3, 20, 100, 600][usize::try_from(rng.below(6)).unwrap()]
        };
        let transfers = (0..rows).map(|_| {
            let n = if last > 0 && rng.once_in(odd.repeated) {
                1 + rng.below(last)
            } else {
                last += 1;
                last
            };
            let debit = AccountId((1 + rng.below(ACCOUNTS)).into());
            let credit = AccountId((1 + rng.below(ACCOUNTS)).into());
            let amount = if rng.once_in(odd.enormous) {
                i128::MAX.unsigned_abs() / 3
            } else {
                rng.below(90).into()
            };
            let mut t = Transfer::new(id(n), debit, credit, amount, Ledger(1), 20_260_101);
            t.flags.linked = rng.once_in(odd.linked);
            if rng.once_in(odd.pending) {
                match rng.below(3) {
                    0 => (t.flags.pending, t.timeout) = (true, 900),
                    kind => {
                        t.pending_id = Some(id(1 + rng.below(last)));
                        t.flags.post_pending = kind == 1;
                        t.flags.void_pending = kind == 2;
                    }
                }
            }
            t
        });
        out.push(Command::CreateTransfers {
            now,
            transfers: transfers.collect(),
        });
    }
    out
}

fn threads(threads: bool) -> Sizes {
    Sizes {
        stretch: 1_000,
        fanout: 3,
        cache: 64,
        threads,
    }
}

/// Writes a history as a server would, several commands at a time, and
/// returns what is on the disk.
fn written(commands: &[Command]) -> (Vec<u8>, MemDisk) {
    let disk = MemDisk::default();
    let mut paged = PagedBook::open(Arc::new(disk.clone()), threads(false))
        .unwrap()
        .book;
    let (mut journal, _) = Journal::open(MemStorage::default()).unwrap();
    for (n, some) in commands.chunks(3).enumerate() {
        if n % 2 == 0 {
            journal.append_all(some).unwrap();
        } else {
            for command in some {
                journal.append(command).unwrap();
            }
        }
        for command in some {
            paged.execute(command).unwrap();
        }
        paged.settle(journal.mark()).unwrap();
        paged.publish().unwrap();
    }
    drop(paged);
    (journal.storage().bytes.clone(), disk)
}

/// The whole book.
fn carried_out(commands: &[Command]) -> Book {
    let mut book = Book::new();
    for command in commands {
        book.execute(command);
    }
    book
}

/// Every account, and one that nobody has heard of.
fn ids() -> impl Iterator<Item = AccountId> {
    (1..=ACCOUNTS + 1).map(|n| AccountId(n.into()))
}

/// All there is to see of an account.
fn seen(account: Option<&Account>) -> Option<impl PartialEq + std::fmt::Debug> {
    account.map(|a| {
        let totals = [
            a.debits_pending,
            a.debits_posted,
            a.credits_pending,
            a.credits_posted,
        ];
        (
            (a.id, a.cell, a.ledger, a.code),
            a.flags,
            totals,
            a.timestamp,
        )
    })
}

/// Holds an answer to what the book says, and returns how many it is.
fn told(answer: &Answer, book: &Book, id: AccountId, what: &str) -> usize {
    let account = match answer {
        Answer::Account(account) => Some(account),
        Answer::NoAccount => None,
        Answer::NotYet => return 0,
    };
    assert_eq!(seen(account), seen(book.account(id)), "{what}: {id:?}");
    1
}

/// Asks after every account while the book is on its way, with a checkpoint
/// and without, and returns how many answers there were each way.
fn agree(bytes: &[u8], disk: &MemDisk, book: &Book, what: &str) -> [usize; 2] {
    let storage = MemStorage {
        bytes: bytes.to_vec(),
    };
    let pages: Starting<DurablePages<_>> =
        Starting::pages(storage.clone(), Arc::new(disk.clone()), threads(true)).unwrap();
    let journal: Starting<DurableBook<_>> = Starting::journal(storage).unwrap();
    let mut answers = [0, 0];
    for id in ids() {
        for (n, answer) in [pages.account(id), journal.account(id)]
            .into_iter()
            .enumerate()
        {
            answers[n] += told(&answer.unwrap(), book, id, what);
        }
    }
    let (pages, journal) = (pages.wait().unwrap(), journal.wait().unwrap());
    assert!(journal.book().accounts().eq(book.accounts()), "{what}");
    assert!(
        pages.book().memory().accounts().eq(book.accounts()),
        "{what}"
    );
    answers
}

/// Kinds of history, and whether every account is answered for, or none.
fn kinds() -> [(&'static str, Odd, Option<bool>); 11] {
    let none = Odd::default();
    [
        ("plain", none, Some(true)),
        (
            "scattered",
            Odd {
                scattered: true,
                ..none
            },
            Some(true),
        ),
        (
            "limited",
            Odd {
                limited: true,
                ..none
            },
            None,
        ),
        (
            "repeated",
            Odd {
                repeated: 4_000,
                ..none
            },
            None,
        ),
        (
            "repeated and scattered",
            Odd {
                repeated: 4_000,
                scattered: true,
                ..none
            },
            None,
        ),
        (
            "pending",
            Odd {
                pending: 3_000,
                ..none
            },
            None,
        ),
        (
            "small and pending",
            Odd {
                small: true,
                pending: 30,
                ..none
            },
            None,
        ),
        (
            "small and linked",
            Odd {
                small: true,
                linked: 30,
                ..none
            },
            None,
        ),
        (
            "linked",
            Odd {
                linked: 3_000,
                ..none
            },
            None,
        ),
        (
            "enormous",
            Odd {
                enormous: 2_000,
                ..none
            },
            Some(false),
        ),
        ("too early", Odd { early: 40, ..none }, Some(false)),
    ]
}

#[test]
fn an_early_answer_is_the_one_the_whole_book_gives() {
    let all = ids().count();
    let mut from_pages = 0;
    for (seed, (what, odd, answers)) in (0..).zip(kinds()) {
        for length in [1, 2, 10, 60, 150] {
            let what = format!("{what}, {length} commands");
            let commands = history(seed, length, odd);
            let (mut bytes, disk) = written(&commands);
            // What was written ahead, or not.
            bytes.resize(bytes.len() + [0, 100_000][length / 10 % 2], 0);
            let book = carried_out(&commands);
            let answered = agree(&bytes, &disk, &book, &what);
            match answers {
                Some(true) => {
                    assert_eq!(answered[1], all, "{what}");
                    // The rest may overtake it and remove what it reads.
                    from_pages += answered[0];
                }
                // Long ones have some of it in them.
                Some(false) if length == 150 => assert_eq!(answered[1], 0, "{what}"),
                _ => {}
            }
        }
    }
    assert!(from_pages > all, "{from_pages}");
}

/// Whatever became of the journal, an answer is one that the commands which
/// are left lead to. Where the book will not open, there either is none or
/// it is what it was before the damage.
#[test]
fn a_damaged_journal_is_not_answered_from() {
    let mut commands = history(3, 120, Odd::default());
    // It ends in one batch of several commands, one of them longer than what
    // a thread looks at.
    commands.extend([(1, 3), (2, 1), (3, 5_000)].map(|(n, rows)| wide(2_000_000 * n, n, n, rows)));
    let (bytes, _) = written(&commands);
    assert!(bytes.len() > 120_000, "{} bytes", bytes.len());
    let frames: Vec<usize> = (0..bytes.len())
        .filter(|at| bytes[*at..].starts_with(b"LCJ4"))
        .collect();
    let whole = carried_out(&commands);
    let mut rng = Rng(9);
    let mut answers = [0; 4];
    for n in 0..320 {
        let mut bytes = bytes.clone();
        // Half of it is done near the end.
        let from = [0, bytes.len() - 80_000][n / 4 % 2];
        let place =
            |rng: &mut Rng| from + usize::try_from(rng.below((bytes.len() - from) as u64)).unwrap();
        let (at, other) = (place(&mut rng), place(&mut rng));
        match n % 4 {
            0 => bytes[at] ^= 1 << rng.below(8),
            // It ends early, in zeros, and perhaps between two frames.
            1 => bytes[at..].fill(0),
            2 => bytes[frames[frames.len() - 1 - n / 4 % 20]..].fill(0),
            // Some of it never arrived.
            _ => bytes[at.min(other)..at.max(other)].fill(0),
        }
        let storage = MemStorage { bytes };
        let early = Starting::journal(storage.clone()).unwrap();
        let left = DurableBook::open(storage);
        let left = left.as_ref().map_or(&whole, |(book, _)| book.book());
        for id in [AccountId(1), AccountId(17), AccountId(ACCOUNTS.into())] {
            answers[n % 4] += told(&early.account(id).unwrap(), left, id, &format!("{n}"));
        }
    }
    assert!(
        answers[0] < 40 && answers[2] > 20,
        "{answers:?}: hardly any flipped bit is overlooked"
    );
}

/// A frame can go missing anywhere, also just where one thread stops reading
/// and the next begins.
#[test]
fn a_frame_that_cannot_be_found_is_missed() {
    let (bytes, _) = written(&history(3, 200, Odd::default()));
    let frames = (0..bytes.len()).filter(|at| bytes[*at..].starts_with(b"LCJ4"));
    let mut tried = 0;
    for at in frames {
        let mut bytes = bytes.clone();
        bytes[at] ^= 1;
        let early = Starting::journal(MemStorage { bytes }).unwrap();
        let answer = early.glance(AccountId(1)).unwrap();
        assert_eq!(answer, Answer::NotYet, "without the frame at {at}");
        tried += 1;
    }
    assert!(
        tried > 100 && bytes.len() > 100_000,
        "{tried} in {}",
        bytes.len()
    );
}

/// Transfers whose amounts do not pack.
fn wide(now: u64, ids: u64, seed: u64, rows: u64) -> Command {
    let mut rng = Rng(seed);
    let transfers = (0..rows).map(|n| {
        let id = TransferId((u128::from(ids) << 64) + u128::from(n));
        let [debit, credit] = [0, 1].map(|_| AccountId((1 + rng.below(20)).into()));
        let amount = (1 + rng.below(1 << 60)).into();
        Transfer::new(id, debit, credit, amount, Ledger(1), 20_260_101)
    });
    Command::CreateTransfers {
        now,
        transfers: transfers.collect(),
    }
}

/// Each part of the journal has its identifiers in order, and yet some come
/// twice.
#[test]
fn an_identifier_that_comes_back_much_later_is_noticed() {
    let mut commands = history(1, 1, Odd::default());
    commands.push(wide(1_000, 1, 1, 5_000));
    commands.push(wide(10_000, 1, 2, 5_000));
    let (bytes, disk) = written(&commands);
    let book = carried_out(&commands);
    agree(&bytes, &disk, &book, "twice");
}

/// What a batch left behind that did not arrive whole is for the whole book
/// to judge.
#[test]
fn the_remains_of_a_batch_are_not_passed_over() {
    let mut commands = history(1, 1, Odd::default());
    commands.push(wide(1_000, 1, 1, 5_000));
    let (mut bytes, _) = written(&commands);
    let answer = |bytes: &[u8]| {
        let bytes = bytes.to_vec();
        let early = Starting::journal(MemStorage { bytes }).unwrap();
        early.account(AccountId(1)).unwrap()
    };
    assert_ne!(answer(&bytes), Answer::NotYet);
    let last = (0..bytes.len()).rfind(|at| bytes[*at..].starts_with(b"LCJ4"));
    bytes[last.unwrap()..][..40_000].fill(0);
    assert_eq!(answer(&bytes), Answer::NotYet);
}

/// A reservation that was open at the checkpoint, and was given up after it.
#[test]
fn an_open_reservation_is_not_forgotten() {
    let mut commands = history(1, 1, Odd::default());
    let Command::CreateTransfers { mut transfers, .. } = wide(0, 9, 9, 1) else {
        unreachable!()
    };
    (transfers[0].flags.pending, transfers[0].timeout) = (true, 50_000);
    (transfers[0].debit, transfers[0].credit) = (AccountId(1), AccountId(2));
    commands.push(Command::CreateTransfers {
        now: 1_000,
        transfers,
    });
    for n in 1..30 {
        commands.push(wide(1_000 + 1_000 * n, n, n, 200));
        let mut commands = commands.clone();
        commands.push(Command::Expire { now: 1_000_000 });
        let (bytes, disk) = written(&commands);
        let book = carried_out(&commands);
        agree(&bytes, &disk, &book, &format!("after {n}"));
    }
}

/// And no damaged page either.
#[test]
fn a_damaged_page_is_not_answered_from() {
    let commands = history(4, 60, Odd::default());
    let (bytes, disk) = written(&commands);
    let whole = carried_out(&commands);
    let mut rng = Rng(5);
    let mut refused = 0;
    let names: Vec<String> = disk.files().files.keys().cloned().collect();
    assert!(names.len() > 2, "{names:?}");
    for name in names.iter().cycle().take(300) {
        let mut files = disk.files().clone();
        let file = files.files.get_mut(name).unwrap();
        let at = usize::try_from(rng.below(file.len() as u64)).unwrap();
        file[at] ^= 1 << rng.below(8);
        let storage = MemStorage {
            bytes: bytes.clone(),
        };
        let disk = Arc::new(MemDisk::from(files));
        let Ok(early) = Starting::pages(storage, disk, threads(false)) else {
            refused += 1;
            continue;
        };
        for id in ids() {
            match early.account(id) {
                Ok(answer) => _ = told(&answer, &whole, id, name),
                Err(_) => refused += 1,
            }
        }
    }
    assert!(refused > 0);
}

/// A journal is checked by many at once, each a part of it. Together they
/// find what one would.
#[test]
fn a_long_journal_with_one_flipped_bit_does_not_open() {
    let commands = history(6, 200, Odd::default());
    let (bytes, _) = written(&commands);
    let mut rng = Rng(1);
    for _ in 0..150 {
        let mut bytes = bytes.clone();
        // Not in the last batch, which may be taken for one cut short.
        let at = usize::try_from(rng.below(bytes.len() as u64 - 70_000)).unwrap();
        bytes[at] ^= 1 << rng.below(8);
        assert!(DurableBook::open(MemStorage { bytes }).is_err(), "at {at}");
    }
}
