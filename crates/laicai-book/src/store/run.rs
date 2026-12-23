//! A run: one stretch of settled history, sorted, in one file.
//!
//! It holds two trees and a filter: transfers by identifier, movements by
//! account and age, and a filter over the transfers. The accounts that
//! changed in a stretch, with what they had become, are a run of their own,
//! because they are superseded and history is not. A run is written either from a stretch
//! the book has let go of or by merging older runs, a bounded number of
//! rows at a time.

use std::collections::HashMap;
use std::sync::Arc;

use laicai_core::{AccountId, CellId, TransferId};

use super::StoreError;
use super::disk::Disk;
use super::tree::{
    Builder, Cursor, FilterBuilder, Output, PAGE, Page, Pages, Root, Shape, is_meant,
};
use crate::book::{Posting, Segment, Settled};
use crate::journal::{R, W};
use crate::model::{Account, AccountFlags, Ledger, PendingState, Transfer, TransferFlags};

/// Transfers by identifier.
pub(crate) const TRANSFERS: Shape = Shape {
    key: 16,
    value: 108,
};
/// Movements by account and place in history.
pub(crate) const MOVEMENTS: Shape = Shape { key: 24, value: 61 };
/// Accounts by identifier.
pub(crate) const ACCOUNTS: Shape = Shape { key: 16, value: 91 };

/// Written in one go.
const CHUNK: usize = 256 << 10;
/// Written between two syncs, so that the last one has little left to do.
const SYNC_EVERY: usize = 4 << 20;

/// A finished run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) id: u64,
    pub(crate) pages: u64,
    pub(crate) transfers: Root,
    pub(crate) filter: Root,
    pub(crate) movements: Root,
    pub(crate) accounts: Root,
    /// The range its transfers' identifiers lie in.
    pub(crate) least: [u8; 16],
    pub(crate) greatest: [u8; 16],
}

/// What a run's file is called.
pub(crate) fn name(id: u64) -> String {
    format!("run-{id:016x}")
}

/// Reads a run's pages past the cache, for reading all of it once.
pub(crate) struct Direct<'a> {
    pub(crate) disk: &'a dyn Disk,
    pub(crate) run: u64,
}

impl Pages for Direct<'_> {
    fn page(&self, at: u64, digest: &laicai_core::Digest) -> Result<Page, StoreError> {
        let file = name(self.run);
        let mut page = vec![0; PAGE];
        self.disk.read(&file, at * PAGE as u64, &mut page)?;
        if is_meant(&page, digest) {
            Ok(page.into())
        } else {
            Err(StoreError::Damaged { file, page: at })
        }
    }
}

/// Which tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Table {
    Transfers,
    Movements,
    Accounts,
}

impl Table {
    pub(crate) fn cursor(self, run: &Run) -> Cursor {
        match self {
            Table::Transfers => Cursor::new(TRANSFERS, run.transfers),
            Table::Movements => Cursor::new(MOVEMENTS, run.movements),
            Table::Accounts => Cursor::new(ACCOUNTS, run.accounts),
        }
    }
}

/// Reads one table of several runs as if they were one. Where two have a
/// row under the same key, as happens with accounts, the newer run's counts.
pub(crate) struct Merged {
    /// Oldest first.
    runs: Vec<(u64, Cursor)>,
    /// The run whose row is next.
    at: Option<usize>,
}

impl Merged {
    /// At the first row of `runs`, which are given oldest first.
    pub(crate) fn new<'a>(
        table: Table,
        runs: impl Iterator<Item = &'a Run>,
        disk: &dyn Disk,
    ) -> Result<Merged, StoreError> {
        let mut merged = Merged {
            runs: runs.map(|run| (run.id, table.cursor(run))).collect(),
            at: None,
        };
        for (run, cursor) in &mut merged.runs {
            cursor.first(&Direct { disk, run: *run })?;
        }
        merged.choose();
        Ok(merged)
    }

    fn choose(&mut self) {
        let mut least: Option<(usize, &[u8])> = None;
        for (i, (_, cursor)) in self.runs.iter().enumerate() {
            if let Some((key, _)) = cursor.row()
                && least.is_none_or(|(_, other)| key <= other)
            {
                least = Some((i, key));
            }
        }
        self.at = least.map(|(i, _)| i);
    }

    /// The row next in order.
    pub(crate) fn row(&self) -> Option<(&[u8], &[u8])> {
        self.runs[self.at?].1.row()
    }

    /// Goes on, past every row with the same key.
    pub(crate) fn next(&mut self, disk: &dyn Disk) -> Result<(), StoreError> {
        let Some(at) = self.at else {
            return Ok(());
        };
        let (newer, rest) = self.runs[..=at].split_last_mut().expect("it holds one");
        if let Some((key, _)) = newer.1.row() {
            for (run, cursor) in rest {
                if cursor.row().is_some_and(|(other, _)| other == key) {
                    cursor.next(&Direct { disk, run: *run })?;
                }
            }
        }
        newer.1.next(&Direct { disk, run: newer.0 })?;
        self.choose();
        Ok(())
    }
}

/// Writes a run.
#[derive(Debug)]
struct Writer {
    id: u64,
    name: String,
    out: Output,
    unsynced: usize,
    transfers: Builder,
    filter: FilterBuilder,
    movements: Builder,
    accounts: Builder,
    range: Option<([u8; 16], [u8; 16])>,
}

impl Writer {
    fn new(id: u64) -> Writer {
        Writer {
            id,
            name: name(id),
            out: Output::default(),
            unsynced: 0,
            transfers: Builder::new(TRANSFERS),
            filter: FilterBuilder::new(TRANSFERS.key),
            movements: Builder::new(MOVEMENTS),
            accounts: Builder::new(ACCOUNTS),
            range: None,
        }
    }

    fn push(&mut self, table: Table, key: &[u8], value: &[u8]) {
        let out = &mut self.out;
        match table {
            Table::Transfers => {
                let key16 = key.try_into().expect("sixteen bytes");
                self.range = Some((self.range.map_or(key16, |(least, _)| least), key16));
                self.filter.push(key, out);
                self.transfers.push(key, value, out);
            }
            Table::Movements => self.movements.push(key, value, out),
            Table::Accounts => self.accounts.push(key, value, out),
        }
    }

    /// Hands finished pages to the disk once there are enough of them.
    fn drain(&mut self, disk: &dyn Disk, at_least: usize) -> Result<(), StoreError> {
        if self.out.bytes.len() < at_least {
            return Ok(());
        }
        disk.append(&self.name, &self.out.bytes)?;
        self.unsynced += self.out.bytes.len();
        self.out.bytes.clear();
        if self.unsynced >= SYNC_EVERY {
            disk.sync(&self.name)?;
            self.unsynced = 0;
        }
        Ok(())
    }

    fn finish(mut self, disk: &dyn Disk) -> Result<Run, StoreError> {
        let builders = [
            std::mem::replace(&mut self.transfers, Builder::new(TRANSFERS)),
            std::mem::replace(&mut self.movements, Builder::new(MOVEMENTS)),
            std::mem::replace(&mut self.accounts, Builder::new(ACCOUNTS)),
        ];
        let filter = std::mem::replace(&mut self.filter, FilterBuilder::new(TRANSFERS.key));
        let [transfers, movements, accounts] = builders.map(|b| b.finish(&mut self.out));
        let filter = filter.finish(&mut self.out);
        self.drain(disk, 0)?;
        disk.sync(&self.name)?;
        let (least, greatest) = self.range.unwrap_or(([u8::MAX; 16], [0; 16]));
        Ok(Run {
            id: self.id,
            pages: self.out.pages,
            transfers,
            filter,
            movements,
            accounts,
            least,
            greatest,
        })
    }
}

/// A run being written.
pub(crate) struct Job {
    source: Source,
    writer: Writer,
}

enum Source {
    /// From a stretch the book has frozen, a table at a time.
    Frozen(Arc<Segment>, Order),
    /// From older runs, oldest first.
    Runs {
        inputs: Vec<Run>,
        table: Table,
        rows: Option<Merged>,
    },
    Done,
}

/// The rows of a table still to be written, last first.
enum Order {
    Start,
    Transfers(Vec<TransferId>),
    Movements(Vec<(AccountId, usize)>),
    Touched,
    Accounts(Vec<AccountId>),
}

impl Job {
    /// Writes out a stretch: its transfers and movements, or its accounts.
    pub(crate) fn frozen(id: u64, stretch: Arc<Segment>, first: Table) -> Job {
        let start = match first {
            Table::Accounts => Order::Touched,
            _ => Order::Start,
        };
        Job {
            source: Source::Frozen(stretch, start),
            writer: Writer::new(id),
        }
    }

    /// Writes several runs as one, all of history or all of accounts.
    pub(crate) fn merge(id: u64, inputs: Vec<Run>, first: Table) -> Job {
        Job {
            source: Source::Runs {
                inputs,
                table: first,
                rows: None,
            },
            writer: Writer::new(id),
        }
    }

    /// Writes up to `rows` rows. True once there are none left.
    pub(crate) fn step(&mut self, mut rows: u64, disk: &dyn Disk) -> Result<bool, StoreError> {
        while rows > 0 && !matches!(self.source, Source::Done) {
            match &mut self.source {
                Source::Frozen(stretch, order) => {
                    if write_frozen(stretch, order, &mut rows, &mut self.writer) {
                        self.source = Source::Done;
                    }
                }
                Source::Runs {
                    inputs,
                    table,
                    rows: merged,
                } => {
                    let from = match merged {
                        Some(from) => from,
                        None => merged.insert(Merged::new(*table, inputs.iter(), disk)?),
                    };
                    while rows > 0
                        && let Some((key, value)) = from.row()
                    {
                        self.writer.push(*table, key, value);
                        from.next(disk)?;
                        self.writer.drain(disk, CHUNK)?;
                        rows -= 1;
                    }
                    if from.row().is_none() {
                        *merged = None;
                        match table {
                            Table::Transfers => *table = Table::Movements,
                            Table::Movements | Table::Accounts => self.source = Source::Done,
                        }
                    }
                }
                Source::Done => {}
            }
            self.writer.drain(disk, CHUNK)?;
        }
        Ok(matches!(self.source, Source::Done))
    }

    /// Makes the run durable.
    pub(crate) fn finish(self, disk: &dyn Disk) -> Result<Run, StoreError> {
        self.writer.finish(disk)
    }
}

/// Writes rows of the table `order` is at. True once there are none in any.
fn write_frozen(segment: &Segment, order: &mut Order, rows: &mut u64, writer: &mut Writer) -> bool {
    // Each table is sorted when it is reached, so that no one step sorts
    // them all.
    let next = match order {
        Order::Start => {
            let mut ids: Vec<TransferId> = segment.transfers.keys().copied().collect();
            ids.sort_unstable_by(|a, b| b.cmp(a));
            Order::Transfers(ids)
        }
        Order::Transfers(ids) => {
            while *rows > 0
                && let Some(id) = ids.pop()
            {
                let settled = segment.standing(&segment.transfers[&id]);
                writer.push(
                    Table::Transfers,
                    &id.0.to_be_bytes(),
                    &settled_bytes(&settled),
                );
                *rows -= 1;
            }
            if !ids.is_empty() {
                return false;
            }
            let mut threads: Vec<(AccountId, usize)> = segment
                .history
                .iter()
                .enumerate()
                .flat_map(|(at, p)| [(p.debit, at), (p.credit, at)])
                .collect();
            threads.sort_unstable_by(|a, b| b.cmp(a));
            Order::Movements(threads)
        }
        Order::Movements(threads) => {
            while *rows > 0
                && let Some((account, at)) = threads.pop()
            {
                writer.push(
                    Table::Movements,
                    &movement_key(account, segment.base + at as u64),
                    &movement_bytes(account, &segment.history[at]),
                );
                *rows -= 1;
            }
            return threads.is_empty();
        }
        Order::Touched => {
            let touched = segment.touched.iter().flat_map(HashMap::keys);
            let mut ids: Vec<AccountId> = touched.copied().collect();
            ids.sort_unstable_by(|a, b| b.cmp(a));
            Order::Accounts(ids)
        }
        Order::Accounts(ids) => {
            while *rows > 0
                && let Some(id) = ids.pop()
            {
                let account = &segment.touched.as_ref().expect("it has the id")[&id];
                writer.push(
                    Table::Accounts,
                    &id.0.to_be_bytes(),
                    &account_bytes(account),
                );
                *rows -= 1;
            }
            return ids.is_empty();
        }
    };
    *order = next;
    false
}

// --- rows -----------------------------------------------------------------

/// Where one account's movement is kept. Movements of one account lie side
/// by side, oldest first.
pub(crate) fn movement_key(account: AccountId, place: u64) -> [u8; 24] {
    let mut key = [0; 24];
    key[..16].copy_from_slice(&account.0.to_be_bytes());
    key[16..].copy_from_slice(&place.to_be_bytes());
    key
}

pub(crate) fn settled_bytes(settled: &Settled) -> Vec<u8> {
    let mut w = W(Vec::with_capacity(TRANSFERS.value));
    write_transfer(&mut w, &settled.transfer);
    w.u8(match settled.state {
        None => 0,
        Some(PendingState::Open) => 1,
        Some(PendingState::Posted) => 2,
        Some(PendingState::Voided) => 3,
        Some(PendingState::Expired) => 4,
    });
    w.0
}

/// Everything about a transfer but its identifier.
pub(crate) fn write_transfer(w: &mut W, t: &Transfer) {
    w.u128(t.debit.0);
    w.u128(t.credit.0);
    w.u128(t.amount);
    w.u128(t.pending_id.map_or(0, |p| p.0));
    w.u128(t.user_data);
    w.u32(t.ledger.0);
    w.u16(t.code);
    w.u8(u8::from(t.flags.linked)
        | u8::from(t.flags.pending) << 1
        | u8::from(t.flags.post_pending) << 2
        | u8::from(t.flags.void_pending) << 3);
    w.u64(t.timeout);
    w.u32(t.effective);
    w.u64(t.timestamp);
}

pub(crate) fn read_transfer(id: TransferId, r: &mut R<'_>) -> Option<Transfer> {
    let debit = AccountId(r.u128()?);
    let credit = AccountId(r.u128()?);
    let amount = r.u128()?;
    let pending = r.u128()?;
    let user_data = r.u128()?;
    let ledger = Ledger(r.u32()?);
    let code = r.u16()?;
    let flags = r.u8()?;
    Some(Transfer {
        id,
        debit,
        credit,
        amount,
        pending_id: (pending != 0).then_some(TransferId(pending)),
        ledger,
        code,
        flags: TransferFlags {
            linked: flags & 1 != 0,
            pending: flags & 2 != 0,
            post_pending: flags & 4 != 0,
            void_pending: flags & 8 != 0,
        },
        timeout: r.u64()?,
        effective: r.u32()?,
        user_data,
        timestamp: r.u64()?,
    })
}

/// Reads a row back. It has passed its digest, so it is what was written.
pub(crate) fn settled((key, value): (&[u8], &[u8])) -> Settled {
    let read = || {
        let mut r = R(value);
        let transfer = read_transfer(TransferId(wide(key)), &mut r)?;
        let state = match r.u8()? {
            1 => Some(PendingState::Open),
            2 => Some(PendingState::Posted),
            3 => Some(PendingState::Voided),
            4 => Some(PendingState::Expired),
            _ => None,
        };
        Some(Settled { transfer, state })
    };
    read().expect("a row has all its bytes")
}

pub(crate) fn movement_bytes(account: AccountId, p: &Posting) -> Vec<u8> {
    let credited = p.credit == account;
    let mut w = W(Vec::with_capacity(MOVEMENTS.value));
    w.u128(p.transfer.0);
    w.u128(if credited { p.debit.0 } else { p.credit.0 });
    w.u128(p.amount);
    w.u8(u8::from(credited));
    w.u32(p.effective);
    w.u64(p.timestamp);
    w.0
}

pub(crate) fn movement((key, value): (&[u8], &[u8])) -> (AccountId, Posting) {
    let read = || {
        let account = AccountId(wide(&key[..16]));
        let mut r = R(value);
        let transfer = TransferId(r.u128()?);
        let other = AccountId(r.u128()?);
        let amount = r.u128()?;
        let (debit, credit) = if r.u8()? == 1 {
            (other, account)
        } else {
            (account, other)
        };
        let posting = Posting {
            transfer,
            debit,
            credit,
            amount,
            effective: r.u32()?,
            timestamp: r.u64()?,
        };
        Some((account, posting))
    };
    read().expect("a row has all its bytes")
}

pub(crate) fn account_bytes(a: &Account) -> Vec<u8> {
    let mut w = W(Vec::with_capacity(ACCOUNTS.value));
    w.u32(a.cell.0);
    w.u32(a.ledger.0);
    w.u16(a.code);
    w.u8(u8::from(a.flags.debits_must_not_exceed_credits)
        | u8::from(a.flags.credits_must_not_exceed_debits) << 1);
    w.u128(a.debits_pending);
    w.u128(a.debits_posted);
    w.u128(a.credits_pending);
    w.u128(a.credits_posted);
    w.u64(a.timestamp);
    w.u64(a.latest);
    w.0
}

pub(crate) fn account((key, value): (&[u8], &[u8])) -> Account {
    let read = || {
        let mut r = R(value);
        let mut a = Account::new(
            AccountId(wide(key)),
            CellId(r.u32()?),
            Ledger(r.u32()?),
            r.u16()?,
        );
        let flags = r.u8()?;
        a.flags = AccountFlags {
            debits_must_not_exceed_credits: flags & 1 != 0,
            credits_must_not_exceed_debits: flags & 2 != 0,
        };
        a.debits_pending = r.u128()?;
        a.debits_posted = r.u128()?;
        a.credits_pending = r.u128()?;
        a.credits_posted = r.u128()?;
        a.timestamp = r.u64()?;
        a.latest = r.u64()?;
        Some(a)
    };
    read().expect("a row has all its bytes")
}

fn wide(key: &[u8]) -> u128 {
    u128::from_be_bytes(key.try_into().expect("sixteen bytes"))
}
