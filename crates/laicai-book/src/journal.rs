//! The write-ahead journal.
//!
//! Every command is written, checksummed and made durable *before* the book
//! applies it. After a crash, replaying the journal rebuilds the book.
//!
//! Three failure stories shape the design.
//!
//! **A crash leaves gaps; anything else is damage.** If the machine dies
//! mid-append, the file ends early, or some sectors of what was being
//! written still hold the zeros that were there before. That record was
//! never acknowledged and dropping it is safe. A record that is all there and fails its checksum is
//! a different thing: it was written whole and has changed since, so it may
//! well have been acknowledged, and dropping it would silently discard
//! committed history. The journal refuses to open, wherever in the file the
//! record is. That includes the last one, where "nothing follows it" is
//! tempting to read as "it was never finished". A gap is no excuse either
//! once a later batch follows it: that one was only begun when this one was
//! finished. This is the
//! crash/corruption disentanglement of Alagappan et al., *Protocol-Aware
//! Recovery for Consensus-Based Storage* (FAST 2018), applied to a single
//! node.
//!
//! **A file can lose its end and look like a crash.** No journal can tell
//! that from its own bytes. So whoever acknowledges a command can keep the
//! journal's [`Position`] somewhere else, and [`Journal::open_vouched`]
//! holds the file to it. `laicai serve` keeps it in the signed log.
//!
//! **A failed `fsync` is not retried.** After `fsync` reports an error, Linux
//! may already have marked the dirty pages clean; a retry can "succeed"
//! without the data ever reaching the disk. The journal therefore poisons
//! itself on the first sync error and the process must restart and recover
//! from what is actually on disk. See Rebello et al., *Can Applications
//! Recover from fsync Failures?* (ATC 2020).
//!
//! **Space ahead.** A sync that also has to record a new file size costs
//! about twice one that does not. So when a small batch reaches the end of
//! the file, [`FileStorage`] writes a stretch of zeros along with it, and the
//! batches after it fall into that stretch. Since their sectors reach the
//! disk in any order, a crash can then leave a later one without an earlier.
//!
//! Frame layout, little-endian:
//!
//! ```text
//! magic "LCJ4" | length u32 | left u32 | nth u32 | before [32] | sum [32] | payload [length] | end 0xA5
//!
//! after = BLAKE3(before ‖ payload), and is the next frame's `before`
//! sum   = BLAKE3(length ‖ left ‖ nth ‖ before ‖ after)
//! ```
//!
//! `left` counts the frames still to come in the same batch: a batch is
//! recovered whole or not at all. `nth` counts those that came before, which
//! tells the rest of a torn batch from the batch after a damaged one.
//! `before` chains the frames, so one taken out, moved or repeated is
//! noticed. The last byte is never zero, so a frame whose final sector did
//! not arrive cannot pass for a damaged one.
//!
//! There was no third format: its number is one flipped bit from either of
//! the others. The second had no `nth`, and the first was `"LCJ1" | length u32 |
//! BLAKE3(length ‖ payload) | payload`. Both are still read, and such a
//! journal is carried on in the new one.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use laicai_core::{AccountId, CellId, Digest, Domain, TransferId};

use crate::book::Command;
use crate::model::{Account, AccountFlags, Ledger, Transfer, TransferFlags};
use crate::packed::{Field, Group, Layout, Per, View};
use crate::planes;
use crate::table::{cores, shared};

pub(crate) mod skim;
use skim::Peek;

const MAGIC_V1: [u8; 4] = *b"LCJ1";
const HEADER_V1: usize = 4 + 4 + 32;
const MAGIC_V2: [u8; 4] = *b"LCJ2";
const HEADER_V2: usize = 4 + 4 + 4 + 32 + 32;
const MAGIC: [u8; 4] = *b"LCJ4";
const HEADER: usize = HEADER_V2 + 4;
/// Closes every frame. Not zero, and not one flipped bit away from it.
const END: u8 = 0xA5;
/// More zeros than any frame of the first format ends in by itself.
const UNFILLED_V1: usize = 64;
/// Frames larger than this are refused on write and treated as damage on
/// read: a length field that claims gigabytes is a flipped bit, not a batch.
pub const MAX_FRAME: usize = 8 << 20;
/// What a disk writes whole or not at all. Many write more.
const SECTOR: u64 = 512;
/// A sector of zeros has one of these in it, wherever it begins.
const BLANK: usize = 256;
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

/// Where frames go. A file in production; memory in the simulator, where the
/// storage can be told to tear, flip bits or fail its syncs.
pub trait Storage {
    /// Appends bytes at the end.
    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Makes everything appended so far durable.
    fn sync(&mut self) -> io::Result<()>;
    /// Reads the whole contents.
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        self.read_from(0)
    }
    /// Reads the contents after the first `offset` bytes. If there are not
    /// that many it fails with [`io::ErrorKind::UnexpectedEof`].
    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>>;
    /// Another way to look at the contents, for whoever cannot wait until
    /// this one is free, if there is one.
    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(None)
    }
    /// Cuts the contents down to `len` bytes.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

/// A journal file on disk.
#[derive(Debug)]
pub struct FileStorage {
    file: File,
    /// Where the next bytes go.
    end: u64,
    /// The file's length: zeros from `end` on.
    len: u64,
    /// The directory that lists the file, until that is known to be durable.
    listed: Option<PathBuf>,
}

impl FileStorage {
    /// Opens or creates the journal file, for this process alone to write.
    /// Its name is made durable with the first bytes that are: a start that
    /// writes nothing does not wait for that.
    ///
    /// # Errors
    ///
    /// Also if another process is writing it. See [`claim`].
    pub fn open(path: &Path) -> io::Result<FileStorage> {
        let mut options = OpenOptions::new();
        let file = options.read(true).write(true).create(true).open(path)?;
        claim(&file)?;
        FileStorage::over(file, path)
    }

    /// Opens a journal that is there, to read it. Another process can be
    /// writing it meanwhile, and writing to this fails.
    pub fn look(path: &Path) -> io::Result<FileStorage> {
        FileStorage::over(File::open(path)?, path)
    }

    fn over(file: File, path: &Path) -> io::Result<FileStorage> {
        let len = file.metadata()?.len();
        Ok(FileStorage {
            file,
            end: len,
            len,
            listed: Some(parent(path).to_owned()),
        })
    }

    fn sync_name(&mut self) -> io::Result<()> {
        if let Some(dir) = &self.listed {
            sync_dir(dir)?;
        }
        self.listed = None;
        Ok(())
    }
}

/// Makes this process the only one to write `file`, for as long as it is
/// open. Two at once would write over each other, and each would have
/// answered for what the other wrote away. Whoever only reads is not
/// stopped, and a process that dies gives it up.
///
/// A file system that knows no locks is taken as it is.
///
/// # Errors
///
/// [`io::ErrorKind::WouldBlock`] if another has it.
pub fn claim(file: &File) -> io::Result<()> {
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "another process is writing it; run one at a time",
        )),
        Err(TryLockError::Error(e)) if e.kind() != io::ErrorKind::Unsupported => Err(e),
        Ok(()) | Err(TryLockError::Error(_)) => Ok(()),
    }
}

/// Opens a file for reading and appending, creating it if need be, and makes
/// its *name* durable. Syncing a file makes its bytes safe and says nothing
/// about the directory that lists it: after a power cut a new file whose
/// directory was never synced can be gone, with everything acknowledged
/// from it.
pub fn open_appendable(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let file = options.read(true).append(true).create(true).open(path)?;
    sync_dir(parent(path))?;
    Ok(file)
}

/// The directory that lists a file.
fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if parent != Path::new("") => parent,
        _ => Path::new("."),
    }
}

/// Only Unix lets a directory be opened and synced.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

impl Storage for FileStorage {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(bytes)?;
        self.end += bytes.len() as u64;
        if self.end > self.len {
            self.len = self.end;
            if bytes.len() <= SMALL {
                self.file.write_all(&vec![0; AHEAD])?;
                self.len += AHEAD as u64;
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()?;
        self.sync_name()
    }

    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>> {
        if offset > self.file.metadata()?.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut buf = Vec::new();
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    #[cfg(unix)]
    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(Some(Box::new(self.file.try_clone()?)))
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)?;
        (self.end, self.len) = (len, len);
        self.file.sync_all()?;
        self.sync_name()
    }
}

/// A journal kept in memory.
#[derive(Clone, Debug, Default)]
pub struct MemStorage {
    /// The bytes, exposed so tests and the simulator can damage them.
    pub bytes: Vec<u8>,
}

impl Storage for MemStorage {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>> {
        let from = usize::try_from(offset).unwrap_or(usize::MAX);
        let rest = self.bytes.get(from..);
        rest.map(<[u8]>::to_vec)
            .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(Some(Box::new(self.bytes.clone())))
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.bytes
            .truncate(usize::try_from(len).unwrap_or(usize::MAX));
        Ok(())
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

    /// Opens a journal and holds it to a position somebody kept elsewhere,
    /// written after the journal was synced and before anything in it was
    /// acknowledged.
    ///
    /// One batch may follow that position: the machine died between the two
    /// writes, nobody was told, and the batch is dropped.
    ///
    /// # Errors
    ///
    /// Whatever [`Journal::open`] refuses, and a journal that has lost
    /// commands, holds others, or goes on for more than that one batch. The
    /// storage is then left untouched.
    pub fn open_vouched(
        storage: S,
        vouched: Position,
    ) -> Result<(Journal<S>, Recovery), JournalError> {
        Journal::open_from(storage, Mark::START, Some(vouched))
    }

    /// Opens a journal and reads it from `from` on, for a caller who has
    /// what the commands before that led to. What comes before is not
    /// looked at, except that the first command after it must say that it
    /// follows it.
    ///
    /// # Errors
    ///
    /// As [`Journal::open`], or as [`Journal::open_vouched`] if there is a
    /// position to hold it to, and if the journal does not reach `from`.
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

    /// Writes several commands and makes them durable together: one write
    /// and one sync, however many there are. A server that answers many
    /// requests between two syncs pays for the disk once.
    ///
    /// They are one batch: after a crash either all of them are found or
    /// none is.
    pub fn append_all(&mut self, commands: &[Command]) -> Result<(), JournalError> {
        if self.poisoned {
            return Err(JournalError::Poisoned);
        }
        if commands.is_empty() {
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

/// How many bytes of `bytes` a reader may take: whole batches, and none
/// past `vouched` if somebody vouches for the journal. For a copy that must
/// open wherever the original would.
///
/// # Errors
///
/// As [`Journal::open_vouched`], except that any number of batches may
/// follow the position: the original has moved on since it was noted.
pub fn whole_len(bytes: &[u8], vouched: Option<Position>) -> Result<usize, JournalError> {
    let found = scan(bytes, Mark::START)?;
    vouched
        .map_or(Ok(found.end()), |v| found.find(v))
        .map(|end| usize::try_from(end.offset).expect("it is within the bytes"))
}

/// Appends a frame to `out` and returns the position after it. `place` is
/// how many frames of its batch come after it, and how many came before.
fn write_frame(
    out: &mut W,
    before: Position,
    place: [u32; 2],
    command: &Command,
) -> Result<Position, JournalError> {
    // Judged by its length unpacked, which is what a reader has to hold.
    let most = match command {
        Command::CreateTransfers { transfers, .. } => ROW * transfers.len(),
        Command::CreateAccounts { accounts, .. } => ACCOUNT_ROW * accounts.len(),
        Command::Expire { .. } => 0,
    };
    if most > MAX_FRAME {
        return Err(JournalError::TooLarge);
    }
    let start = out.0.len();
    out.0.resize(start + HEADER, 0);
    encode_to(out, command);
    let (header, payload) = out.0[start..].split_at_mut(HEADER);
    // An identifier is not zero, so rows never have this many in a row.
    // Packed ones see to it themselves.
    if !matches!(payload[0], TAG_PACKED_ACCOUNTS | TAG_PACKED_TRANSFERS)
        && payload
            .as_chunks::<BLANK>()
            .0
            .iter()
            .any(|c| c.iter().all(|b| *b == 0))
    {
        return Err(JournalError::Blank);
    }
    let len = u32::try_from(payload.len()).map_err(|_| JournalError::TooLarge)?;
    if payload.len() > MAX_FRAME {
        return Err(JournalError::TooLarge);
    }
    let after = before.after(payload);
    let place = place.map(u32::to_le_bytes).concat();
    let sum = sum(len, &place, &before.chain, &after.chain);
    let parts: [&[u8]; 5] = [&MAGIC, &len.to_le_bytes(), &place, &before.chain.0, &sum.0];
    header.copy_from_slice(&parts.concat());
    out.u8(END);
    Ok(after)
}

fn sum(len: u32, place: &[u8], before: &Digest, after: &Digest) -> Digest {
    Domain::Journal.hash_parts(&[&len.to_le_bytes(), place, &before.0, &after.0])
}

/// An intact frame.
struct Frame<'a> {
    payload: &'a [u8],
    /// Frames of the same batch still to come.
    left: u32,
    /// Frames of the same batch before it; only today's format says.
    nth: Option<u32>,
    /// The digest it was written after; the first format did not say.
    before: Option<Digest>,
    /// The digest the next frame has to be written after, where this one
    /// says what it was itself written after.
    after: Option<Digest>,
    /// Where the next frame starts.
    end: usize,
}

/// Reads the frame at `at` if it is intact, taking its word for its length.
fn frame_at(bytes: &[u8], at: usize) -> Option<Frame<'_>> {
    let len = length_at(bytes, at)?;
    frame_of(bytes, at, len)
}

fn length_at(bytes: &[u8], at: usize) -> Option<usize> {
    let len = bytes.get(at + 4..at + 8)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(len))
        .ok()
        .filter(|len| *len <= MAX_FRAME)
}

/// Reads the frame at `at` as if its length were `len`, if that makes it
/// intact.
fn frame_of(bytes: &[u8], at: usize, len: usize) -> Option<Frame<'_>> {
    let magic = bytes.get(at..at + 4)?;
    let header = match magic {
        m if m == MAGIC => HEADER,
        m if m == MAGIC_V2 => HEADER_V2,
        _ => 0,
    };
    if header > 0 {
        let claim = claim_of(bytes, at, len, header)?;
        claim.holds().then_some(claim.frame)
    } else if magic == MAGIC_V1 {
        let payload = bytes.get(at + HEADER_V1..at + HEADER_V1 + len)?;
        let len32 = u32::try_from(len).ok()?;
        let sum = Domain::Journal.hash_parts(&[&len32.to_le_bytes(), payload]);
        (sum.0 == bytes[at + 8..][..32]).then_some(Frame {
            payload,
            left: 0,
            nth: None,
            before: None,
            after: None,
            end: at + HEADER_V1 + len,
        })
    } else {
        None
    }
}

/// What may be a frame that says what came before it.
struct Claim<'a> {
    frame: Frame<'a>,
    /// Its length and its place among its batch.
    says: (u32, &'a [u8]),
    sum: Digest,
}

impl Claim<'_> {
    /// Whether it is intact. If the next frame was written after this one,
    /// that already says so of everything but its place.
    fn holds(&self) -> bool {
        let digests = self.frame.before.zip(self.frame.after);
        let (len, place) = self.says;
        digests.is_some_and(|(before, after)| sum(len, place, &before, &after) == self.sum)
    }
}

fn claim_of(bytes: &[u8], at: usize, len: usize, header: usize) -> Option<Claim<'_>> {
    let digest = |from: usize| Some(Digest(bytes.get(from..from + 32)?.try_into().ok()?));
    let word = |from: usize| {
        let word = bytes.get(from..from + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(word))
    };
    let (place, digests) = (at + 8, at + header - 64);
    let before = digest(digests)?;
    let payload = bytes.get(at + header..at + header + len)?;
    let end = at + header + len + 1;
    if bytes.get(end - 1) != Some(&END) {
        return None;
    }
    let after = Domain::JournalChain.hash_parts(&[&before.0, payload]);
    Some(Claim {
        frame: Frame {
            payload,
            left: word(place)?,
            nth: (header == HEADER).then(|| word(place + 4)).flatten(),
            before: Some(before),
            after: Some(after),
            end,
        },
        says: (u32::try_from(len).ok()?, &bytes[place..digests]),
        sum: digest(digests + 32)?,
    })
}

/// How many bytes there are up to the zeros at the end.
fn used(bytes: &[u8]) -> usize {
    // Megabytes of zeros go by a block at a time.
    let blocks = bytes.rchunks_exact(256);
    let is_blank = |block: &&[u8]| block.iter().fold(0, |any, b| any | b) == 0;
    let blank = 256 * blocks.take_while(is_blank).count();
    let last = bytes[..bytes.len() - blank].iter().rposition(|b| *b != 0);
    last.map_or(0, |last| last + 1)
}

/// Whether the bytes from `at` on, which do not begin with an intact frame,
/// are what a crash leaves of a batch being written. `base` is where in the
/// file `bytes` begin, and `size` how many frames the batch has, if one of
/// them was read.
fn is_torn(bytes: &[u8], at: usize, base: u64, size: Option<u32>) -> bool {
    let used = used(bytes);
    if used <= at {
        return true;
    }
    let Some(followed) = is_followed_by_its_own(&bytes[..used], at, size) else {
        return false;
    };
    // The end of the sector that a place is in, and whether none of what
    // was written there arrived.
    let sector_end = |place: usize| {
        let left = SECTOR - (base + place as u64) % SECTOR;
        bytes
            .len()
            .min(place + usize::try_from(left).expect("at most a sector"))
    };
    let is_blank = |from: usize| bytes[from..sector_end(from)].iter().all(|b| *b == 0);
    if is_blank(at) {
        return true;
    }
    let seen = &bytes[at..used.min(sector_end(at)).min(at + 4)];
    if MAGIC_V1.starts_with(seen) && !MAGIC.starts_with(seen) {
        return !followed && is_torn_v1(&bytes[at..]);
    }
    let header = if MAGIC.starts_with(seen) {
        HEADER
    } else if MAGIC_V2.starts_with(seen) {
        HEADER_V2
    } else {
        return false;
    };
    let Some(len) = length_at(bytes, at) else {
        // Not even that much is there, or it says what nobody writes.
        return bytes.len() < at + 8;
    };
    let end = at + header + len + 1;
    if end > used && !followed {
        // Its end never arrived. Unless it is whole and what it says about
        // its length is wrong.
        let fits = used.checked_sub(at + header + 1);
        return fits.is_none_or(|fits| frame_of(bytes, at, fits).is_none());
    }
    // Its end is here. A sector before that may still be missing, and if it
    // is one of the header's, so may be the length.
    let mut place = sector_end(at);
    while place < end.min(used) {
        if is_blank(place) {
            return true;
        }
        place = sector_end(place);
    }
    false
}

/// Whether frames follow the one at `at` that arrived although it did not;
/// nothing if they show that its batch had been finished.
fn is_followed_by_its_own(bytes: &[u8], at: usize, mut size: Option<u32>) -> Option<bool> {
    let mut followed = false;
    let mut next = at + 1;
    while next < bytes.len() {
        let Some(frame) = frame_at(bytes, next) else {
            next += 1;
            continue;
        };
        let before = frame.nth.filter(|nth| *nth > 0)?;
        let its = before + 1 + frame.left;
        if *size.get_or_insert(its) != its || (frame.left == 0 && frame.end != bytes.len()) {
            return None;
        }
        followed = true;
        next = frame.end;
    }
    Some(followed)
}

/// The same for the first format, which had nothing to mark a frame's end.
fn is_torn_v1(rest: &[u8]) -> bool {
    if rest.len() - used(rest) >= UNFILLED_V1 || rest.len() < HEADER_V1 {
        return true;
    }
    let fits = rest.len() - HEADER_V1;
    length_at(rest, 0).is_some_and(|len| len > fits) && frame_of(rest, 0, fits).is_none()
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

/// The frames from the start of `bytes` on, with where each begins and what
/// it holds, up to the first that is not intact. Checking one takes nothing
/// from the one before, so every core takes some. Whether they follow each
/// other is still to be seen.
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

// --- encoding -------------------------------------------------------------
//
// Hand-written and fixed-width so the format is stable, obvious in a hex
// dump, and free of any serialisation framework's versioning surprises.
// Batches of transfers have the same rows, turned on their side.

pub(crate) struct W(pub(crate) Vec<u8>);

impl W {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u128(&mut self, v: u128) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
}

pub(crate) struct R<'a>(pub(crate) &'a [u8]);

impl R<'_> {
    pub(crate) fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    pub(crate) fn u128(&mut self) -> Option<u128> {
        self.take().map(u128::from_le_bytes)
    }
}

const TAG_ACCOUNTS: u8 = 1;
const TAG_TRANSFERS: u8 = 2;
const TAG_EXPIRE: u8 = 3;
/// As [`TAG_TRANSFERS`], with the rows packed by column of bytes. Still read
/// and no longer written.
const TAG_PLANES: u8 = 4;
/// As [`TAG_TRANSFERS`] and [`TAG_ACCOUNTS`], with the rows packed to the bit.
const TAG_PACKED_TRANSFERS: u8 = 5;
const TAG_PACKED_ACCOUNTS: u8 = 6;
/// Bytes of a transfer in a command, and of an account.
const ROW: usize = 115;
const ACCOUNT_ROW: usize = 27;
/// Rows in a batch from which on packing them saves something.
const PACKED_FROM: usize = 8;
/// Rows packed together.
const GROUP: usize = 256;
/// Packed rows can be all zeros for as long as they like, and a sector of
/// those is taken for one that never reached the disk. So a byte that is not
/// zero follows every so many, few enough that there is never a [`BLANK`].
const STRETCH: usize = BLANK - 1;

/// A transfer as a command names it.
const TRANSFERS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(16, Per::Row), // debit
        Field::new(16, Per::Row), // credit
        Field::new(16, Per::Row), // amount
        Field::new(16, Per::Row), // the reservation it is about
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
        Field::new(8, Per::Row),  // timeout
        Field::new(4, Per::Row),  // effective
        Field::new(16, Per::Row), // the caller's own
    ],
};
/// Which of those are which.
const IDENTIFIER: usize = 0;
const DEBIT: usize = 1;
const CREDIT: usize = 2;
const AMOUNT: usize = 3;
const PENDING: usize = 4;
const FLAGS: usize = 7;
/// An account as a command names it.
const ACCOUNTS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(4, Per::Row),  // cell
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
    ],
};

/// Serialises a command as the journal keeps it. How it does may change from
/// one version to the next.
pub fn encode(command: &Command) -> Vec<u8> {
    let mut w = W(Vec::new());
    encode_to(&mut w, command);
    w.0
}

/// Serialises a command one row after the other, as every version has. This
/// is the one to take a digest of if the digest is to be kept.
pub fn encode_plainly(command: &Command) -> Vec<u8> {
    let mut w = W(Vec::new());
    plainly(&mut w, command);
    w.0
}

fn encode_to(w: &mut W, command: &Command) {
    let start = w.0.len();
    let plain = match command {
        Command::CreateAccounts { now, accounts } if accounts.len() >= PACKED_FROM => {
            let rows = accounts.iter().map(account_row);
            write_packed(w, TAG_PACKED_ACCOUNTS, *now, &ACCOUNTS, rows);
            ACCOUNT_ROW * accounts.len()
        }
        Command::CreateTransfers { now, transfers } if transfers.len() >= PACKED_FROM => {
            let rows = transfers.iter().map(transfer_row);
            write_packed(w, TAG_PACKED_TRANSFERS, *now, &TRANSFERS, rows);
            ROW * transfers.len()
        }
        _ => return plainly(w, command),
    };
    if w.0.len() - start > 1 + 8 + 4 + plain {
        // They have nothing in common, and packing only added to them.
        w.0.truncate(start);
        plainly(w, command);
    }
}

fn plainly(w: &mut W, command: &Command) {
    match command {
        Command::CreateAccounts { now, accounts } => {
            w.u8(TAG_ACCOUNTS);
            w.u64(*now);
            w.u32(u32::try_from(accounts.len()).expect("batch fits u32"));
            for a in accounts {
                w.u128(a.id.0);
                w.u32(a.cell.0);
                w.u32(a.ledger.0);
                w.u16(a.code);
                w.u8(account_flags(a));
            }
        }
        Command::CreateTransfers { now, transfers } => {
            w.u8(TAG_TRANSFERS);
            w.u64(*now);
            w.u32(u32::try_from(transfers.len()).expect("batch fits u32"));
            for t in transfers {
                write_row(w, t);
            }
        }
        Command::Expire { now } => {
            w.u8(TAG_EXPIRE);
            w.u64(*now);
        }
    }
}

fn write_packed<const N: usize>(
    w: &mut W,
    tag: u8,
    now: u64,
    layout: &'static Layout,
    mut rows: impl ExactSizeIterator<Item = [u128; N]>,
) {
    w.u8(tag);
    w.u64(now);
    w.u32(u32::try_from(rows.len()).expect("batch fits u32"));
    let mut group = Group::new(layout);
    let mut packed = Vec::new();
    while rows.len() > 0 {
        group.fill(rows.by_ref().take(GROUP));
        group.write(&mut packed);
    }
    for stretch in packed.chunks(STRETCH) {
        w.0.extend_from_slice(stretch);
        w.u8(END);
    }
}

/// What was packed, without the bytes that keep it from being all zeros.
fn without_ends(r: &mut R<'_>) -> Option<Vec<u8>> {
    let mut packed = Vec::with_capacity(r.0.len());
    for stretch in std::mem::take(&mut r.0).chunks(STRETCH + 1) {
        let (end, stretch) = stretch.split_last()?;
        if *end != END {
            return None;
        }
        packed.extend_from_slice(stretch);
    }
    Some(packed)
}

/// Reads `n` rows that [`write_packed`] has written, and nothing else.
fn read_packed<T>(
    r: &mut R<'_>,
    n: usize,
    layout: &'static Layout,
    read: impl Fn(&[u128]) -> Option<T>,
) -> Option<Vec<T>> {
    let packed = without_ends(r)?;
    let mut packed = &packed[..];
    let mut found = Vec::with_capacity(n);
    let mut rows = Vec::new();
    while found.len() < n {
        let group = View::of(packed, layout, GROUP.min(n - found.len()))?;
        group.read_all(packed, &mut rows);
        for row in rows.chunks_exact(layout.fields.len()) {
            found.push(read(row)?);
        }
        packed = &packed[group.len()..];
    }
    packed.is_empty().then_some(found)
}

fn account_flags(a: &Account) -> u8 {
    u8::from(a.flags.debits_must_not_exceed_credits)
        | u8::from(a.flags.credits_must_not_exceed_debits) << 1
}

fn account_row(a: &Account) -> [u128; 5] {
    [
        a.id.0,
        a.cell.0.into(),
        a.ledger.0.into(),
        a.code.into(),
        account_flags(a).into(),
    ]
}

fn read_account(row: &[u128]) -> Option<Account> {
    let [id, cell, ledger, code, flags] = *row.first_chunk()?;
    let (id, cell) = (AccountId(id), CellId(cell.try_into().ok()?));
    let ledger = Ledger(ledger.try_into().ok()?);
    let mut account = Account::new(id, cell, ledger, code.try_into().ok()?);
    account.flags = AccountFlags {
        debits_must_not_exceed_credits: flags & 1 != 0,
        credits_must_not_exceed_debits: flags & 2 != 0,
    };
    Some(account)
}

fn transfer_flags(t: &Transfer) -> u8 {
    u8::from(t.flags.linked)
        | u8::from(t.flags.pending) << 1
        | u8::from(t.flags.post_pending) << 2
        | u8::from(t.flags.void_pending) << 3
}

fn transfer_row(t: &Transfer) -> [u128; 11] {
    [
        t.id.0,
        t.debit.0,
        t.credit.0,
        t.amount,
        t.pending_id.map_or(0, |p| p.0),
        t.ledger.0.into(),
        t.code.into(),
        transfer_flags(t).into(),
        t.timeout.into(),
        t.effective.into(),
        t.user_data,
    ]
}

fn read_transfer(row: &[u128]) -> Option<Transfer> {
    let [
        id,
        debit,
        credit,
        amount,
        pending,
        ledger,
        code,
        flags,
        timeout,
        effective,
        user_data,
    ] = *row.first_chunk()?;
    Some(Transfer {
        id: TransferId(id),
        debit: AccountId(debit),
        credit: AccountId(credit),
        amount,
        pending_id: (pending != 0).then_some(TransferId(pending)),
        ledger: Ledger(ledger.try_into().ok()?),
        code: code.try_into().ok()?,
        flags: TransferFlags {
            linked: flags & 1 != 0,
            pending: flags & 2 != 0,
            post_pending: flags & 4 != 0,
            void_pending: flags & 8 != 0,
        },
        timeout: timeout.try_into().ok()?,
        effective: effective.try_into().ok()?,
        user_data,
        timestamp: 0,
    })
}

/// A transfer as a command names it, [`ROW`] bytes.
fn write_row(w: &mut W, t: &Transfer) {
    w.u128(t.id.0);
    w.u128(t.debit.0);
    w.u128(t.credit.0);
    w.u128(t.amount);
    w.u128(t.pending_id.map_or(0, |p| p.0));
    w.u32(t.ledger.0);
    w.u16(t.code);
    w.u8(transfer_flags(t));
    w.u64(t.timeout);
    w.u32(t.effective);
    w.u128(t.user_data);
}

fn read_row(r: &mut R<'_>) -> Option<Transfer> {
    read_transfer(&[
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u128()?,
        r.u32()?.into(),
        r.u16()?.into(),
        r.u8()?.into(),
        r.u64()?.into(),
        r.u32()?.into(),
        r.u128()?,
    ])
}

/// Reads how many rows a packed batch has, of so many bytes unpacked.
fn packed_rows(r: &mut R<'_>, width: usize) -> Option<usize> {
    let n = usize::try_from(r.u32()?).ok()?;
    (PACKED_FROM..=MAX_FRAME / width).contains(&n).then_some(n)
}

/// Deserialises a command; `None` if the bytes are not one.
pub fn decode(bytes: &[u8]) -> Option<Command> {
    let mut r = R(bytes);
    let command = match r.u8()? {
        TAG_ACCOUNTS => {
            let now = r.u64()?;
            let n = r.u32()?;
            let mut accounts = Vec::new();
            for _ in 0..n {
                accounts.push(read_account(&[
                    r.u128()?,
                    r.u32()?.into(),
                    r.u32()?.into(),
                    r.u16()?.into(),
                    r.u8()?.into(),
                ])?);
            }
            Command::CreateAccounts { now, accounts }
        }
        TAG_TRANSFERS => {
            let now = r.u64()?;
            let n = r.u32()?;
            let mut transfers = Vec::new();
            for _ in 0..n {
                transfers.push(read_row(&mut r)?);
            }
            Command::CreateTransfers { now, transfers }
        }
        tag @ (TAG_PACKED_ACCOUNTS | TAG_PACKED_TRANSFERS) => {
            let now = r.u64()?;
            let accounts = tag == TAG_PACKED_ACCOUNTS;
            let n = packed_rows(&mut r, if accounts { ACCOUNT_ROW } else { ROW })?;
            if accounts {
                let accounts = read_packed(&mut r, n, &ACCOUNTS, read_account)?;
                Command::CreateAccounts { now, accounts }
            } else {
                let transfers = read_packed(&mut r, n, &TRANSFERS, read_transfer)?;
                Command::CreateTransfers { now, transfers }
            }
        }
        TAG_PLANES => {
            let now = r.u64()?;
            let n = packed_rows(&mut r, ROW)?;
            let mut transfers = Vec::with_capacity(n);
            let mut rows = Vec::new();
            while transfers.len() < n {
                rows.clear();
                let some = planes::GROUP.min(n - transfers.len());
                r.0 = planes::unpack(r.0, ROW, some, &mut rows)?;
                let mut group = R(&rows);
                for _ in 0..some {
                    transfers.push(read_row(&mut group)?);
                }
            }
            Command::CreateTransfers { now, transfers }
        }
        TAG_EXPIRE => Command::Expire { now: r.u64()? },
        _ => return None,
    };
    r.0.is_empty().then_some(command)
}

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
