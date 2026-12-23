//! Coming back up from what is on the disk.
//!
//! A deployment keeps two files: the journal the book is rebuilt from, and
//! the signed log of what was said and decided. A flush writes the journal,
//! syncs it, writes the log, syncs that, and only then lets answers go. The
//! last thing in the log's part is the journal's position, signed like
//! everything else there ([`Gateway::vouch`]).
//!
//! So the log is the commit record for both. What the journal holds beyond
//! the last position in the log was never acknowledged: it is one flush, cut
//! short, and it is dropped, because keeping it could leave a booking in
//! the book whose approval is on no record. A journal that falls short of
//! that position has lost something that *was* acknowledged, and nothing
//! starts. Two files that are not of one history do not start either.

use laicai_book::{Command, Journal, JournalError, Position, Storage};
use laicai_seal::archive::{self, AuditError};

use crate::Gateway;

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
}

/// Why the books and the log cannot be carried on.
#[derive(Debug, PartialEq, Eq)]
pub enum RestartError {
    /// The archive is not a log this notary can continue.
    Log(AuditError),
    /// The journal does not open, or is not the one the log vouches for.
    Journal(String),
    /// The journal begins with another office's opening commands.
    OtherBooks,
    /// The log vouches for a journal, and none was given.
    JournalMissing {
        /// How many commands it held.
        commands: u64,
    },
}

impl core::fmt::Display for RestartError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RestartError::Log(e) => write!(f, "not a log this notary can continue: {e:?}"),
            RestartError::Journal(e) => f.write_str(e),
            RestartError::OtherBooks => f.write_str("this journal belongs to different books"),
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

/// Brings a fresh `gateway` up to what an archive and a journal record, and
/// holds the two to each other. `setup` is the office's opening commands,
/// which the gateway's book already has: a new journal receives them, an
/// existing one must begin with them.
///
/// `adopt` takes the journal as it is, whatever the log says about it, and
/// puts that on the record. It is for an operator who has restored a file
/// from a copy and knows it.
///
/// What this adds to the log is in [`Gateway::take_archive`], to be written
/// before anything is served.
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
    adopt: bool,
) -> Result<Resumed<S>, RestartError> {
    let bytes = archive.unwrap_or_default();
    let archive_len = archive::recover(bytes, &gateway.notary()).map_err(RestartError::Log)?;
    let entries = gateway
        .resume_log(&bytes[..archive_len])
        .map_err(RestartError::Log)?;
    let vouched = gateway.vouched();
    let mut resumed = Resumed {
        journal: None,
        archive_len,
        entries,
        dropped: 0,
    };
    let Some(storage) = journal else {
        return vouched.map_or(Ok(resumed), |position| {
            Err(RestartError::JournalMissing {
                commands: position.commands,
            })
        });
    };
    let (mut journal, found) = if archive.is_some() && !adopt {
        Journal::open_vouched(storage, vouched.unwrap_or(Position::START))?
    } else {
        Journal::open(storage)?
    };
    if found.commands.is_empty() {
        journal.append_all(setup)?;
    } else if !found.commands.starts_with(setup) {
        return Err(RestartError::OtherBooks);
    }
    for command in found.commands.into_iter().skip(setup.len()) {
        gateway.execute(command);
    }
    gateway.drain_commands();
    resumed.dropped = found.unvouched.len();
    if archive.is_some() {
        gateway.keep(journal.position(), resumed.dropped, adopt);
    }
    resumed.journal = Some(journal);
    Ok(resumed)
}
