//! A transfer is kept in fewer bytes than it has, and has to come back
//! whole: every field, whatever is in it, from memory and from the disk.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::MemDisk;
use laicai_book::{
    Account, Book, Command, Ledger, Mark, PagedBook, PendingState, Posting, Reply, Transfer,
};
use laicai_core::{AccountId, CellId, TransferId};

/// More than a book has before it keeps its tables for many.
const ACCOUNTS: u64 = 700;

/// Rounds of the one history that outgrows the first blocks and the first index:
/// some 20,000 transfers, of which it takes more than 5,120.
const MANY: u64 = 3000;

/// Accounts with even and odd numbers keep different things.
fn ledger(account: u64) -> Ledger {
    Ledger(7 + u32::try_from(account % 2).unwrap())
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    /// Small, on both sides of 64 bits, or far beyond them.
    fn any_size(&mut self) -> u128 {
        let most = u128::from(u64::MAX);
        match self.below(6) {
            0 => most - u128::from(self.below(2)),
            1 => most + 1 + u128::from(self.below(2)),
            2 => 1 << 90 | u128::from(self.below(1000)),
            _ => 1 + u128::from(self.below(1000)),
        }
    }
}

/// What the book should say of every transfer it took, told plainly.
#[derive(Default)]
struct Told {
    transfers: BTreeMap<TransferId, (Transfer, Option<PendingState>)>,
    postings: Vec<Posting>,
}

impl Told {
    fn hear(&mut self, now: u64, transfers: &[Transfer], reply: &Reply) {
        for id in &reply.expired {
            self.transfers.get_mut(id).unwrap().1 = Some(PendingState::Expired);
        }
        let refused: BTreeSet<usize> = reply.transfer_errors.iter().map(|(at, _)| *at).collect();
        for (at, t) in transfers.iter().enumerate() {
            if refused.contains(&at) {
                continue;
            }
            let mut t = t.clone();
            t.timestamp = now + at as u64;
            if let Some(of) = t.pending_id {
                let (held, state) = self.transfers.get_mut(&of).unwrap();
                *state = Some(if t.flags.post_pending {
                    PendingState::Posted
                } else {
                    PendingState::Voided
                });
                if t.amount == 0 {
                    t.amount = held.amount;
                }
            }
            if !t.flags.pending && !t.flags.void_pending {
                self.postings.push(Posting {
                    transfer: t.id,
                    debit: t.debit,
                    credit: t.credit,
                    amount: t.amount,
                    effective: t.effective,
                    timestamp: t.timestamp,
                });
            }
            let state = t.flags.pending.then_some(PendingState::Open);
            self.transfers.insert(t.id, (t, state));
        }
    }

    /// Every movement of one account, newest first.
    fn of(&self, account: AccountId) -> Vec<Posting> {
        let its = |p: &&Posting| p.debit == account || p.credit == account;
        self.postings.iter().rev().filter(its).copied().collect()
    }

    fn open(&self) -> Vec<Transfer> {
        let all = self.transfers.values();
        let open = all.filter(|(_, state)| *state == Some(PendingState::Open));
        open.map(|(t, _)| t.clone()).collect()
    }
}

/// A batch in which every field takes every kind of value.
fn batch(rng: &mut Rng, last: &mut u64, open: &[Transfer]) -> Vec<Transfer> {
    let mut left: Vec<&Transfer> = open.iter().collect();
    let length = 1 + rng.below(12);
    (0..length)
        .map(|at| {
            *last += 1;
            let debit = 1 + rng.below(ACCOUNTS);
            let credit = 1 + (debit + 1 + 2 * rng.below(ACCOUNTS / 2 - 1)) % ACCOUNTS;
            let mut t = Transfer::new(
                TransferId(u128::from(*last) << (rng.below(2) * 64)),
                AccountId(u128::from(debit)),
                AccountId(u128::from(credit)),
                rng.any_size(),
                ledger(debit),
                20_260_101 + u32::try_from(rng.below(28)).unwrap(),
            );
            t.code = u16::try_from(rng.below(1 << 16)).unwrap();
            if rng.below(3) == 0 {
                t.user_data = rng.any_size();
            }
            match rng.below(5) {
                0 | 1 => {
                    t.flags.pending = true;
                    t.timeout = rng.below(2) * rng.below(3000);
                }
                2 | 3 if !left.is_empty() => {
                    let pick = usize::try_from(rng.below(left.len() as u64)).unwrap();
                    let of = left.swap_remove(pick);
                    (t.debit, t.credit) = (of.debit, of.credit);
                    t.pending_id = Some(of.id);
                    t.flags.post_pending = rng.below(3) > 0;
                    t.flags.void_pending = !t.flags.post_pending;
                    // It says nothing to the one that settles, and is kept.
                    t.timeout = rng.below(2) * rng.below(9);
                    t.amount = match rng.below(3) {
                        0 if t.flags.post_pending => 1 + of.amount / 3,
                        1 => of.amount,
                        _ => 0,
                    };
                    // Too much, now and then, so that its chain is undone.
                    if rng.below(8) == 0 {
                        t.amount = of.amount + 1;
                    }
                }
                _ => {}
            }
            t.flags.linked = at + 1 < length && rng.below(2) == 0;
            t
        })
        .collect()
}

#[test]
fn every_field_of_a_transfer_comes_back() {
    for (seed, rounds) in [(0, 600), (1, 600), (2, 600), (3, 600), (4, MANY)] {
        let mut rng = Rng(seed);
        let mut told = Told::default();
        let mut plain = Book::new();
        let sizes = Sizes {
            stretch: 200,
            fanout: 2,
            cache: 8,
            threads: false,
        };
        let mut paged = PagedBook::open(Arc::new(MemDisk::default()), sizes)
            .unwrap()
            .book;
        let account = |n| Account::new(AccountId(u128::from(n)), CellId(1), ledger(n), 1);
        let opening = Command::CreateAccounts {
            now: 1,
            accounts: (1..=ACCOUNTS).map(account).collect(),
        };
        assert_eq!(plain.execute(&opening), Reply::default());
        paged.execute(&opening).unwrap();
        let (mut last, mut failed) = (0, 0);
        for round in 0..rounds {
            let now = plain.clock() + rng.below(20);
            let transfers = batch(&mut rng, &mut last, &told.open());
            let command = Command::CreateTransfers { now, transfers };
            let reply = plain.execute(&command);
            assert_eq!(paged.execute(&command).unwrap(), reply);
            paged.settle(Mark::START).unwrap();
            paged.publish().unwrap();
            let Command::CreateTransfers { transfers, .. } = command else {
                unreachable!()
            };
            failed += reply.transfer_errors.len();
            told.hear(now, &transfers, &reply);
            for t in &transfers {
                let known = told.transfers.get(&t.id);
                assert_eq!(plain.transfer(t.id).as_ref(), known.map(|(t, _)| t));
                assert_eq!(plain.pending_state(t.id), known.and_then(|(_, s)| *s));
            }
            if round % 100 == 99 {
                assert_eq!(plain.check(), Ok(()));
                assert_eq!(paged.check().unwrap(), Ok(()));
            }
        }
        assert!(failed > 100, "chains were to fail, and {failed} did");
        assert!(rounds < MANY || told.transfers.len() > 5120, "too few");
        assert!(paged.memory().transfer(TransferId(1)).is_none(), "it paged");

        assert!(plain.postings().eq(told.postings.iter().copied()));
        assert_eq!(plain.open_reservations(), told.open());
        assert_eq!(paged.memory().open_reservations(), told.open());
        for (id, (t, state)) in &told.transfers {
            assert_eq!(plain.transfer(*id).as_ref(), Some(t));
            assert_eq!(plain.pending_state(*id), *state);
            assert_eq!(paged.transfer(*id).unwrap().as_ref(), Some(t));
            assert_eq!(paged.pending_state(*id).unwrap(), *state);
        }
        for n in 1..=ACCOUNTS {
            let id = AccountId(u128::from(n));
            assert!(plain.postings_of(id).eq(told.of(id)));
            let past: Result<Vec<Posting>, _> = paged.postings_of(id).collect();
            assert_eq!(past.unwrap(), told.of(id));
        }
        assert_eq!(paged.digest().unwrap(), plain.digest());
    }
}

/// The tables for many are made once, and not again each time a chain that
/// fails has taken the book back to where they were made.
#[test]
fn failing_where_the_tables_are_made_costs_no_more_than_elsewhere() {
    let ledger = Ledger(7);
    let one = |id: u64, amount| {
        let (a, b) = (AccountId(1), AccountId(2));
        Transfer::new(TransferId(id.into()), a, b, amount, ledger, 20_260_101)
    };
    let time = |filled: u64| {
        let mut book = Book::new();
        let accounts = (1..=2).map(|n| Account::new(AccountId(n), CellId(1), ledger, 1));
        book.execute(&Command::CreateAccounts {
            now: 1,
            accounts: accounts.collect(),
        });
        let transfers = (1..=filled).map(|id| one(id, 1)).collect();
        let now = book.clock();
        book.execute(&Command::CreateTransfers { now, transfers });
        let failing = |n: u64| [one(2 * n, 1).linked(), one(2 * n + 1, 0)];
        let transfers = (5_000..25_000).flat_map(failing).collect();
        let now = book.clock();
        let command = Command::CreateTransfers { now, transfers };
        let began = std::time::Instant::now();
        assert_eq!(book.execute(&command).transfer_errors.len(), 40_000);
        began.elapsed()
    };
    let least = |filled| (0..3).map(|_| time(filled)).min().unwrap();
    let (there, elsewhere) = (least(1 << 10), least(900));
    assert!(there < elsewhere * 5, "{there:?} and not {elsewhere:?}");
}
