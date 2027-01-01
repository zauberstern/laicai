//! Coming back up from the journal and the signed log.
//!
//! A flush syncs the journal, then the log, and only then lets answers go.
//! The last thing it puts in the log is the journal's position
//! ([`Gateway::vouch`]), so the log is the commit record for both. What the
//! journal holds beyond that is one flush that was cut short and never
//! acknowledged. It is dropped: a booking could otherwise stand without its
//! approval. If there is more than one flush, if the journal falls short of
//! the position, or if the two files are not of one history, nothing starts.

use std::sync::Arc;

use laicai_book::store::disk::Disk;
use laicai_book::store::{Sizes, StoreError};
use laicai_book::{Command, Journal, JournalError, Mark, PagedBook, Position, Storage};
use laicai_seal::archive;

use crate::Gateway;
use crate::gateway::NotResumed;

/// Where settled history is kept, if not in memory.
#[derive(Clone)]
pub struct History {
    /// The directory.
    pub disk: Arc<dyn Disk>,
    /// How large its parts are.
    pub sizes: Sizes,
}

/// What a restart found.
#[derive(Debug)]
pub struct Resumed<S: Storage> {
    /// The journal, open for appending, if there is one.
    pub journal: Option<Journal<S>>,
    /// How much of the archive is kept. The caller cuts the file back to
    /// this before writing to it.
    pub archive_len: usize,
    /// Entries in the log carried on.
    pub entries: u64,
    /// Commands dropped from the end of the journal because the log does
    /// not vouch for them.
    pub dropped: usize,
    /// Where in the journal the history left off. What comes before was not
    /// read, and so not checked.
    pub begun: Mark,
    /// Why there was history that did not count, if there was. It was built
    /// again from the journal.
    pub rebuilt: Option<Rebuilt>,
}

/// Why history was built again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rebuilt {
    /// The log does not name it, or the journal was adopted.
    Unnamed,
    /// An earlier laicai wrote it, in another format.
    Outdated,
}

impl core::fmt::Display for Rebuilt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Rebuilt::Unnamed => "the log does not name this history",
            Rebuilt::Outdated => "an earlier version wrote this history in another format",
        })
    }
}

/// Why the books and the log cannot be carried on.
#[derive(Debug, PartialEq, Eq)]
pub enum RestartError {
    /// The archive is not a log this notary can continue.
    Log(NotResumed),
    /// The journal does not open, or is not the one the log vouches for.
    Journal(String),
    /// What funds have filed does not fit the office file.
    Filings(String),
    /// The history does not open.
    History(String),
    /// The journal and the office tell different stories about a client.
    OtherBooks(String),
    /// The log vouches for a journal, and none was given.
    JournalMissing {
        /// How many commands it held.
        commands: u64,
    },
}

impl core::fmt::Display for RestartError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RestartError::Log(e) => write!(f, "not a log this notary can continue: {e}"),
            RestartError::Journal(e)
            | RestartError::Filings(e)
            | RestartError::History(e)
            | RestartError::OtherBooks(e) => f.write_str(e),
            RestartError::JournalMissing { commands } => write!(
                f,
                "the log vouches for a journal of {commands} commands, and none was given"
            ),
        }
    }
}

impl std::error::Error for RestartError {}

impl From<JournalError> for RestartError {
    fn from(e: JournalError) -> Self {
        RestartError::Journal(e.to_string())
    }
}

impl From<StoreError> for RestartError {
    fn from(e: StoreError) -> Self {
        RestartError::History(e.to_string())
    }
}

/// Brings a fresh `gateway` up to what an archive and a journal record, and
/// holds the two to each other. `setup` is the office's opening commands; the
/// journal receives whatever it lacks of them. What this adds to the log is
/// in [`Gateway::take_archive`], to be written before anything is served.
///
/// `adopt` takes the journal as it is, whatever the log says, and records
/// that: for an operator who has restored a copy and knows it.
///
/// `history` is where settled history is kept. A restart begins at its last
/// checkpoint, if the log names it and the journal is not adopted; otherwise
/// history is built again from the journal.
///
/// # Errors
///
/// See [`RestartError`]. The storage may by then have lost a tail nobody was
/// told about, and nothing else.
pub fn restart<S: Storage>(
    gateway: &mut Gateway,
    setup: &[Command],
    archive: Option<&[u8]>,
    journal: Option<S>,
    history: Option<History>,
    adopt: bool,
) -> Result<Resumed<S>, RestartError> {
    let bytes = archive.unwrap_or_default();
    let archive_len =
        archive::recover(bytes, &gateway.notary()).map_err(|e| RestartError::Log(e.into()))?;
    let entries = gateway
        .resume_log(&bytes[..archive_len])
        .map_err(RestartError::Log)?;
    if let Some(why) = gateway.unfit() {
        return Err(RestartError::Filings(why.to_owned()));
    }
    let vouched = gateway.vouched();
    let mut resumed = Resumed {
        journal: None,
        archive_len,
        entries,
        dropped: 0,
        begun: Mark::START,
        rebuilt: None,
    };
    let Some(storage) = journal else {
        return vouched.map_or(Ok(resumed), |position| {
            Err(RestartError::JournalMissing {
                commands: position.commands,
            })
        });
    };
    let held_to = (archive.is_some() && !adopt).then(|| vouched.unwrap_or(Position::START));
    let mut from = Mark::START;
    let mut books = PagedBook::default();
    if let Some(History { disk, sizes }) = history {
        let mut opened = PagedBook::open(disk.clone(), sizes)?;
        let named = archive.is_none() || gateway.names(opened.checkpoint);
        if opened.checkpoint.is_some() && (adopt || !named) {
            drop(opened);
            PagedBook::clear(&*disk)?;
            opened = PagedBook::open(disk, sizes)?;
            resumed.rebuilt = Some(Rebuilt::Unnamed);
        } else if opened.outdated {
            resumed.rebuilt = Some(Rebuilt::Outdated);
        }
        (books, from) = (opened.book, opened.mark);
        resumed.begun = from;
    }
    // The office brought a book of its own. The journal is the book.
    gateway.take_books(books);
    let (mut journal, found) = Journal::open_from(storage, from, held_to)?;
    let mut commands = found.commands.into_iter();
    let mut done = from.position.commands;
    for end in found.ends {
        let some = end.position.commands.saturating_sub(done);
        for command in commands
            .by_ref()
            .take(usize::try_from(some).unwrap_or(usize::MAX))
        {
            gateway.execute(command)?;
        }
        done = end.position.commands;
        gateway.drain_commands();
        // Nobody has been told anything yet, so these can count at once.
        // The log names the last of them before anything is served.
        settle(gateway, end)?;
    }
    let lacking = gateway.open_office(setup).map_err(|why| {
        RestartError::OtherBooks(if from == Mark::START {
            why
        } else {
            format!("{why} (or the history is of other books: move its directory away)")
        })
    })?;
    if !lacking.is_empty() {
        journal.append_all(&lacking)?;
        settle(gateway, journal.mark())?;
    }
    resumed.dropped = found.unvouched.len();
    if archive.is_some() {
        gateway.keep(journal.position(), resumed.dropped, adopt);
    }
    resumed.journal = Some(journal);
    Ok(resumed)
}

fn settle(gateway: &mut Gateway, mark: Mark) -> Result<(), StoreError> {
    gateway.books_mut().settle(mark)?;
    gateway.books_mut().publish()
}
