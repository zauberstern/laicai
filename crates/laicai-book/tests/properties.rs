//! Whatever is thrown at it, the book keeps its invariants and its journal
//! reproduces it.

use laicai_book::{Account, Command, DurableBook, Ledger, MemStorage, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};
use proptest::prelude::*;

const EUR: Ledger = Ledger::currency(Currency::EUR);

#[derive(Clone, Debug)]
enum Op {
    Move {
        debit: u8,
        credit: u8,
        amount: u16,
        pending: bool,
        linked: bool,
        timeout: u8,
    },
    Resolve {
        which: u8,
        post: bool,
        amount: u16,
    },
    Tick {
        by: u8,
    },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0u8..6, 0u8..6, 0u16..2000, any::<bool>(), any::<bool>(), 0u8..20)
            .prop_map(|(debit, credit, amount, pending, linked, timeout)|
                Op::Move { debit, credit, amount, pending, linked, timeout }),
        3 => (0u8..64, any::<bool>(), 0u16..2000)
            .prop_map(|(which, post, amount)| Op::Resolve { which, post, amount }),
        1 => (0u8..30).prop_map(|by| Op::Tick { by }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn invariants_hold_and_replay_is_exact(ops in proptest::collection::vec(op(), 1..120)) {
        let (mut d, _) = DurableBook::open(MemStorage::default()).unwrap();
        let accounts = (1..=6u128)
            .map(|i| {
                let cell = CellId(if i <= 5 { 1 } else { 2 });
                let a = Account::new(AccountId(i), cell, EUR, code::CASH);
                if i % 2 == 0 { a.non_negative() } else { a }
            })
            .collect();
        d.submit(&Command::CreateAccounts { now: 1, accounts }).unwrap();

        let mut next_id = 1u128;
        let mut batch = Vec::new();
        let mut now = 10u64;
        for op in ops {
            match op {
                Op::Move { debit, credit, amount, pending, linked, timeout } => {
                    let mut t = Transfer::new(
                        TransferId(next_id),
                        AccountId(u128::from(debit) + 1),
                        AccountId(u128::from(credit) + 1),
                        u128::from(amount),
                        EUR,
                        20_260_101,
                    );
                    if pending { t = t.pending(u64::from(timeout)); }
                    if linked { t = t.linked(); }
                    next_id += 1;
                    batch.push(t);
                }
                Op::Resolve { which, post, amount } => {
                    let target = u128::from(which) % next_id.max(1) + 1;
                    let mut t = Transfer::new(
                        TransferId(next_id),
                        AccountId(1),
                        AccountId(2),
                        u128::from(amount),
                        EUR,
                        20_260_101,
                    );
                    if let Some(p) = d.book().transfer(TransferId(target)) {
                        t.debit = p.debit;
                        t.credit = p.credit;
                    }
                    t.pending_id = Some(TransferId(target));
                    t.flags.post_pending = post;
                    t.flags.void_pending = !post;
                    next_id += 1;
                    batch.push(t);
                }
                Op::Tick { by } => {
                    let start = d.book().clock().max(now);
                    if !batch.is_empty() {
                        d.submit(&Command::CreateTransfers { now: start, transfers: std::mem::take(&mut batch) }).unwrap();
                    }
                    now = d.book().clock() + u64::from(by);
                    d.submit(&Command::Expire { now }).unwrap();
                }
            }
            prop_assert_eq!(d.book().check(), Ok(()));
        }
        if !batch.is_empty() {
            let start = d.book().clock().max(now);
            d.submit(&Command::CreateTransfers { now: start, transfers: batch }).unwrap();
        }
        prop_assert_eq!(d.book().check(), Ok(()));

        let bytes = d.journal_mut().storage().bytes.clone();
        let (replayed, _) = DurableBook::open(MemStorage { bytes }).unwrap();
        let a: Vec<_> = d.book().accounts().cloned().collect();
        let b: Vec<_> = replayed.book().accounts().cloned().collect();
        prop_assert_eq!(a, b);
        prop_assert_eq!(d.book().postings(), replayed.book().postings());
        prop_assert_eq!(d.book().digest(), replayed.book().digest());
    }
}
