//! The write-ahead journal: every command is on the disk before anybody is
//! told what it did, and replaying them rebuilds the book.
//!
//! **A crash leaves gaps; anything else is damage.** A batch cut short, or
//! with sectors still zero, was never acknowledged and is dropped. A frame
//! that is all there and fails its checksum may have been acknowledged, so
//! the journal refuses to open, also if it is the last (Alagappan et al.,
//! *Protocol-Aware Recovery*, FAST 2018).
//!
//! **A lost end looks like a crash.** Whoever acknowledges commands keeps the
//! [`Position`] elsewhere, and [`Journal::open_vouched`] holds the file to
//! it. `laicai serve` keeps it in the signed log.
//!
//! **A failed `fsync` is not retried**, since Linux may already have marked
//! the pages clean. The journal takes nothing more and the process restarts
//! from what is on the disk (Rebello et al., ATC 2020).
//!
//! **Space ahead.** A sync that records a new file size costs twice one that
//! does not, so [`FileStorage`] writes zeros ahead for later batches.
//!
//! ```text
//! magic "LCJ4" | length u32 | left u32 | nth u32 | before [32] | sum [32] | payload [length] | end 0xA5
//!
//! after = BLAKE3(before ‖ payload), and is the next frame's `before`
//! sum   = BLAKE3(length ‖ left ‖ nth ‖ before ‖ after)
//! ```
//!
//! Numbers are little-endian. `left` and `nth` count the frames of the batch
//! after and before this one. The last byte is never zero, so a frame whose
//! last sector is missing does not pass for a damaged one. Formats 1 and 2
//! are still read, and carried on in this one; there was no 3, one flipped
//! bit from either.

use std::io;

use laicai_core::share::{cores, shared};
use laicai_core::{Digest, Domain};

use crate::book::Command;

pub(crate) mod skim;

mod codec;
mod frame;
mod storage;

pub(crate) use codec::{R, W};
pub use codec::{decode, encode, encode_plainly};
pub use frame::MAX_FRAME;
use frame::{Frame, HEADER, MAGIC, frame_at, is_torn, length_at, used, write_frame};
pub(crate) use storage::sync_dir;
pub use storage::{FileStorage, MemStorage, Storage, claim, open_appendable};

/// Zeros written ahead of small batches.
const AHEAD: usize = 1 << 20;
/// A batch larger than this gains less from them than they cost.
const SMALL: usize = 64 << 10;

/// Why the journal could not be read or written.
#[derive(Debug)]
pub enum JournalError {
    /// The operating system said no.
    Io(io::Error),
    /// A frame is damaged or out of place. It was written whole and is not
    /// what was written now, so acknowledged history has been lost.
    /// Recovery needs a replica or a backup; truncating would hide the loss.
    Corrupt {
        /// Byte offset of the damaged frame.
        offset: u64,
    },
    /// The journal ends before a command it is known to have held.
    Lost {
        /// Commands somebody vouched for.
        vouched: u64,
        /// Commands found.
        found: u64,
    },
    /// The journal holds as many commands as were vouched for, or more, but
    /// they are not the same ones.
    Rewritten {
        /// Commands somebody vouched for.
        vouched: u64,
    },
    /// The journal goes on for longer after the last command vouched for
    /// than one crash can explain.
    Unvouched {
        /// Commands somebody vouched for.
        vouched: u64,
        /// Commands found.
        found: u64,
    },
    /// A frame passed its checksum but does not decode: written by a newer
    /// or buggy version.
    Undecodable {
        /// Byte offset of the frame.
        offset: u64,
    },
    /// An earlier sync failed; the journal accepts nothing further.
    Poisoned,
    /// A command encodes to more than [`MAX_FRAME`] bytes.
    TooLarge,
    /// A command of rows with nothing in them, not even identifiers. The
    /// book would refuse every one, and on the disk the zeros would look
    /// like what a crash leaves.
    Blank,
}

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JournalError::Io(e) => write!(f, "journal i/o: {e}"),
            JournalError::Corrupt { offset } => write!(
                f,
                "journal damaged at byte {offset}: what was written there was whole and has \
                 changed; restore a copy"
            ),
            JournalError::Lost { vouched, found } => write!(
                f,
                "journal holds {found} commands and is known to have held {vouched}"
            ),
            JournalError::Rewritten { vouched } => write!(
                f,
                "the first {vouched} commands in the journal are not the ones vouched for"
            ),
            JournalError::Unvouched { vouched, found } => write!(
                f,
                "journal holds {found} commands of which only {vouched} are vouched for, more \
                 than one crash leaves behind"
            ),
            JournalError::Undecodable { offset } => write!(f, "undecodable frame at byte {offset}"),
            JournalError::Poisoned => f.write_str("journal poisoned by an earlier sync failure"),
            JournalError::TooLarge => f.write_str("command too large for one frame"),
            JournalError::Blank => f.write_str("a command of rows without identifiers"),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<io::Error> for JournalError {
    fn from(e: io::Error) -> Self {
        JournalError::Io(e)
    }
}

/// How far a journal has got: how many commands, and a digest that depends
/// on every one of them and their order. Two journals at the same position
/// hold the same history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// Commands so far.
    pub commands: u64,
    /// The running digest over them.
    pub chain: Digest,
}

impl Position {
    /// Before the first command.
    pub const START: Position = Position {
        commands: 0,
        chain: Digest([0; 32]),
    };

    /// The position once `command` has been added.
    #[must_use]
    pub fn then(self, command: &Command) -> Position {
        self.after(&encode(command))
    }

    fn after(self, payload: &[u8]) -> Position {
        Position {
            commands: self.commands + 1,
            chain: Domain::JournalChain.hash_parts(&[&self.chain.0, payload]),
        }
    }
}

/// A place in a journal from which it can be read on, without what comes
/// before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The position there.
    pub position: Position,
    /// Bytes before it.
    pub offset: u64,
}

impl Mark {
    /// The beginning.
    pub const START: Mark = Mark {
        position: Position::START,
        offset: 0,
    };
}

/// What recovery found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Commands found intact, in order.
    pub commands: Vec<Command>,
    /// The end of every batch of them.
    pub ends: Vec<Mark>,
    /// Bytes of torn tail that were dropped, not counting zeros at the end:
    /// those were never written to.
    pub torn_bytes: u64,
    /// Commands found whole after the last one vouched for, and dropped:
    /// the machine died after writing them and before anyone was told.
    pub unvouched: Vec<Command>,
}

/// The journal: frames commands onto a [`Storage`].
#[derive(Debug)]
pub struct Journal<S: Storage> {
    storage: S,
    position: Position,
    /// Bytes in the storage.
    offset: u64,
    poisoned: bool,
    /// Room to put the next frames together in.
    frames: Vec<u8>,
}

impl<S: Storage> Journal<S> {
    /// Opens a journal, recovering whatever it holds.
    ///
    /// # Errors
    ///
    /// Anything but a crash: see the module's documentation.
    pub fn open(storage: S) -> Result<(Journal<S>, Recovery), JournalError> {
        Journal::open_from(storage, Mark::START, None)
    }

    /// Opens a journal and holds it to a position kept elsewhere, noted after
    /// the journal was synced and before anything in it was acknowledged. One
    /// batch past it is dropped: the machine died between the two writes.
    ///
    /// # Errors
    ///
    /// What [`Journal::open`] refuses, and a journal that has lost commands,
    /// holds others, or goes on for more than one batch. The storage is then
    /// untouched.
    pub fn open_vouched(
        storage: S,
        vouched: Position,
    ) -> Result<(Journal<S>, Recovery), JournalError> {
        Journal::open_from(storage, Mark::START, Some(vouched))
    }

    /// Opens a journal and reads it from `from` on. Of what comes before,
    /// only its digest is checked, by the first command after it.
    ///
    /// # Errors
    ///
    /// As [`Journal::open`] or [`Journal::open_vouched`], and if the journal
    /// does not reach `from`.
    pub fn open_from(
        mut storage: S,
        from: Mark,
        vouched: Option<Position>,
    ) -> Result<(Journal<S>, Recovery), JournalError> {
        // With the byte before, which closed the last frame there.
        let before = from.offset.min(1);
        let read = match storage.read_from(from.offset - before) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Vec::new(),
            read => read?,
        };
        let lost = |found: &Scan| JournalError::Lost {
            vouched: from.position.commands,
            found: found.end().position.commands,
        };
        let Some((closed, bytes)) = read.split_at_checked(usize::from(before == 1)) else {
            return Err(lost(&scan(&storage.read_all()?, Mark::START)?));
        };
        let mut found = scan(bytes, from)?;
        // A file is as long as the space zeroed ahead in it. If nothing
        // follows and that byte is zero, the journal may have ended long
        // before. Or it is a frame of the first format, which nothing closed.
        if found.commands.is_empty() && closed == [0] {
            let whole = scan(&storage.read_all()?, Mark::START)?;
            if !whole.ends.contains(&from) {
                return Err(lost(&whole));
            }
        }
        let whole = found.end();
        let kept = vouched.map_or(Ok(whole), |v| found.hold_to(v))?;
        let keep = usize::try_from(kept.position.commands - from.position.commands)
            .expect("they are all in memory");
        let unvouched = found.commands.split_off(keep);
        let len = from.offset + bytes.len() as u64;
        if kept.offset < len {
            storage.truncate(kept.offset)?;
        }
        found.ends.retain(|end| end.offset <= kept.offset);
        Ok((
            Journal {
                storage,
                position: kept.position,
                offset: kept.offset,
                poisoned: false,
                frames: Vec::new(),
            },
            Recovery {
                commands: found.commands,
                ends: found.ends.split_off(1),
                torn_bytes: (from.offset + used(bytes) as u64).saturating_sub(whole.offset),
                unvouched,
            },
        ))
    }

    /// How far the journal has got.
    pub fn position(&self) -> Position {
        self.position
    }

    /// Writes a command and makes it durable.
    pub fn append(&mut self, command: &Command) -> Result<(), JournalError> {
        self.append_all(core::slice::from_ref(command))
    }

    /// Writes several commands with one write and one sync. After a crash
    /// either all of them are found or none is.
    pub fn append_all(&mut self, commands: &[Command]) -> Result<(), JournalError> {
        self.append_showing(commands, |_| ())
    }

    /// [`Journal::append_all`], which shows `written` the bytes once they are
    /// in the file and before the wait for the disk. Nobody may take them for
    /// kept until this has returned.
    pub fn append_showing(
        &mut self,
        commands: &[Command],
        written: impl FnOnce(&[u8]),
    ) -> Result<(), JournalError> {
        if self.poisoned {
            return Err(JournalError::Poisoned);
        }
        if commands.is_empty() {
            written(&[]);
            return Ok(());
        }
        let count = u32::try_from(commands.len()).map_err(|_| JournalError::TooLarge)?;
        let mut frames = W(std::mem::take(&mut self.frames));
        frames.0.clear();
        let mut position = self.position;
        for (nth, command) in (0..count).zip(commands) {
            position = write_frame(&mut frames, position, [count - nth - 1, nth], command)?;
        }
        let W(frames) = frames;
        let result = self
            .storage
            .append(&frames)
            .map(|()| written(&frames))
            .and_then(|()| self.storage.sync());
        if let Err(e) = result {
            self.poisoned = true;
            return Err(JournalError::Io(e));
        }
        self.position = position;
        self.offset += frames.len() as u64;
        self.frames = frames;
        Ok(())
    }

    /// Where the journal has got to, and where in its storage that is.
    pub fn mark(&self) -> Mark {
        Mark {
            position: self.position,
            offset: self.offset,
        }
    }

    /// The storage underneath, for inspection.
    pub fn storage(&self) -> &S {
        &self.storage
    }

    /// The storage underneath, for fault injection.
    pub fn storage_mut(&mut self) -> &mut S {
        &mut self.storage
    }
}

/// How many bytes of `bytes` a copy may take and still open: whole batches,
/// and none past `vouched`.
///
/// # Errors
///
/// As [`Journal::open_vouched`], except that any number of batches may follow
/// the position: the original has moved on.
pub fn whole_len(bytes: &[u8], vouched: Option<Position>) -> Result<usize, JournalError> {
    let found = scan(bytes, Mark::START)?;
    vouched
        .map_or(Ok(found.end()), |v| found.find(v))
        .map(|end| usize::try_from(end.offset).expect("it is within the bytes"))
}

/// Everything intact in a journal.
#[derive(Debug)]
struct Scan {
    commands: Vec<Command>,
    /// Where reading began, and the end of every whole batch.
    ends: Vec<Mark>,
}

impl Scan {
    fn end(&self) -> Mark {
        self.ends[self.ends.len() - 1]
    }

    /// The end of the batch at `vouched`.
    fn find(&self, vouched: Position) -> Result<Mark, JournalError> {
        let (vouched_for, found) = (vouched.commands, self.end().position.commands);
        if found < vouched_for {
            return Err(JournalError::Lost {
                vouched: vouched_for,
                found,
            });
        }
        // Whoever has read further than anybody vouched for is ahead of the
        // record, by more than one crash explains.
        let begun = self.ends[0].position.commands;
        if vouched_for < begun {
            return Err(JournalError::Unvouched {
                vouched: vouched_for,
                found: begun,
            });
        }
        self.ends
            .binary_search_by_key(&vouched_for, |end| end.position.commands)
            .ok()
            .map(|i| self.ends[i])
            .filter(|end| end.position == vouched)
            .ok_or(JournalError::Rewritten {
                vouched: vouched_for,
            })
    }

    /// The same, if no more than one batch follows it.
    fn hold_to(&self, vouched: Position) -> Result<Mark, JournalError> {
        let end = self.find(vouched)?;
        let last = self.ends.len() - 1;
        let one_before = self.ends[last.saturating_sub(1)];
        if end.offset < one_before.offset {
            return Err(JournalError::Unvouched {
                vouched: vouched.commands,
                found: self.end().position.commands,
            });
        }
        Ok(end)
    }
}

/// What an intact frame holds; `None` if that is not a command.
type Held = Option<Command>;

/// Bytes of frames that one thread looks at before it takes some more, and
/// that are not worth a second thread.
const SHARE: usize = 64 << 10;

/// Hardly a frame is smaller, so there is room for all of them at once.
const SMALLEST: usize = 200;

/// The frames of `bytes` up to the first that is not intact, checked on every
/// core. Whether they follow each other is still to be seen.
fn intact(bytes: &[u8]) -> impl Iterator<Item = (usize, Frame<'_>, Held)> {
    // Their lengths say where they begin. If one is wrong, so is its sum.
    let mut shares = Vec::new();
    let (mut from, mut at) = (0, 0);
    while bytes.get(at..at + 4) == Some(&MAGIC[..])
        && let Some(len) = length_at(bytes, at)
        && at + HEADER + len < bytes.len()
    {
        at += HEADER + len + 1;
        if at - from >= SHARE {
            shares.push(from..at);
            from = at;
        }
    }
    shares.push(from..at);
    let read = |share: std::ops::Range<usize>| {
        let mut at = share.start;
        let mut found = Vec::with_capacity(share.len() / SMALLEST);
        while at < share.end {
            let Some(frame) = frame_at(bytes, at) else {
                return (found, false);
            };
            let (begins, command) = (at, decode(frame.payload));
            at = frame.end;
            found.push((begins, frame, command));
        }
        (found, true)
    };
    let hands = if shares.len() > 1 { cores() } else { 1 };
    let mut all = shared(shares, hands, read);
    let whole = all.iter().take_while(|(_, whole)| *whole).count();
    all.truncate(whole + 1);
    all.into_iter().flat_map(|(found, _)| found)
}

/// Reads `bytes`, which begin at `from` in the journal.
fn scan(bytes: &[u8], from: Mark) -> Result<Scan, JournalError> {
    let mut ready = intact(bytes).peekable();
    let mut found = Scan {
        commands: Vec::new(),
        ends: vec![from],
    };
    let mut position = from.position;
    let mut chained = false;
    // Frames the current batch still owes.
    let mut owed = 0;
    // And how many it has in all.
    let mut size = 0;
    let mut at = 0;
    while at < bytes.len() {
        let offset = from.offset + at as u64;
        let corrupt = JournalError::Corrupt { offset };
        let next = ready
            .next_if(|(begins, ..)| *begins == at)
            .map(|(_, frame, command)| (frame, command))
            .or_else(|| {
                frame_at(bytes, at).map(|frame| {
                    let command = decode(frame.payload);
                    (frame, command)
                })
            });
        let Some((frame, command)) = next else {
            let size = (owed > 0).then_some(size);
            if is_torn(bytes, at, from.offset, size) {
                break;
            }
            return Err(corrupt);
        };
        // Once a frame has said what came before it, all of them must.
        let in_place = frame
            .before
            .map_or(!chained, |before| before == position.chain);
        if !in_place || (owed > 0 && frame.left != owed - 1) {
            return Err(corrupt);
        }
        if owed == 0 {
            size = frame.left.saturating_add(1);
        }
        chained = frame.before.is_some();
        owed = frame.left;
        found
            .commands
            .push(command.ok_or(JournalError::Undecodable { offset })?);
        position = match frame.after {
            // It was written after this position, as was just seen.
            Some(chain) => Position {
                commands: position.commands + 1,
                chain,
            },
            None => position.after(frame.payload),
        };
        at = frame.end;
        if owed == 0 {
            found.ends.push(Mark {
                position,
                offset: from.offset + at as u64,
            });
        }
    }
    // A batch with frames missing at its end was never acknowledged.
    let whole = usize::try_from(found.end().position.commands - from.position.commands)
        .expect("they are all in memory");
    found.commands.truncate(whole);
    Ok(found)
}

// Written by hand and of fixed width, so that no library's new version
// changes the format.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journals_name_is_durable_before_what_is_in_it_counts() {
        let name = format!("laicai-journal-name-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        for cut in [false, true] {
            let mut journal = FileStorage::open(&path).unwrap();
            assert!(journal.listed.is_some());
            journal.append(b"something").unwrap();
            if cut {
                journal.truncate(0).unwrap();
            } else {
                journal.sync().unwrap();
            }
            assert!(journal.listed.is_none());
        }
        std::fs::remove_file(path).unwrap();
    }
}
