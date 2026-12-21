//! Every short history, not a sample of them.
//!
//! Property tests throw long random histories at the book. This does the
//! other thing: two accounts, a handful of small amounts, and every
//! sequence of four commands that can be built from them, a little under
//! a hundred and twenty thousand in all. After each command the book is compared
//! with a second, much plainer telling of the same rules, kept below.
//! Most accounting bugs need only a few steps and a small number to show
//! themselves (Jackson's small-scope hypothesis), and within this scope
//! none is left unlooked at.

use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Ledger, PendingState, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);
/// Commands in a history.
const DEPTH: usize = 4;
/// The guarded account: it may not owe more than it was paid.
const CLIENT: usize = 0;
/// The account on the other side of everything, which may.
const WORLD: usize = 1;
/// What the client starts with.
const OPENING: u128 = 2;

#[derive(Clone, Copy)]
enum Kind {
    Posted,
    /// A reservation, with the ticks it lasts; zero for ever.
    Pending(u64),
}

#[derive(Clone, Copy)]
enum How {
    PostAll,
    PostOne,
    Void,
}

#[derive(Clone, Copy)]
enum Step {
    /// One transfer out of `from`.
    Pay {
        from: usize,
        amount: u128,
        kind: Kind,
    },
    /// Settle or release the transfer made `back` transfers ago.
    Resolve { back: usize, how: How },
    /// One out and three out, both or neither.
    PairOfPayments,
    /// A reservation and its own settlement, both or neither.
    ReserveAndSettle,
    /// Time passes.
    Tick,
}

fn steps() -> Vec<Step> {
    let mut all = vec![Step::PairOfPayments, Step::ReserveAndSettle, Step::Tick];
    for from in [CLIENT, WORLD] {
        for amount in [1, 3] {
            for kind in [Kind::Posted, Kind::Pending(0), Kind::Pending(3)] {
                all.push(Step::Pay { from, amount, kind });
            }
        }
    }
    for back in [1, 2] {
        for how in [How::PostAll, How::PostOne, How::Void] {
            all.push(Step::Resolve { back, how });
        }
    }
    all
}

/// The rules again, as plainly as they can be put.
#[derive(Clone, Default)]
struct Plain {
    /// Per account: debits pending, debits posted, credits pending, credits posted.
    totals: [[u128; 4]; 2],
    /// Reservations still open: who pays, how much, and when it lapses.
    open: BTreeMap<u128, (usize, u128, Option<u64>)>,
    /// Where every reservation ever accepted now stands.
    stands: BTreeMap<u128, PendingState>,
    /// Transfers the book should hold.
    accepted: Vec<u128>,
    posts: usize,
    clock: u64,
}

impl Plain {
    fn lapse(&mut self, now: u64) {
        let due: Vec<u128> = self
            .open
            .iter()
            .filter(|(_, (_, _, deadline))| deadline.is_some_and(|at| at <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            self.release(id, PendingState::Expired);
        }
    }

    fn release(&mut self, id: u128, into: PendingState) -> (usize, u128) {
        let (from, amount, _) = self
            .open
            .remove(&id)
            .expect("only open reservations are released");
        self.totals[from][0] -= amount;
        self.totals[1 - from][2] -= amount;
        self.stands.insert(id, into);
        (from, amount)
    }

    /// Whether `from` may part with `amount` more, posted or reserved.
    fn affords(&self, from: usize, amount: u128) -> bool {
        let [reserved, paid, _, received] = self.totals[from];
        from == WORLD || reserved + paid + amount <= received
    }

    fn post(&mut self, from: usize, amount: u128) {
        self.totals[from][1] += amount;
        self.totals[1 - from][3] += amount;
        self.posts += 1;
    }

    /// Applies one transfer and says whether it was taken.
    fn take(&mut self, t: &Transfer, at: u64) -> bool {
        let from = usize::from(t.debit != AccountId(1));
        if let Some(target) = t.pending_id {
            let Some(&(payer, held, _)) = self.open.get(&target.0) else {
                return false;
            };
            if t.flags.post_pending && t.amount > held {
                return false;
            }
            let into = if t.flags.post_pending {
                PendingState::Posted
            } else {
                PendingState::Voided
            };
            self.release(target.0, into);
            if t.flags.post_pending {
                self.post(payer, if t.amount == 0 { held } else { t.amount });
            }
        } else if !self.affords(from, t.amount) {
            return false;
        } else if t.flags.pending {
            self.totals[from][0] += t.amount;
            self.totals[1 - from][2] += t.amount;
            let deadline = (t.timeout > 0).then(|| at + t.timeout);
            self.open.insert(t.id.0, (from, t.amount, deadline));
            self.stands.insert(t.id.0, PendingState::Open);
        } else {
            self.post(from, t.amount);
        }
        self.accepted.push(t.id.0);
        true
    }

    /// Applies a batch that is one chain: all of it or none.
    fn batch(&mut self, now: u64, transfers: &[Transfer]) -> bool {
        self.lapse(now);
        let before = self.clone();
        let all = (0u64..).zip(transfers).all(|(i, t)| self.take(t, now + i));
        if !all {
            *self = before;
        }
        self.clock = now + transfers.len() as u64;
        all
    }
}

/// The transfers a step asks for, given the ids already used.
fn transfers(step: Step, issued: u128, plain: &Plain) -> Vec<Transfer> {
    let account = |index: usize| AccountId(index as u128 + 1);
    let pay = |id: u128, from: usize, amount: u128, kind: Kind| {
        let t = Transfer::new(
            TransferId(id),
            account(from),
            account(1 - from),
            amount,
            EUR,
            20_260_101,
        );
        match kind {
            Kind::Posted => t,
            Kind::Pending(ticks) => t.pending(ticks),
        }
    };
    let settle = |id: u128, target: u128, from: usize, how: How| {
        let mut t = pay(
            id,
            from,
            u128::from(matches!(how, How::PostOne)),
            Kind::Posted,
        );
        t.pending_id = Some(TransferId(target));
        t.flags.post_pending = !matches!(how, How::Void);
        t.flags.void_pending = matches!(how, How::Void);
        t
    };
    let next = issued + 1;
    match step {
        Step::Pay { from, amount, kind } => vec![pay(next, from, amount, kind)],
        Step::Resolve { back, how } => {
            let target = issued + 1 - back as u128;
            // The resolving transfer must name the reservation's own
            // accounts; for anything else it names, the answer is no.
            let from = plain.open.get(&target).map_or(CLIENT, |(from, ..)| *from);
            vec![settle(next, target, from, how)]
        }
        Step::PairOfPayments => vec![
            pay(next, CLIENT, 1, Kind::Posted).linked(),
            pay(next + 1, CLIENT, 3, Kind::Posted),
        ],
        Step::ReserveAndSettle => vec![
            pay(next, CLIENT, 1, Kind::Pending(0)).linked(),
            settle(next + 1, next, CLIENT, How::PostAll),
        ],
        Step::Tick => Vec::new(),
    }
}

/// Holds the book against the plain telling after one more step.
fn compare(book: &Book, plain: &Plain, issued: u128, history: &[usize]) {
    let told = |what: &str| format!("{what} after steps {history:?}");
    assert_eq!(book.check(), Ok(()), "{}", told("the book's own check"));
    assert_eq!(book.clock(), plain.clock, "{}", told("the clock"));
    for (index, totals) in plain.totals.iter().enumerate() {
        let a = book.account(AccountId(index as u128 + 1)).unwrap();
        assert_eq!(
            [
                a.debits_pending,
                a.debits_posted,
                a.credits_pending,
                a.credits_posted
            ],
            *totals,
            "{}",
            told("an account's totals")
        );
    }
    for id in 2..=issued {
        let id = TransferId(id);
        assert_eq!(
            book.transfer(id).is_some(),
            plain.accepted.contains(&id.0),
            "{}",
            told("which transfers were taken")
        );
        assert_eq!(
            book.pending_state(id),
            plain.stands.get(&id.0).copied(),
            "{}",
            told("where a reservation stands")
        );
    }
    assert_eq!(
        book.postings().len(),
        plain.posts,
        "{}",
        told("the postings")
    );
}

fn explore(
    book: &Book,
    plain: &Plain,
    issued: u128,
    history: &mut Vec<usize>,
    all: &[Step],
    seen: &mut u64,
) {
    if history.len() == DEPTH {
        *seen += 1;
        return;
    }
    for (index, step) in all.iter().enumerate() {
        if matches!(step, Step::Resolve { back, .. } if *back as u128 >= issued) {
            continue;
        }
        let (mut book, mut plain) = (book.clone(), plain.clone());
        let asked = transfers(*step, issued, &plain);
        let now = book.clock();
        if asked.is_empty() {
            book.execute(&Command::Expire { now: now + 2 });
            plain.lapse(now + 2);
            plain.clock = now + 2;
        } else {
            let reply = book.execute(&Command::CreateTransfers {
                now,
                transfers: asked.clone(),
            });
            let taken = plain.batch(now, &asked);
            assert_eq!(
                reply.transfer_errors.is_empty(),
                taken,
                "step {index} after {history:?}"
            );
        }
        history.push(index);
        let issued = issued + asked.len() as u128;
        compare(&book, &plain, issued, history);
        explore(&book, &plain, issued, history, all, seen);
        history.pop();
    }
}

#[test]
fn every_history_of_four_commands_agrees_with_the_rules_told_plainly() {
    let mut book = Book::new();
    let accounts = vec![
        Account::new(AccountId(1), CellId(1), EUR, code::CASH).non_negative(),
        Account::new(AccountId(2), CellId(1), EUR, code::CASH),
    ];
    book.execute(&Command::CreateAccounts { now: 1, accounts });
    let opening = Transfer::new(
        TransferId(1),
        AccountId(2),
        AccountId(1),
        OPENING,
        EUR,
        20_260_101,
    );
    let reply = book.execute(&Command::CreateTransfers {
        now: book.clock(),
        transfers: vec![opening],
    });
    assert_eq!(reply.transfer_errors, []);

    let mut plain = Plain {
        clock: book.clock(),
        posts: 1,
        accepted: vec![1],
        ..Plain::default()
    };
    plain.totals[CLIENT][3] = OPENING;
    plain.totals[WORLD][1] = OPENING;

    let mut seen = 0;
    explore(&book, &plain, 1, &mut Vec::new(), &steps(), &mut seen);
    // Twenty-one steps to choose from, fewer while there is nothing yet
    // to resolve.
    assert!(seen > 100_000, "only {seen} histories were walked");
}
