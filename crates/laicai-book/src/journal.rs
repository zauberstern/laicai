//! The write-ahead journal.
//!
//! Every command is written, checksummed and made durable *before* the book
//! applies it. After a crash, replaying the journal rebuilds the book.
//!
//! Two failure stories shape the design.
//!
//! **A torn tail is a crash; a bad frame in the middle is corruption.** If
//! the machine dies mid-append, the last frame is incomplete or fails its
//! checksum, and nothing valid follows it. That frame was never acknowledged,
//! so dropping it is safe. If a frame fails its checksum and a valid frame
//! *follows* it, the disk has lost data that was acknowledged; truncating
//! there would silently discard committed history. The journal refuses to
//! open instead. This is the crash/corruption disentanglement of
//! Alagappan et al., *Protocol-Aware Recovery for Consensus-Based Storage*
//! (FAST 2018), applied to a single node.
//!
//! **A failed `fsync` is not retried.** After `fsync` reports an error, Linux
//! may already have marked the dirty pages clean; a retry can "succeed"
//! without the data ever reaching the disk. The journal therefore poisons
//! itself on the first sync error and the process must restart and recover
//! from what is actually on disk. See Rebello et al., *Can Applications
//! Recover from fsync Failures?* (ATC 2020).
//!
//! Frame layout, little-endian:
//!
//! ```text
//! magic "LCJ1" | length u32 | BLAKE3(length ‖ payload) [32] | payload [length]
//! ```

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use laicai_core::{AccountId, CellId, Domain, TransferId};

use crate::book::Command;
use crate::model::{Account, AccountFlags, Ledger, Transfer, TransferFlags};

const MAGIC: [u8; 4] = *b"LCJ1";
const HEADER: usize = 4 + 4 + 32;
/// Frames larger than this are refused on write and treated as damage on
/// read: a length field that claims gigabytes is a flipped bit, not a batch.
pub const MAX_FRAME: usize = 8 << 20;

/// Why the journal could not be read or written.
#[derive(Debug)]
pub enum JournalError {
    /// The operating system said no.
    Io(io::Error),
    /// A frame in the middle of the journal is damaged and valid frames
    /// follow it: acknowledged history has been lost. Recovery needs a
    /// replica or a backup; truncating would hide the loss.
    Corrupt {
        /// Byte offset of the damaged frame.
        offset: u64,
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
}

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JournalError::Io(e) => write!(f, "journal i/o: {e}"),
            JournalError::Corrupt { offset } => {
                write!(
                    f,
                    "journal damaged at byte {offset} with valid frames after it"
                )
            }
            JournalError::Undecodable { offset } => write!(f, "undecodable frame at byte {offset}"),
            JournalError::Poisoned => f.write_str("journal poisoned by an earlier sync failure"),
            JournalError::TooLarge => f.write_str("command too large for one frame"),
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
    fn read_all(&mut self) -> io::Result<Vec<u8>>;
    /// Cuts the contents down to `len` bytes.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

/// A journal file on disk.
#[derive(Debug)]
pub struct FileStorage {
    file: File,
}

impl FileStorage {
    /// Opens or creates the journal file.
    pub fn open(path: &Path) -> io::Result<FileStorage> {
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)?;
        Ok(FileStorage { file })
    }
}

impl Storage for FileStorage {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }

    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        let mut buf = Vec::new();
        self.file.seek(SeekFrom::Start(0))?;
        self.file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)?;
        self.file.sync_all()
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

    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.bytes.clone())
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.bytes
            .truncate(usize::try_from(len).unwrap_or(usize::MAX));
        Ok(())
    }
}

/// What recovery found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Commands found intact, in order.
    pub commands: Vec<Command>,
    /// Bytes of torn tail that were dropped.
    pub torn_bytes: u64,
}

/// The journal: frames commands onto a [`Storage`].
#[derive(Debug)]
pub struct Journal<S: Storage> {
    storage: S,
    poisoned: bool,
}

impl<S: Storage> Journal<S> {
    /// Opens a journal, recovering whatever it holds.
    pub fn open(mut storage: S) -> Result<(Journal<S>, Recovery), JournalError> {
        let bytes = storage.read_all()?;
        let (commands, good_len) = scan(&bytes)?;
        let torn_bytes = (bytes.len() - good_len) as u64;
        if torn_bytes > 0 {
            storage.truncate(good_len as u64)?;
        }
        Ok((
            Journal {
                storage,
                poisoned: false,
            },
            Recovery {
                commands,
                torn_bytes,
            },
        ))
    }

    /// Writes a command and makes it durable.
    pub fn append(&mut self, command: &Command) -> Result<(), JournalError> {
        self.append_all(core::slice::from_ref(command))
    }

    /// Writes several commands and makes them durable together: one write
    /// and one sync, however many there are. A server that answers many
    /// requests between two syncs pays for the disk once.
    ///
    /// A crash may keep a prefix of the batch. Nothing has been
    /// acknowledged until this returns, so any prefix is a state the
    /// caller never promised more than.
    pub fn append_all(&mut self, commands: &[Command]) -> Result<(), JournalError> {
        if self.poisoned {
            return Err(JournalError::Poisoned);
        }
        if commands.is_empty() {
            return Ok(());
        }
        let mut frames = Vec::new();
        for command in commands {
            let payload = encode(command);
            if payload.len() > MAX_FRAME {
                return Err(JournalError::TooLarge);
            }
            frames.extend_from_slice(&frame(&payload));
        }
        let result = self
            .storage
            .append(&frames)
            .and_then(|()| self.storage.sync());
        if let Err(e) = result {
            self.poisoned = true;
            return Err(JournalError::Io(e));
        }
        Ok(())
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

fn frame(payload: &[u8]) -> Vec<u8> {
    let len = u32::try_from(payload.len())
        .expect("bounded by MAX_FRAME")
        .to_le_bytes();
    let sum = Domain::Journal.hash_parts(&[&len, payload]);
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&len);
    out.extend_from_slice(&sum.0);
    out.extend_from_slice(payload);
    out
}

/// Reads the frame at `at`, returning its payload range if it is intact.
fn frame_at(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let header = bytes.get(at..at + HEADER)?;
    if header[..4] != MAGIC {
        return None;
    }
    let len_bytes: [u8; 4] = header[4..8].try_into().ok()?;
    let len = usize::try_from(u32::from_le_bytes(len_bytes)).ok()?;
    if len > MAX_FRAME {
        return None;
    }
    let payload = bytes.get(at + HEADER..at + HEADER + len)?;
    let sum = Domain::Journal.hash_parts(&[&len_bytes, payload]);
    (sum.0 == header[8..40]).then_some((at + HEADER, at + HEADER + len))
}

fn scan(bytes: &[u8]) -> Result<(Vec<Command>, usize), JournalError> {
    let mut commands = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if let Some((start, end)) = frame_at(bytes, at) {
            let command = decode(&bytes[start..end])
                .ok_or(JournalError::Undecodable { offset: at as u64 })?;
            commands.push(command);
            at = end;
            continue;
        }
        // Damaged frame. Is there anything intact after it?
        let later = (at + 1..bytes.len()).any(|p| frame_at(bytes, p).is_some());
        if later {
            return Err(JournalError::Corrupt { offset: at as u64 });
        }
        return Ok((commands, at));
    }
    Ok((commands, at))
}

// --- encoding -------------------------------------------------------------
//
// Hand-written and fixed-width so the format is stable, obvious in a hex
// dump, and free of any serialisation framework's versioning surprises.

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u128(&mut self, v: u128) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
}

struct R<'a>(&'a [u8]);

impl R<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn u128(&mut self) -> Option<u128> {
        self.take().map(u128::from_le_bytes)
    }
}

const TAG_ACCOUNTS: u8 = 1;
const TAG_TRANSFERS: u8 = 2;
const TAG_EXPIRE: u8 = 3;

/// Serialises a command.
pub fn encode(command: &Command) -> Vec<u8> {
    let mut w = W(Vec::new());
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
                w.u8(u8::from(a.flags.debits_must_not_exceed_credits)
                    | u8::from(a.flags.credits_must_not_exceed_debits) << 1);
            }
        }
        Command::CreateTransfers { now, transfers } => {
            w.u8(TAG_TRANSFERS);
            w.u64(*now);
            w.u32(u32::try_from(transfers.len()).expect("batch fits u32"));
            for t in transfers {
                w.u128(t.id.0);
                w.u128(t.debit.0);
                w.u128(t.credit.0);
                w.u128(t.amount);
                w.u128(t.pending_id.map_or(0, |p| p.0));
                w.u32(t.ledger.0);
                w.u16(t.code);
                w.u8(u8::from(t.flags.linked)
                    | u8::from(t.flags.pending) << 1
                    | u8::from(t.flags.post_pending) << 2
                    | u8::from(t.flags.void_pending) << 3);
                w.u64(t.timeout);
                w.u32(t.effective);
                w.u128(t.user_data);
            }
        }
        Command::Expire { now } => {
            w.u8(TAG_EXPIRE);
            w.u64(*now);
        }
    }
    w.0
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
                let id = AccountId(r.u128()?);
                let cell = CellId(r.u32()?);
                let ledger = Ledger(r.u32()?);
                let code = r.u16()?;
                let f = r.u8()?;
                let mut a = Account::new(id, cell, ledger, code);
                a.flags = AccountFlags {
                    debits_must_not_exceed_credits: f & 1 != 0,
                    credits_must_not_exceed_debits: f & 2 != 0,
                };
                accounts.push(a);
            }
            Command::CreateAccounts { now, accounts }
        }
        TAG_TRANSFERS => {
            let now = r.u64()?;
            let n = r.u32()?;
            let mut transfers = Vec::new();
            for _ in 0..n {
                let id = TransferId(r.u128()?);
                let debit = AccountId(r.u128()?);
                let credit = AccountId(r.u128()?);
                let amount = r.u128()?;
                let pending = r.u128()?;
                let ledger = Ledger(r.u32()?);
                let code = r.u16()?;
                let f = r.u8()?;
                let timeout = r.u64()?;
                let effective = r.u32()?;
                let user_data = r.u128()?;
                transfers.push(Transfer {
                    id,
                    debit,
                    credit,
                    amount,
                    pending_id: (pending != 0).then_some(TransferId(pending)),
                    ledger,
                    code,
                    flags: TransferFlags {
                        linked: f & 1 != 0,
                        pending: f & 2 != 0,
                        post_pending: f & 4 != 0,
                        void_pending: f & 8 != 0,
                    },
                    timeout,
                    effective,
                    user_data,
                    timestamp: 0,
                });
            }
            Command::CreateTransfers { now, transfers }
        }
        TAG_EXPIRE => Command::Expire { now: r.u64()? },
        _ => return None,
    };
    r.0.is_empty().then_some(command)
}
