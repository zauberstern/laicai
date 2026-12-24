//! Answers before the book is back.
//!
//! A restart reads every account and replays what the journal holds beyond
//! the last checkpoint. For one account that is far more than its balance
//! depends on: what the runs last said of it, and the few commands since
//! then that name it. So whoever cannot wait can ask for that much. The rest
//! comes back behind it, on another thread. This is the restart on demand of
//! Graefe, Guy and Sauer, *Instant Recovery with Write-Ahead Logging*
//! (2015), for a book that lives in memory.
//!
//! The answer is worked out by a small book, made of the accounts those
//! commands name and given those commands. It has to be the answer the whole
//! book will give, so where it could be another there is none, and the
//! caller waits:
//!
//! * if a reservation is open or being made or settled, or transfers are
//!   linked, for then a transfer can depend on others that name neither of
//!   its accounts;
//! * if an account on the other side has a limit, which its own balance
//!   decides about;
//! * if an identifier came before;
//! * if any total could overflow.
//!
//! The pages and the frames an answer comes from are checked like all others.
//! The rest of history is not yet, and if it turns out to be damaged the book
//! will not open.

use std::io::ErrorKind;
use std::iter::Peekable;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use laicai_core::{AccountId, TransferId};

use crate::book::{Book, Command, Held};
use crate::journal::skim::{Glimpse, Peek, skim};
use crate::journal::{Mark, Storage};
use crate::model::{Account, Transfer};
use crate::store::checkpoint::{Begin, Checkpoint};
use crate::store::disk::Disk;
use crate::store::run::{self, Direct, Table};
use crate::store::tree::Sweep;
use crate::store::{Sizes, StoreError, find};
use crate::table::shared;
use crate::{DurableBook, DurablePages, PagesError};

/// How long the first question has the machine to itself.
const HEAD_START: Duration = Duration::from_millis(2);

/// How many threads work on an answer. With more, starting them would take
/// longer than they save, and so would asking how many cores there are.
const HANDS: usize = 4;

/// What can be said of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// As the book will have it.
    Account(Account),
    /// The book will have no such account.
    NoAccount,
    /// That cannot be told before the book is back.
    NotYet,
}

/// A [`DurablePages`] or a [`DurableBook`] on its way back.
#[derive(Debug)]
pub struct Starting<B> {
    early: Option<Early>,
    /// Tells the rest to begin.
    go: mpsc::Sender<()>,
    rest: JoinHandle<Result<B, PagesError>>,
}

impl<S: Storage + Send + 'static> Starting<DurablePages<S>> {
    /// Begins to do what [`DurablePages::open`] does. When this returns, only
    /// the checkpoint has been read.
    ///
    /// # Errors
    ///
    /// If that is damaged.
    pub fn pages(storage: S, disk: Arc<dyn Disk>, sizes: Sizes) -> Result<Self, PagesError> {
        let begin = match Checkpoint::read(&*disk)? {
            Begin::At(checkpoint, _) => Some(Pages {
                checkpoint,
                disk: disk.clone(),
            }),
            Begin::Nowhere | Begin::Outdated => None,
        };
        let hands = if sizes.threads { HANDS } else { 1 };
        let early = Early::of(&storage, begin, hands)?;
        let rest = move || DurablePages::open(storage, disk, sizes);
        Ok(Starting::with(early, rest))
    }
}

impl<S: Storage + Send + 'static> Starting<DurableBook<S>> {
    /// Begins to do what [`DurableBook::open`] does. An answer before that is
    /// done takes a look at the whole journal.
    ///
    /// # Errors
    ///
    /// If the storage cannot be read.
    pub fn journal(storage: S) -> Result<Self, PagesError> {
        let early = Early::of(&storage, None, HANDS)?;
        let rest = move || Ok(DurableBook::open(storage)?.0);
        Ok(Starting::with(early, rest))
    }
}

impl<B: Send + 'static> Starting<B> {
    fn with(
        early: Option<Early>,
        rest: impl FnOnce() -> Result<B, PagesError> + Send + 'static,
    ) -> Starting<B> {
        // Nobody should have to wait for the first answer because all the
        // cores and the memory are busy with the rest.
        let (go, wait) = mpsc::channel();
        let rest = std::thread::spawn(move || {
            let _ = wait.recv_timeout(HEAD_START);
            rest()
        });
        Starting { early, go, rest }
    }

    /// What can be said of an account now.
    ///
    /// # Errors
    ///
    /// If a page the answer depends on is damaged.
    pub fn account(&self, id: AccountId) -> Result<Answer, StoreError> {
        let account = self
            .early
            .as_ref()
            .map_or(Ok(Answer::NotYet), |early| early.account(id));
        // The rest may be so far that it has cut the journal off where it
        // ends, or has put runs together and removed them.
        let account = match account {
            Err(StoreError::Io(e))
                if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::UnexpectedEof) =>
            {
                Ok(Answer::NotYet)
            }
            account => account,
        };
        // It may be past waiting for that.
        let _ = self.go.send(());
        account
    }

    /// Whether the book is back, and [`Starting::wait`] would not wait.
    pub fn is_back(&self) -> bool {
        self.rest.is_finished()
    }

    /// Waits for the book.
    ///
    /// # Errors
    ///
    /// As [`DurablePages::open`] or [`DurableBook::open`].
    pub fn wait(self) -> Result<B, PagesError> {
        drop(self.go);
        self.rest.join().map_err(|_| StoreError::Poisoned)?
    }
}

/// What the last checkpoint kept.
struct Pages {
    checkpoint: Box<Checkpoint>,
    disk: Arc<dyn Disk>,
}

/// What there is to answer from.
struct Early {
    begin: Option<Pages>,
    /// Has what was done since then.
    journal: Box<dyn Peek>,
    hands: usize,
}

impl std::fmt::Debug for Early {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Early").finish_non_exhaustive()
    }
}

/// What one stretch of the journal has to do with an account.
#[derive(Default)]
struct Seen {
    /// The time of its first command, and the earliest that the command after
    /// its last can have.
    clock: Option<(u64, u64)>,
    /// The first and the last identifier.
    ids: Option<(TransferId, TransferId)>,
    /// Whether one was not greater than the one before it.
    unordered: bool,
    /// No less than all its transfers together move.
    moved: u128,
    /// The transfers that name the account, and when they are carried out.
    transfers: Vec<(u64, Transfer)>,
    /// The commands that open accounts.
    openings: Vec<Glimpse>,
}

impl Seen {
    /// `None` if others can depend on what the command does, or if it was
    /// made earlier than the one before.
    fn look(&mut self, command: Glimpse, id: AccountId) -> Option<()> {
        let now = command.now();
        let (begins, clock) = self.clock.unwrap_or((now, now));
        if now < clock {
            return None;
        }
        // Each row takes a tick.
        self.clock = Some((begins, now.checked_add(command.rows() as u64)?));
        let (some, moved) = command.naming(id)?;
        self.moved = self.moved.saturating_add(moved);
        let some = some.into_iter().map(|(at, t)| (now + at as u64, t));
        self.transfers.extend(some);
        command.identifiers(|id| {
            self.unordered |= self.ids.is_some_and(|(_, before)| id <= before);
            self.ids = Some((self.ids.map_or(id, |(first, _)| first), id));
        });
        if command.opens() {
            self.openings.push(command);
        }
        Some(())
    }

    /// Adds what the stretch after this one has.
    fn then(mut self, next: Seen) -> Option<Seen> {
        self.clock = match (self.clock, next.clock) {
            (Some((_, clock)), Some((now, _))) if now < clock => return None,
            (Some((begins, _)), Some((_, clock))) => Some((begins, clock)),
            (one, other) => one.or(other),
        };
        self.unordered |= next.unordered;
        if let Some((first, last)) = next.ids {
            self.unordered |= self.ids.is_some_and(|(_, before)| first <= before);
            self.ids = Some((self.ids.map_or(first, |(first, _)| first), last));
        }
        self.moved = self.moved.saturating_add(next.moved);
        self.transfers.extend(next.transfers);
        self.openings.extend(next.openings);
        Some(self)
    }
}

impl Early {
    /// `None` if the storage cannot be looked at twice at a time.
    fn of(
        storage: &impl Storage,
        begin: Option<Pages>,
        hands: usize,
    ) -> Result<Option<Early>, StoreError> {
        let journal = storage.peek().map_err(StoreError::Io)?;
        Ok(journal.map(|journal| Early {
            begin,
            journal,
            hands,
        }))
    }

    fn account(&self, id: AccountId) -> Result<Answer, StoreError> {
        let begin = self.begin.as_ref().map(|begin| &*begin.checkpoint);
        if begin.is_some_and(|b| !b.open.is_empty()) {
            return Ok(Answer::NotYet);
        }
        let (clock, most) = begin.map_or((0, 0), |b| (b.clock, b.most));
        let look = |seen: &mut Seen, command: Glimpse| seen.look(command, id);
        let Some(seen) = self.skim(look)?.and_then(|seen| {
            let begins = Seen {
                clock: Some((clock, clock)),
                ..Seen::default()
            };
            seen.into_iter().try_fold(begins, Seen::then)
        }) else {
            return Ok(Answer::NotYet);
        };
        if most.saturating_add(seen.moved) > i128::MAX.unsigned_abs() || self.came_before(&seen)? {
            return Ok(Answer::NotYet);
        }
        let taken = seen.transfers;
        let mut others: Vec<AccountId> = taken
            .iter()
            .map(|(_, t)| if t.debit == id { t.credit } else { t.debit })
            .filter(|other| *other != id)
            .collect();
        others.sort_unstable();
        others.dedup();
        let mut held = Vec::new();
        if let Some(begin) = &self.begin {
            held = begin.exist(&others, self.hands)?;
            held.extend(begin.read(id)?);
        }
        held.sort_unstable_by_key(|a| a.id);
        let mut wanted = others;
        wanted.push(id);
        wanted.sort_unstable();
        let held = [held.into_iter().map(Held::from).collect()];
        let mut book = Book::restored(&held, Vec::new(), clock, 0, 1);
        let mut taken = taken.into_iter().peekable();
        // Many thousands of accounts take more than one thread.
        let rows: usize = seen.openings.iter().map(Glimpse::rows).sum();
        let hands = self.hands.min(rows >> 14).max(1);
        let opened = shared(seen.openings, hands, |command| command.opening(&wanted));
        let Some(opened) = opened.into_iter().collect::<Option<Vec<_>>>() else {
            return Ok(Answer::NotYet);
        };
        for (now, account) in opened.into_iter().flatten() {
            let accounts = vec![account];
            carry_out(&mut book, &mut taken, now);
            book.execute(&Command::CreateAccounts { now, accounts });
        }
        carry_out(&mut book, &mut taken, u64::MAX);
        let is_limited = |a: &Account| {
            a.id != id
                && (a.flags.debits_must_not_exceed_credits
                    || a.flags.credits_must_not_exceed_debits)
        };
        if book.accounts().any(is_limited) {
            return Ok(Answer::NotYet);
        }
        Ok(book.account(id).map_or(Answer::NoAccount, |account| {
            // Where in history its movements are, nobody knows yet.
            Answer::Account(Account {
                latest: 0,
                ..account.clone()
            })
        }))
    }

    /// See [`skim`].
    fn skim<T: Default + Send>(
        &self,
        keep: impl Fn(&mut T, Glimpse) -> Option<()> + Sync,
    ) -> Result<Option<Vec<T>>, StoreError> {
        let begin = self.begin.as_ref();
        let from = begin.map_or(Mark::START, |begin| begin.checkpoint.mark);
        Ok(skim(&*self.journal, from, self.hands, keep)?)
    }

    /// Whether any of the transfers has an identifier that was there before
    /// it.
    fn came_before(&self, seen: &Seen) -> Result<bool, StoreError> {
        let mut ids: Vec<TransferId> = seen.transfers.iter().map(|(_, t)| t.id).collect();
        ids.sort_unstable();
        if seen.unordered {
            let count = |found: &mut usize, command: Glimpse| {
                command.identifiers(|id| *found += usize::from(ids.binary_search(&id).is_ok()));
                Some(())
            };
            // Each is found once, and that is where it is.
            let found = self.skim(count)?;
            if found.is_none_or(|found| found.iter().sum::<usize>() != ids.len()) {
                return Ok(true);
            }
        }
        let begin = self.begin.as_ref();
        begin.map_or(Ok(false), |begin| begin.have_any(ids))
    }
}

impl Pages {
    fn of(&self, run: u64) -> Direct<'_> {
        Direct {
            disk: &*self.disk,
            run,
        }
    }

    /// Whether a transfer with one of these identifiers is settled.
    fn have_any(&self, ids: Vec<TransferId>) -> Result<bool, StoreError> {
        let runs = self.checkpoint.history[0].iter().flatten();
        Ok(!find(runs, ids, |run| self.of(run))?.is_empty())
    }

    /// An account as it was at the checkpoint.
    fn read(&self, id: AccountId) -> Result<Option<Account>, StoreError> {
        for run in self.checkpoint.accounts.iter().rev() {
            let mut cursor = Table::Accounts.cursor(run, Sweep::Some);
            cursor.at_most(&[id.0], &self.of(run.id))?;
            if let Some(row) = cursor.row()
                && row[0] == id.0
            {
                return Ok(Some(run::account(row)));
            }
        }
        Ok(None)
    }

    /// Those of these accounts that there were at the checkpoint, as they
    /// were at some time. What cannot change of an account is the same in
    /// every run, and most of them are in the oldest.
    fn exist(&self, ids: &[AccountId], hands: usize) -> Result<Vec<Account>, StoreError> {
        let of = |ids: &[AccountId]| {
            let mut found = Vec::with_capacity(ids.len());
            let mut left = ids.to_vec();
            for run in &self.checkpoint.accounts {
                let pages = self.of(run.id);
                let mut cursor = Table::Accounts.cursor(run, Sweep::Some);
                let mut missing = Vec::new();
                for id in left {
                    cursor.at_most(&[id.0], &pages)?;
                    match cursor.row() {
                        Some(row) if row[0] == id.0 => found.push(run::account(row)),
                        _ => missing.push(id),
                    }
                }
                left = missing;
            }
            Ok(found)
        };
        // A thread takes longer to start than to find a few.
        let hands = hands.min(ids.len() / 32).max(1);
        let shares = ids.chunks(ids.len().div_ceil(hands).max(1));
        let found: Result<Vec<_>, StoreError> =
            shared(shares.collect(), hands, of).into_iter().collect();
        Ok(found?.concat())
    }
}

/// Gives the book the transfers up to a time.
fn carry_out(
    book: &mut Book,
    transfers: &mut Peekable<impl Iterator<Item = (u64, Transfer)>>,
    until: u64,
) {
    let Some((now, _)) = transfers.peek().filter(|(now, _)| *now < until) else {
        return;
    };
    // None of them looks at the time, and together they take less of it.
    let now = *now;
    let due = std::iter::from_fn(|| transfers.next_if(|(now, _)| *now < until));
    let transfers = due.map(|(_, t)| t).collect();
    book.execute(&Command::CreateTransfers { now, transfers });
}
