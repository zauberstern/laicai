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
//! * **A journal.** Commands are framed, checksummed and synced before they
//!   are applied, and the book is rebuilt from them after a crash.
//!
//! The shapes follow TigerBeetle's data model; see `model` for why.

mod book;
pub mod journal;
pub mod model;

pub use book::{Book, Command, Posting, Reply, Violation};
pub use journal::{FileStorage, Journal, JournalError, MemStorage, Position, Storage};
pub use model::{
    Account, AccountError, AccountFlags, Ledger, PendingState, Transfer, TransferError,
    TransferFlags, code,
};

/// A book that writes every command to its journal before applying it.
#[derive(Debug)]
pub struct DurableBook<S: Storage> {
    book: Book,
    journal: Journal<S>,
}

impl<S: Storage> DurableBook<S> {
    /// Opens the journal and replays it into a fresh book.
    pub fn open(storage: S) -> Result<(DurableBook<S>, u64), JournalError> {
        let (journal, recovery) = Journal::open(storage)?;
        let mut book = Book::new();
        for command in &recovery.commands {
            book.execute(command);
        }
        Ok((DurableBook { book, journal }, recovery.torn_bytes))
    }

    /// Journals the command, then applies it. If the journal write fails the
    /// book is untouched and the error is returned; the journal is poisoned
    /// and the process should restart.
    pub fn submit(&mut self, command: &Command) -> Result<Reply, JournalError> {
        self.journal.append(command)?;
        Ok(self.book.execute(command))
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

impl DurableBook<FileStorage> {
    /// Opens a journal file on disk.
    pub fn open_file(path: &std::path::Path) -> Result<(Self, u64), JournalError> {
        let storage = FileStorage::open(path).map_err(JournalError::Io)?;
        DurableBook::open(storage)
    }
}
