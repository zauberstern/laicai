//! Behaviour of the book, one promise per test.

use std::cell::RefCell;
use std::rc::Rc;

use laicai_book::{
    Account, Book, Command, DurableBook, Journal, JournalError, Ledger, MemStorage, PendingState,
    Reply, Storage, Transfer, TransferError, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
const USD: Ledger = Ledger::currency(Currency::USD);
const ADLER: CellId = CellId(1);
const BRANDT: CellId = CellId(2);

fn acct(id: u128, cell: CellId, ledger: Ledger) -> Account {
    Account::new(AccountId(id), cell, ledger, code::CASH)
}

/// Accounts 1-3 in Adler (EUR; 1 cannot go negative), 4 in Brandt (EUR),
/// 5 in Adler (USD). Account 2 is funded with 1,000.00.
fn book() -> Book {
    let mut b = Book::new();
    let reply = b.execute(&Command::CreateAccounts {
        now: 1,
        accounts: vec![
            acct(1, ADLER, EUR).non_negative(),
            acct(2, ADLER, EUR),
            acct(3, ADLER, EUR),
            acct(4, BRANDT, EUR),
            acct(5, ADLER, USD),
        ],
    });
    assert_eq!(reply.account_errors, []);
    post(&mut b, vec![t(100, 2, 1, 100_000)]);
    b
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

fn post(b: &mut Book, transfers: Vec<Transfer>) -> Vec<(usize, TransferError)> {
    let now = b.clock();
    let reply = b.execute(&Command::CreateTransfers { now, transfers });
    b.check().expect("invariants hold after every command");
    reply.transfer_errors
}

#[test]
fn moves_value_and_keeps_both_sides_equal() {
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 25_000)]), []);
    assert_eq!(b.account(AccountId(1)).unwrap().credit_balance(), 75_000);
    assert_eq!(b.account(AccountId(3)).unwrap().credit_balance(), 25_000);
}

#[test]
fn refuses_to_overdraw_a_guarded_account() {
    let mut b = book();
    assert_eq!(
        post(&mut b, vec![t(1, 1, 3, 100_001)]),
        vec![(0, TransferError::ExceedsCredits)]
    );
}

#[test]
fn never_moves_value_across_cells() {
    let mut b = book();
    assert_eq!(
        post(&mut b, vec![t(1, 1, 4, 1)]),
        vec![(0, TransferError::CellsMustMatch)]
    );
}

#[test]
fn never_mixes_ledgers() {
    let mut b = book();
    assert_eq!(
        post(&mut b, vec![t(1, 1, 5, 1)]),
        vec![(0, TransferError::LedgerMustMatch)]
    );
}

#[test]
fn retries_are_answered_not_applied() {
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 10)]), []);
    assert_eq!(
        post(&mut b, vec![t(1, 1, 3, 10)]),
        vec![(0, TransferError::Exists)]
    );
    assert_eq!(
        post(&mut b, vec![t(1, 1, 3, 11)]),
        vec![(0, TransferError::ExistsWithDifferentFields)]
    );
    assert_eq!(b.account(AccountId(3)).unwrap().credit_balance(), 10);
}

#[test]
fn a_linked_chain_is_all_or_nothing() {
    let mut b = book();
    let errors = post(
        &mut b,
        vec![
            t(1, 1, 3, 50_000).linked(),
            t(2, 1, 3, 50_000).linked(),
            t(3, 1, 3, 1),
        ],
    );
    assert_eq!(
        errors,
        vec![
            (0, TransferError::LinkedEventFailed),
            (1, TransferError::LinkedEventFailed),
            (2, TransferError::ExceedsCredits),
        ]
    );
    assert_eq!(b.account(AccountId(1)).unwrap().credit_balance(), 100_000);
    assert!(b.transfer(TransferId(1)).is_none());
}

#[test]
fn a_batch_cannot_end_mid_chain() {
    let mut b = book();
    let errors = post(
        &mut b,
        vec![
            t(1, 1, 3, 1),
            t(2, 1, 3, 1).linked(),
            t(3, 1, 3, 1).linked(),
        ],
    );
    assert_eq!(
        errors,
        vec![
            (1, TransferError::LinkedEventFailed),
            (2, TransferError::LinkedEventChainOpen)
        ]
    );
    assert!(b.transfer(TransferId(1)).is_some());
}

#[test]
fn a_reservation_counts_against_the_balance_until_resolved() {
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 80_000).pending(0)]), []);
    assert_eq!(
        post(&mut b, vec![t(2, 1, 3, 30_000)]),
        vec![(0, TransferError::ExceedsCredits)]
    );

    let mut settle = t(3, 1, 3, 60_000);
    settle.flags.post_pending = true;
    settle.pending_id = Some(TransferId(1));
    assert_eq!(post(&mut b, vec![settle.clone()]), []);
    assert_eq!(b.pending_state(TransferId(1)), Some(PendingState::Posted));
    assert_eq!(b.account(AccountId(1)).unwrap().credit_balance(), 40_000);

    settle.id = TransferId(4);
    assert_eq!(
        post(&mut b, vec![settle]),
        vec![(0, TransferError::PendingTransferAlreadyPosted)]
    );
}

#[test]
fn a_reservation_cannot_settle_for_more_than_it_held() {
    let mut b = book();
    post(&mut b, vec![t(1, 1, 3, 10).pending(0)]);
    let mut settle = t(2, 1, 3, 11);
    settle.flags.post_pending = true;
    settle.pending_id = Some(TransferId(1));
    assert_eq!(
        post(&mut b, vec![settle]),
        vec![(0, TransferError::ExceedsPendingAmount)]
    );
}

#[test]
fn voiding_releases_the_reservation() {
    let mut b = book();
    post(&mut b, vec![t(1, 1, 3, 100_000).pending(0)]);
    let mut void = t(2, 1, 3, 0);
    void.flags.void_pending = true;
    void.pending_id = Some(TransferId(1));
    assert_eq!(post(&mut b, vec![void]), []);
    assert_eq!(b.account(AccountId(1)).unwrap().debits_pending, 0);
    assert_eq!(post(&mut b, vec![t(3, 1, 3, 100_000)]), []);
}

#[test]
fn an_unresolved_reservation_lapses_on_time() {
    let mut b = book();
    post(&mut b, vec![t(1, 1, 3, 70_000).pending(10)]);
    let created = b.transfer(TransferId(1)).unwrap().timestamp;
    let reply = b.execute(&Command::Expire { now: created + 9 });
    assert_eq!(reply.expired, []);
    let reply = b.execute(&Command::Expire { now: created + 10 });
    assert_eq!(reply.expired, vec![TransferId(1)]);
    b.check().unwrap();

    let mut late = t(2, 1, 3, 0);
    late.flags.post_pending = true;
    late.pending_id = Some(TransferId(1));
    assert_eq!(
        post(&mut b, vec![late]),
        vec![(0, TransferError::PendingTransferExpired)]
    );
}

#[test]
fn restatements_leave_the_past_reproducible() {
    let mut b = book();
    post(&mut b, vec![t(1, 1, 3, 10_000)]); // effective 2026-12-20
    let reported_at = b.clock() - 1; // the last timestamp handed out
    let mut restated = t(2, 1, 3, 500);
    restated.effective = 20_261_219; // a late fact about the day before
    post(&mut b, vec![restated]);

    let acct3 = AccountId(3);
    assert_eq!(b.credit_balance_as_of(acct3, 20_261_219, reported_at), 0);
    assert_eq!(b.credit_balance_as_of(acct3, 20_261_219, u64::MAX), 500);
    assert_eq!(
        b.credit_balance_as_of(acct3, 20_261_220, reported_at),
        10_000
    );
    assert_eq!(b.credit_balance_as_of(acct3, 20_261_220, u64::MAX), 10_500);
}

#[test]
fn the_journal_rebuilds_the_book_exactly() {
    let (mut d, _) = DurableBook::open(MemStorage::default()).unwrap();
    d.submit(&Command::CreateAccounts {
        now: 1,
        accounts: vec![acct(1, ADLER, EUR), acct(2, ADLER, EUR)],
    })
    .unwrap();
    d.submit(&Command::CreateTransfers {
        now: 10,
        transfers: vec![t(1, 1, 2, 5), t(2, 2, 1, 3).pending(4)],
    })
    .unwrap();
    let bytes = d.journal_mut().storage().bytes.clone();

    let (replayed, torn) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert_eq!(torn, 0);
    for id in [1, 2] {
        assert_eq!(
            replayed.book().account(AccountId(id)),
            d.book().account(AccountId(id))
        );
    }
}

fn journal_with_two_frames() -> Vec<u8> {
    let (mut d, _) = DurableBook::open(MemStorage::default()).unwrap();
    d.submit(&Command::CreateAccounts {
        now: 1,
        accounts: vec![acct(1, ADLER, EUR)],
    })
    .unwrap();
    d.submit(&Command::CreateAccounts {
        now: 2,
        accounts: vec![acct(2, ADLER, EUR)],
    })
    .unwrap();
    d.journal_mut().storage().bytes.clone()
}

#[test]
fn a_torn_tail_is_a_crash_and_is_dropped() {
    let mut bytes = journal_with_two_frames();
    bytes.truncate(bytes.len() - 3);
    let (d, torn) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert!(torn > 0);
    assert!(d.book().account(AccountId(1)).is_some());
    assert!(d.book().account(AccountId(2)).is_none());
}

#[test]
fn damage_before_good_frames_is_corruption_and_refuses_to_open() {
    let mut bytes = journal_with_two_frames();
    bytes[45] ^= 0x01; // inside the first frame's payload
    match DurableBook::open(MemStorage { bytes }) {
        Err(JournalError::Corrupt { offset: 0 }) => {}
        other => panic!("expected corruption at 0, got {other:?}"),
    }
}

#[test]
fn a_failed_sync_poisons_the_journal() {
    struct FailingSync(MemStorage);
    impl Storage for FailingSync {
        fn append(&mut self, b: &[u8]) -> std::io::Result<()> {
            self.0.append(b)
        }
        fn sync(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("EIO"))
        }
        fn read_from(&mut self, _: u64) -> std::io::Result<Vec<u8>> {
            self.0.read_all()
        }
        fn truncate(&mut self, len: u64) -> std::io::Result<()> {
            self.0.truncate(len)
        }
    }
    let (mut d, _) = DurableBook::open(FailingSync(MemStorage::default())).unwrap();
    let cmd = Command::CreateAccounts {
        now: 1,
        accounts: vec![acct(1, ADLER, EUR)],
    };
    assert!(matches!(d.submit(&cmd), Err(JournalError::Io(_))));
    assert!(matches!(d.submit(&cmd), Err(JournalError::Poisoned)));
    assert!(
        d.book().account(AccountId(1)).is_none(),
        "nothing applied without durability"
    );
}

#[test]
fn a_book_let_run_ahead_catches_up_in_one_batch_and_in_sequence() {
    let open = |now: u64| Command::CreateAccounts {
        now,
        accounts: vec![acct(u128::from(now), ADLER, EUR)],
    };
    let (mut d, _) = DurableBook::open(MemStorage::default()).unwrap();
    d.submit(&open(1)).unwrap();
    let synced = d.journal_mut().storage().bytes.len();
    for now in 2..=5 {
        assert_eq!(d.submit_ahead(&open(now)), Reply::default());
    }
    assert_eq!(d.ahead(), 4);
    assert!(d.book().account(AccountId(5)).is_some());
    assert_eq!(d.journal_mut().storage().bytes.len(), synced);
    // What comes the ordinary way does not overtake the others.
    d.submit(&open(6)).unwrap();
    assert_eq!(d.ahead(), 0);
    d.catch_up().unwrap();
    let bytes = d.journal_mut().storage().bytes.clone();
    let (_, found) = Journal::open(MemStorage {
        bytes: bytes.clone(),
    })
    .unwrap();
    assert_eq!(found.commands, (1..=6).map(open).collect::<Vec<_>>());
    assert_eq!(found.ends.len(), 3);
    // Cut anywhere in the shared batch, none of it is there.
    let end = usize::try_from(found.ends[1].offset).unwrap();
    for cut in synced..end {
        let bytes = bytes[..cut].to_vec();
        let (_, found) = Journal::open(MemStorage { bytes }).unwrap();
        assert_eq!(found.commands.len(), 1, "{cut}");
    }
}

/// `t` as the post (or void) of reservation `pending`.
fn settling(mut t: Transfer, pending: u128, post: bool) -> Transfer {
    t.flags.post_pending = post;
    t.flags.void_pending = !post;
    t.pending_id = Some(TransferId(pending));
    t
}

#[test]
fn a_plain_transfer_cannot_borrow_another_transfers_name() {
    // Only a post or a void may point at a reservation. Otherwise the
    // history would file this movement under the other one's accounts.
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 500).pending(0)]), []);
    let mut stray = t(2, 1, 3, 700);
    stray.pending_id = Some(TransferId(1));
    assert_eq!(
        post(&mut b, vec![stray.clone()]),
        [(0, TransferError::PendingIdMustBeEmpty)]
    );
    assert_eq!(
        post(&mut b, vec![stray.pending(0)]),
        [(0, TransferError::PendingIdMustBeEmpty)]
    );
    assert_eq!(b.account(AccountId(3)).unwrap().credit_balance(), 0);
}

#[test]
fn a_retried_void_is_recognised_as_the_same_void() {
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 500).pending(0)]), []);
    let void = settling(t(2, 1, 3, 0), 1, false);
    assert_eq!(post(&mut b, vec![void.clone()]), []);
    assert_eq!(post(&mut b, vec![void]), [(0, TransferError::Exists)]);
}

#[test]
fn the_end_of_time_and_the_end_of_money_are_refusals() {
    // A clock at the last tick has no room to number a batch.
    let mut b = book();
    let late = b.execute(&Command::CreateTransfers {
        now: u64::MAX,
        transfers: vec![t(1, 2, 3, 1), t(2, 2, 3, 1)],
    });
    assert_eq!(
        late.transfer_errors,
        [
            (0, TransferError::TimestampOverflow),
            (1, TransferError::TimestampOverflow)
        ]
    );
    let late = b.execute(&Command::CreateAccounts {
        now: u64::MAX,
        accounts: vec![acct(9, ADLER, EUR), acct(10, ADLER, EUR)],
    });
    assert_eq!(late.account_errors.len(), 2);
    assert!(b.account(AccountId(9)).is_none());
    b.check().unwrap();

    // An account's running totals stay within what a signed balance can
    // say, so a balance is never quietly capped.
    let mut b = book();
    // Account 2 has already paid out 100,000 in `book()`.
    let most = i128::MAX.unsigned_abs() - 100_001;
    assert_eq!(post(&mut b, vec![t(1, 2, 3, most)]), []);
    assert_eq!(
        post(&mut b, vec![t(2, 2, 3, 2)]),
        [(0, TransferError::Overflow)]
    );
    assert_eq!(post(&mut b, vec![t(3, 2, 3, 2).pending(0)]), []);
    assert_eq!(
        post(&mut b, vec![settling(t(4, 2, 3, 0), 3, true)]),
        [(0, TransferError::Overflow)]
    );
    assert_eq!(
        b.account(AccountId(3)).unwrap().credit_balance(),
        i128::MAX - 100_001
    );

    // An instrument number at the edge has no ledger of its own to wrap into.
    let edge = Ledger::instrument(laicai_core::InstrumentId(u32::MAX));
    assert_eq!(edge.as_instrument(), None);
    assert_eq!(
        Ledger::instrument(laicai_core::InstrumentId(7)).as_instrument(),
        Some(laicai_core::InstrumentId(7))
    );
}

#[test]
fn settling_for_less_releases_the_rest_and_a_retry_must_say_the_same() {
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 1, 3, 10).pending(0)]), []);
    assert_eq!(post(&mut b, vec![settling(t(2, 1, 3, 4), 1, true)]), []);
    // Four moved; the other six are free again, not lost and not held.
    let cash = b.account(AccountId(1)).unwrap();
    assert_eq!((cash.debits_posted, cash.debits_pending), (4, 0));

    // The same request again is recognised. "All of it" is a different
    // request, and all of it was never posted.
    assert_eq!(
        post(&mut b, vec![settling(t(2, 1, 3, 4), 1, true)]),
        vec![(0, TransferError::Exists)]
    );
    assert_eq!(
        post(&mut b, vec![settling(t(2, 1, 3, 0), 1, true)]),
        vec![(0, TransferError::ExistsWithDifferentFields)]
    );

    // Where all of it was posted, "all of it" is the same request.
    assert_eq!(post(&mut b, vec![t(3, 1, 3, 10).pending(0)]), []);
    assert_eq!(post(&mut b, vec![settling(t(4, 1, 3, 0), 3, true)]), []);
    assert_eq!(
        post(&mut b, vec![settling(t(4, 1, 3, 0), 3, true)]),
        vec![(0, TransferError::Exists)]
    );
}

#[test]
fn the_audit_can_add_up_a_ledger_larger_than_any_one_account() {
    // Three accounts, each near the most one account can hold. Their sum
    // does not fit the integer any one of them is kept in.
    let most = u128::try_from(i128::MAX).unwrap() - 100_000;
    let mut b = book();
    assert_eq!(post(&mut b, vec![t(1, 2, 3, most)]), []);
    assert_eq!(post(&mut b, vec![t(2, 3, 1, most)]), []);
    assert_eq!(post(&mut b, vec![t(3, 1, 2, most)]), []);
}

#[test]
fn what_a_batch_wrote_is_shown_before_the_disk_is_waited_for() {
    // It reads the file as somebody else would, and says when it was synced.
    struct Watched(MemStorage, Rc<RefCell<Vec<&'static str>>>);
    impl Storage for Watched {
        fn append(&mut self, b: &[u8]) -> std::io::Result<()> {
            self.1.borrow_mut().push("written");
            self.0.append(b)
        }
        fn sync(&mut self) -> std::io::Result<()> {
            self.1.borrow_mut().push("synced");
            self.0.sync()
        }
        fn read_from(&mut self, _: u64) -> std::io::Result<Vec<u8>> {
            self.0.read_all()
        }
        fn truncate(&mut self, len: u64) -> std::io::Result<()> {
            self.0.truncate(len)
        }
    }
    let command = Command::CreateAccounts {
        now: 1,
        accounts: vec![acct(1, ADLER, EUR)],
    };
    let seen = Rc::default();
    let watched = Watched(MemStorage::default(), Rc::clone(&seen));
    let (mut journal, _) = Journal::open(watched).unwrap();
    seen.borrow_mut().clear();
    let mut shown = Vec::new();
    let show = |bytes: &[u8]| {
        seen.borrow_mut().push("shown");
        shown.extend_from_slice(bytes);
    };
    journal.append_showing(&[command], show).unwrap();
    assert_eq!(*seen.borrow(), ["written", "shown", "synced"]);
    let bytes = &journal.storage().0.bytes;
    assert!(!shown.is_empty() && bytes.ends_with(&shown));

    // Nothing written is nothing to wait for, and is said as well.
    let mut told = None;
    journal
        .append_showing(&[], |b| told = Some(b.len()))
        .unwrap();
    assert_eq!(told, Some(0));
}

#[test]
fn a_batch_of_commands_is_made_durable_with_one_sync() {
    #[derive(Default)]
    struct Counting {
        inner: MemStorage,
        syncs: u32,
    }
    impl Storage for Counting {
        fn append(&mut self, b: &[u8]) -> std::io::Result<()> {
            self.inner.append(b)
        }
        fn sync(&mut self) -> std::io::Result<()> {
            self.syncs += 1;
            self.inner.sync()
        }
        fn read_from(&mut self, _: u64) -> std::io::Result<Vec<u8>> {
            self.inner.read_all()
        }
        fn truncate(&mut self, len: u64) -> std::io::Result<()> {
            self.inner.truncate(len)
        }
    }
    let commands: Vec<Command> = (1..=5)
        .map(|now| Command::CreateAccounts {
            now,
            accounts: vec![acct(u128::from(now), ADLER, EUR)],
        })
        .collect();
    let (mut journal, _) = Journal::open(Counting::default()).unwrap();
    journal.append_all(&commands).unwrap();
    journal.append_all(&[]).unwrap();
    assert_eq!(journal.storage().syncs, 1);

    // What was written is five frames like any other five.
    let bytes = journal.storage().inner.bytes.clone();
    let (_, recovery) = Journal::open(MemStorage { bytes }).unwrap();
    assert_eq!(recovery.commands, commands);
}

#[test]
fn a_digest_tells_two_books_apart_and_nothing_else() {
    let open = Command::CreateAccounts {
        now: 1,
        accounts: vec![acct(1, ADLER, EUR), acct(2, ADLER, EUR)],
    };
    let pay = |id, amount, now| Command::CreateTransfers {
        now,
        transfers: vec![Transfer::new(
            TransferId(id),
            AccountId(1),
            AccountId(2),
            amount,
            EUR,
            20_260_101,
        )],
    };
    let book = |commands: &[Command]| {
        let mut book = Book::new();
        for command in commands {
            book.execute(command);
        }
        book.digest()
    };
    let told = [open.clone(), pay(7, 100, 2), pay(8, 50, 3)];
    assert_eq!(book(&told), book(&told));
    assert_ne!(book(&told), book(&told[..2]));
    // One cent, one tick, or the same two payments under other names.
    assert_ne!(
        book(&told),
        book(&[open.clone(), pay(7, 100, 2), pay(8, 51, 3)])
    );
    assert_ne!(
        book(&told),
        book(&[open.clone(), pay(7, 100, 2), pay(8, 50, 4)])
    );
    assert_ne!(book(&told), book(&[open, pay(8, 100, 2), pay(7, 50, 3)]));
}

/// However they are numbered, and the more so if in turn.
#[test]
fn accounts_come_in_order_whatever_order_they_were_opened_in() {
    let orders: [&[u128]; 5] = [
        &[1, 2, 3, 4, 5],
        &[5, 4, 3, 2, 1],
        &[3, 4, 9, 1, 5, 10, 11, 2],
        &[7],
        &[],
    ];
    for order in orders {
        let mut book = Book::new();
        for (now, id) in (1..).zip(order) {
            let account = Account::new(
                AccountId(*id),
                CellId(1),
                Ledger::currency(Currency::EUR),
                1,
            );
            let accounts = vec![account];
            let reply = book.execute(&Command::CreateAccounts { now, accounts });
            assert_eq!(reply.account_errors, []);
        }
        let mut sorted = order.to_vec();
        sorted.sort_unstable();
        assert!(book.accounts().map(|a| &a.id.0).eq(&sorted));
        for from in 0..12 {
            for to in from..12 {
                let found = book.accounts_between(AccountId(from)..=AccountId(to));
                let meant = sorted.iter().filter(|id| (from..=to).contains(id));
                assert!(
                    found.map(|a| &a.id.0).eq(meant),
                    "{from} to {to} of {order:?}"
                );
            }
        }
    }
}
