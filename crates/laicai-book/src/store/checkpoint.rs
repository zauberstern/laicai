//! Where a restart begins.
//!
//! A checkpoint names the runs that hold settled history up to one place in
//! the journal, and holds the little that is in no run: the clock, how many
//! movements there were, and the reservations still open. It is one small
//! file, written under another name, synced, and only then given its own, so
//! there is always exactly one and it is always whole. A checkpoint that
//! does not read is therefore damage and never a crash. Between the two
//! steps its digest can be put on a record somewhere else.

use laicai_core::{Digest, Domain};

use super::StoreError;
use super::disk::Disk;
use super::run::{self, Run};
use super::tree::Root;
use crate::journal::{Mark, Position, R, W};
use crate::model::Transfer;

/// The file's name, and its name while it is being written.
pub(crate) const NAME: &str = "checkpoint";
pub(crate) const UNFINISHED: &str = "checkpoint.new";
const MAGIC: u32 = u32::from_le_bytes(*b"LCK3");
/// The pages of the first are packed in another way, and their movements not
/// chained. The second did not say what the greatest total was.
const BEFORE: [[u8; 4]; 2] = [*b"LCK1", *b"LCK2"];

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Checkpoint {
    pub(crate) mark: Mark,
    pub(crate) clock: u64,
    pub(crate) recorded: u64,
    /// No total of any account was greater. Whoever has seen only some of
    /// the accounts knows by it that none of the others will overflow.
    pub(crate) most: u128,
    /// The number the next run gets.
    pub(crate) next: u64,
    pub(crate) open: Vec<Transfer>,
    /// The runs of transfers, and those of movements: by level, smallest
    /// first, and by age within a level, oldest first.
    pub(crate) history: [Vec<Vec<Run>>; 2],
    /// The runs that hold accounts, oldest first.
    pub(crate) accounts: Vec<Run>,
}

/// What a directory says of where to begin.
pub(crate) enum Begin {
    /// There has been no checkpoint.
    Nowhere,
    /// There is one in the format before this. The journal has all it names,
    /// and history is built again from there.
    Outdated,
    /// At this one, which has this digest.
    At(Box<Checkpoint>, Digest),
}

impl Checkpoint {
    fn encode(&self) -> Vec<u8> {
        let mut w = W(Vec::new());
        w.u32(MAGIC);
        w.u64(self.mark.position.commands);
        w.0.extend_from_slice(&self.mark.position.chain.0);
        w.u64(self.mark.offset);
        w.u64(self.clock);
        w.u64(self.recorded);
        w.u128(self.most);
        w.u64(self.next);
        w.u64(self.open.len() as u64);
        for t in &self.open {
            for number in run::transfer_row(t) {
                w.u128(number);
            }
        }
        for levels in &self.history {
            w.u64(levels.len() as u64);
        }
        for level in self.history.iter().flatten().chain([&self.accounts]) {
            w.u64(level.len() as u64);
            for run in level {
                w.u64(run.id);
                w.u64(run.pages);
                for root in [run.transfers, run.filter, run.movements, run.accounts] {
                    w.u64(root.page);
                    w.0.extend_from_slice(&root.digest.0);
                    w.u8(root.height);
                    w.u64(root.rows);
                }
                w.u128(run.least);
                w.u128(run.greatest);
            }
        }
        let sum = Domain::Checkpoint.hash(&w.0);
        w.0.extend_from_slice(&sum.0);
        w.0
    }

    fn decode(bytes: &[u8]) -> Option<Checkpoint> {
        let (body, sum) = bytes.split_last_chunk::<32>()?;
        if Domain::Checkpoint.hash(body).0 != *sum {
            return None;
        }
        let mut r = R(body);
        if r.u32()? != MAGIC {
            return None;
        }
        let mut checkpoint = Checkpoint {
            mark: Mark {
                position: Position {
                    commands: r.u64()?,
                    chain: Digest(r.take()?),
                },
                offset: r.u64()?,
            },
            clock: r.u64()?,
            recorded: r.u64()?,
            most: r.u128()?,
            next: r.u64()?,
            open: Vec::new(),
            history: [const { Vec::new() }; 2],
            accounts: Vec::new(),
        };
        for _ in 0..r.u64()? {
            let mut row = [0; 12];
            for number in &mut row {
                *number = r.u128()?;
            }
            checkpoint.open.push(run::transfer(&row)?);
        }
        let (transfers, movements) = (r.u64()?, r.u64()?);
        let levels = transfers.checked_add(movements)?;
        for at in 0..=levels {
            let mut level = Vec::new();
            for _ in 0..r.u64()? {
                let (id, pages) = (r.u64()?, r.u64()?);
                let mut root = || {
                    Some(Root {
                        page: r.u64()?,
                        digest: Digest(r.take()?),
                        height: r.u8()?,
                        rows: r.u64()?,
                    })
                };
                level.push(Run {
                    id,
                    pages,
                    transfers: root()?,
                    filter: root()?,
                    movements: root()?,
                    accounts: root()?,
                    least: r.u128()?,
                    greatest: r.u128()?,
                });
            }
            if at < levels {
                checkpoint.history[usize::from(at >= transfers)].push(level);
            } else {
                checkpoint.accounts = level;
            }
        }
        r.0.is_empty().then_some(checkpoint)
    }

    /// Writes this checkpoint under its unfinished name, durably, and
    /// returns its digest.
    pub(crate) fn write(&self, disk: &dyn Disk) -> Result<Digest, StoreError> {
        let bytes = self.encode();
        disk.append(UNFINISHED, &bytes)?;
        disk.sync(UNFINISHED)?;
        Ok(digest(&bytes))
    }

    /// Reads the checkpoint, if there has been one.
    pub(crate) fn read(disk: &dyn Disk) -> Result<Begin, StoreError> {
        let damaged = || StoreError::Damaged {
            file: NAME.to_owned(),
            page: 0,
        };
        let Some(len) = disk.len(NAME)? else {
            return Ok(Begin::Nowhere);
        };
        let mut bytes = vec![0; usize::try_from(len).map_err(|_| damaged())?];
        disk.read(NAME, 0, &mut bytes)?;
        if let Some((body, sum)) = bytes.split_last_chunk::<32>()
            && BEFORE.iter().any(|before| body.starts_with(before))
            && Domain::Checkpoint.hash(body).0 == *sum
        {
            return Ok(Begin::Outdated);
        }
        let checkpoint = Checkpoint::decode(&bytes).ok_or_else(damaged)?;
        Ok(Begin::At(Box::new(checkpoint), digest(&bytes)))
    }
}

/// The digest at the end of a checkpoint, which covers the rest.
fn digest(bytes: &[u8]) -> Digest {
    let sum = bytes.last_chunk().expect("it ends in one");
    Digest(*sum)
}
