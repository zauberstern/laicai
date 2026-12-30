//! The book: laicai's double-entry ledger.
//!
//! Accounts carry four running totals (pending and posted, debit and credit)
//! and every transfer moves one amount from one account to another on the
//! same ledger, inside one cell. On top of that small core sit the four
//! mechanisms the rest of laicai leans on:
//!
//! * **Two-phase transfers.** A transfer can reserve value (`pending`) and be
//!   settled (`post_pending`) or released (`void_pending`) later, or lapse on
//!   its own after a timeout. An AI-proposed booking lives here, fully
//!   checked against balance constraints, until a human posts it.
//! * **Linked chains.** Consecutive transfers flagged `linked` succeed or
//!   fail together, so a dividend with its withholding-tax and FX legs is
//!   never half booked.
//! * **Two clocks.** Every posting records when it happened (effective
//!   date) and when the book learned of it (timestamp), so restatements are
//!   new facts rather than edits, and past reports can be reproduced.
//! * **A journal.** Commands are framed, checksummed and synced before
//!   anybody is told what they did, and the book is rebuilt from them after a crash.
//!
//! The shapes follow TigerBeetle's data model; see `model` for why.

mod book;
mod early;
mod hands;
pub mod journal;
pub mod model;
mod packed;
mod paged;
mod planes;
pub mod store;
mod stretch;
mod table;

pub use book::{Book, Command, Posting, Reply, Violation};
pub use early::{Answer, Starting};
pub use journal::{FileStorage, Journal, JournalError, Mark, MemStorage, Position, Storage};
pub use model::{
    Account, AccountError, AccountFlags, Ledger, PendingState, Transfer, TransferError,
    TransferFlags, code,
};
pub use paged::{Opened, PagedBook};

/// A book with a journal: every command is durable before it is applied, or
/// with [`DurableBook::submit_ahead`] before anybody may be told of it.
#[derive(Debug)]
pub struct DurableBook<S: Storage> {
    book: Book,
    journal: Journal<S>,
    /// Commands applied to the book and not yet in the journal.
    ahead: Vec<Command>,
}

impl<S: Storage> DurableBook<S> {
    /// Opens the journal and replays it into a fresh book.
    pub fn open(storage: S) -> Result<(DurableBook<S>, u64), JournalError> {
        let (journal, recovery) = Journal::open(storage)?;
        let mut book = Book::new();
        for command in &recovery.commands {
            book.execute(command);
        }
        let ahead = Vec::new();
        Ok((
            DurableBook {
                book,
                journal,
                ahead,
            },
            recovery.torn_bytes,
        ))
    }

    /// Journals the command, then applies it. If the journal write fails the
    /// book is untouched and the error is returned; the journal is poisoned
    /// and the process should restart.
    ///
    /// What was [submitted ahead](Self::submit_ahead) is made durable first.
    pub fn submit(&mut self, command: &Command) -> Result<Reply, JournalError> {
        self.catch_up()?;
        self.journal.append(command)?;
        Ok(self.book.execute(command))
    }

    /// Applies the command and leaves the journal for
    /// [`catch_up`](Self::catch_up), so that many commands share one write
    /// and one sync.
    ///
    /// Until then the book is ahead of the disk. Nobody may be told the
    /// reply, nor anything read from the book.
    pub fn submit_ahead(&mut self, command: &Command) -> Reply {
        self.ahead.push(command.clone());
        self.book.execute(command)
    }

    /// How many commands the book is ahead of its journal.
    pub fn ahead(&self) -> usize {
        self.ahead.len()
    }

    /// Makes durable whatever the book is ahead by, as one batch: after a
    /// crash all of it is found or none.
    ///
    /// # Errors
    ///
    /// The book then holds what the disk may not, and the process should
    /// restart. Nothing further is taken: either writing failed, which
    /// poisons the journal, or one of the commands is longer than a journal
    /// takes, and it stays in the way of all that came with it.
    pub fn catch_up(&mut self) -> Result<(), JournalError> {
        self.journal.append_all(&self.ahead)?;
        self.ahead.clear();
        Ok(())
    }

    /// The book, for reading.
    pub fn book(&self) -> &Book {
        &self.book
    }

    /// The journal, for fault injection in tests and simulation.
    pub fn journal_mut(&mut self) -> &mut Journal<S> {
        &mut self.journal
    }
}

/// A [`PagedBook`] and its journal: every command is on the disk before it is
/// applied, and a restart reads the journal from the last checkpoint on.
#[derive(Debug)]
pub struct DurablePages<S: Storage> {
    book: PagedBook,
    journal: Journal<S>,
    failed: Option<store::StoreError>,
}

impl<S: Storage> DurablePages<S> {
    /// Opens the history in `disk` and replays what the journal holds
    /// beyond it.
    pub fn open(
        storage: S,
        disk: std::sync::Arc<dyn store::disk::Disk>,
        sizes: store::Sizes,
    ) -> Result<DurablePages<S>, PagesError> {
        let Opened { mut book, mark, .. } = PagedBook::open(disk, sizes)?;
        let (journal, found) = Journal::open_from(storage, mark, None)?;
        let mut commands = found.commands.iter();
        let mut done = mark.position.commands;
        for end in found.ends {
            while done < end.position.commands
                && let Some(command) = commands.next()
            {
                book.execute(command)?;
                done += 1;
            }
            book.settle(end)?;
            book.publish()?;
        }
        Ok(DurablePages {
            book,
            journal,
            failed: None,
        })
    }

    /// Journals the command, then applies it. After an error the book is as
    /// it was; if writing was what failed, nothing further is accepted and
    /// the process should restart.
    pub fn submit(&mut self, command: &Command) -> Result<Reply, PagesError> {
        if let Some(e) = self.failed.take() {
            self.failed = Some(store::StoreError::Poisoned);
            return Err(e.into());
        }
        let known = self.book.look_up(command)?;
        self.journal.append(command)?;
        let reply = self.book.apply(command, known);
        // The command is durable and applied, whatever happens to pages
        // now. If they fail, the next command is refused and not this one.
        let settled = self.book.settle(self.journal.mark());
        self.failed = settled.and_then(|()| self.book.publish()).err();
        Ok(reply)
    }

    /// The book, for reading.
    pub fn book(&self) -> &PagedBook {
        &self.book
    }
}

/// Why a [`DurablePages`] could not go on.
#[derive(Debug)]
pub enum PagesError {
    /// The journal.
    Journal(JournalError),
    /// The history on the disk.
    Store(store::StoreError),
}

impl std::fmt::Display for PagesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PagesError::Journal(e) => e.fmt(f),
            PagesError::Store(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PagesError {}

impl From<JournalError> for PagesError {
    fn from(e: JournalError) -> Self {
        PagesError::Journal(e)
    }
}

impl From<store::StoreError> for PagesError {
    fn from(e: store::StoreError) -> Self {
        PagesError::Store(e)
    }
}

impl DurableBook<FileStorage> {
    /// Opens a journal file on disk.
    pub fn open_file(path: &std::path::Path) -> Result<(Self, u64), JournalError> {
        let storage = FileStorage::open(path).map_err(JournalError::Io)?;
        DurableBook::open(storage)
    }
}
