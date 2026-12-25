//! The book looks in small tables before it looks in large ones, and takes
//! a failed chain back from what the chain left. None of it may show.

use laicai_book::{
    Account, Book, Command, DurableBook, Ledger, MemStorage, Transfer, TransferError, code,
};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);

fn accounts(ids: impl IntoIterator<Item = u128>) -> Command {
    let account = |id| Account::new(AccountId(id), CellId(1), EUR, code::CASH);
    Command::CreateAccounts {
        now: 1,
        accounts: ids.into_iter().map(account).collect(),
    }
}

fn t(id: u128, debit: u128, credit: u128, amount: u128) -> Transfer {
    Transfer::new(
        TransferId(id),
        AccountId(debit),
        AccountId(credit),
        amount,
        EUR,
        20_261_225,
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

fn linked(mut all: Vec<Transfer>) -> Vec<Transfer> {
    let last = all.len() - 1;
    all[..last].iter_mut().for_each(|t| t.flags.linked = true);
    all
}

fn run(b: &mut Book, transfers: Vec<Transfer>) -> Vec<(usize, TransferError)> {
    let now = b.clock();
    let reply = b.execute(&Command::CreateTransfers { now, transfers });
    b.check().unwrap();
    reply.transfer_errors
}

fn all(b: &Book) -> Vec<Account> {
    b.accounts().cloned().collect()
}

/// Ids a power of two apart want the same place in a small table, and so
/// do ids that differ only high up.
fn crowd() -> Vec<u128> {
    let steps = (8..20).flat_map(|n| (1..4).map(move |k| k << n));
    let high = (1..40).map(|k| (k << 96) + 5);
    let mut ids: Vec<u128> = steps.chain(high).chain(1..6).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[test]
fn accounts_that_share_a_place_are_told_apart_before_and_after_a_restart() {
    let ids = crowd();
    let (mut book, _) = DurableBook::open(MemStorage::default()).unwrap();
    book.submit(&accounts(ids.iter().copied())).unwrap();
    for round in 0..2u128 {
        for (n, pair) in ids.windows(2).enumerate() {
            let id = round * 10_000 + n as u128 + 1;
            let now = book.book().clock();
            let transfers = vec![t(id, pair[0], pair[1], 7)];
            let reply = book.submit(&Command::CreateTransfers { now, transfers });
            assert_eq!(reply.unwrap().transfer_errors, []);
        }
        let now = book.book().clock();
        let transfers = vec![t(99_999, 1, 6, 1)];
        let reply = book.submit(&Command::CreateTransfers { now, transfers });
        let unknown = vec![(0, TransferError::CreditAccountNotFound)];
        assert_eq!(reply.unwrap().transfer_errors, unknown);
        for &id in &ids {
            let account = book.book().account(AccountId(id)).unwrap();
            assert_eq!(account.id, AccountId(id));
            let moved = 7 * (round + 1);
            let first = id == ids[0];
            let last = Some(&id) == ids.last();
            assert_eq!(account.debits_posted, if last { 0 } else { moved });
            assert_eq!(account.credits_posted, if first { 0 } else { moved });
        }
        book.book().check().unwrap();
        let kept = book.journal_mut().storage().clone();
        (book, _) = DurableBook::open(kept).unwrap();
    }
}

/// An id above every other is known to be new. One below may be new too, or
/// may not, and ids that differ only in their upper half are not the same.
#[test]
fn an_id_is_known_or_not_whatever_order_ids_come_in() {
    let mut b = Book::new();
    b.execute(&accounts(1..=2));
    let half = |n: u128| n << 64;
    let ids = [
        half(9) + 50,
        half(9) + 10,
        half(9 + 1021) + 10,
        half(9 + 2042),
        half(3) + 1,
        7,
        u128::MAX,
        1,
        half(9) + 60,
    ];
    for (n, id) in ids.into_iter().enumerate() {
        assert_eq!(run(&mut b, vec![t(id, 1, 2, 1)]), []);
        for (m, id) in ids.into_iter().enumerate() {
            assert_eq!(b.transfer(TransferId(id)).is_some(), m <= n, "{id}");
        }
        assert_eq!(
            run(&mut b, vec![t(id, 1, 2, 1)]),
            [(0, TransferError::Exists)]
        );
    }
    // In one batch, and taken back: then it is new again.
    let twice = linked(vec![t(half(5) + 9, 1, 2, 1), t(half(5) + 9, 1, 2, 2)]);
    let exists = TransferError::ExistsWithDifferentFields;
    let refused = [(0, TransferError::LinkedEventFailed), (1, exists)];
    assert_eq!(run(&mut b, twice), refused);
    assert_eq!(run(&mut b, vec![t(half(5) + 9, 1, 2, 1)]), []);
}

/// Every kind of transfer, in a chain that fails at its end.
#[test]
fn a_failed_chain_leaves_nothing_behind() {
    let mut b = Book::new();
    b.execute(&accounts(1..=3));
    let first = vec![
        t(1, 1, 2, 100),
        pending(t(2, 1, 2, 40), 1_000),
        pending(t(3, 2, 3, 30), 0),
        pending(t(4, 1, 3, 20), 1_000),
    ];
    assert_eq!(run(&mut b, first), []);
    let (before, movements) = (all(&b), b.postings().len());
    let open: Vec<Transfer> = b.open_reservations().into_iter().cloned().collect();

    let steps = [
        t(10, 2, 1, 5),
        settling(t(11, 1, 2, 15), 2, true),
        settling(t(12, 2, 3, 0), 3, false),
        pending(t(13, 3, 1, 8), 5),
        settling(t(14, 3, 1, 0), 13, true),
        pending(t(15, 3, 1, 9), 5),
        t(16, 1, 1, 1),
    ];
    // Cut short after each step, so that each is the last taken back.
    for whole in 1..steps.len() {
        let mut some = steps[..whole].to_vec();
        some.push(steps.last().unwrap().clone());
        let refused = run(&mut b, linked(some));
        assert_eq!(refused.len(), whole + 1);
        assert_eq!(refused[whole].1, TransferError::AccountsMustBeDifferent);
        assert_eq!(all(&b), before);
        assert_eq!(b.postings().len(), movements);
        assert!(b.open_reservations().into_iter().eq(&open));
        assert!((10..=16).all(|id| b.transfer(TransferId(id)).is_none()));
    }

    // Deadlines are as they were: the two with one lapse, and nothing that
    // was taken back does.
    let now = b.clock() + 2_000;
    let reply = b.execute(&Command::Expire { now });
    assert_eq!(reply.expired, [TransferId(2), TransferId(4)]);
    b.check().unwrap();

    // What is read as of a day follows the movements that are left.
    assert_eq!(b.postings_of(AccountId(1)).count(), 1);
    let good = steps[2..steps.len() - 2].to_vec();
    assert_eq!(run(&mut b, linked(good)), []);
    assert_eq!(b.postings_of(AccountId(1)).count(), 2);
}

/// A small table is no use to a book of very many accounts, and is given up.
#[test]
fn accounts_are_found_while_the_book_outgrows_its_small_table() {
    let mut b = Book::new();
    let mut id = 1;
    for many in [16_383, 1, 1, 5_000] {
        b.execute(&accounts(id..id + many));
        id += many;
        for of in [1, 2, 8_193, 16_383, id - 1] {
            assert_eq!(b.account(AccountId(of)).unwrap().id, AccountId(of));
        }
        assert_eq!(b.account(AccountId(id)), None);
    }
    assert_eq!(run(&mut b, vec![t(1, 16_384, 21_385, 3)]), []);
}
