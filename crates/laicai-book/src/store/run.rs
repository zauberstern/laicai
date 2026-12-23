//! A run: one stretch of settled history, sorted, in one file.
//!
//! It holds one table: transfers by identifier with a filter over them,
//! movements by account and age, or the accounts that changed with what they
//! had become. A run is written either from a stretch the book has let go of
//! or by merging older runs, a bounded number of rows at a time.
//!
//! A movement knows the place in history of the one before it for the same
//! account, and a run of movements knows which places it holds. So whoever
//! reads an account's past goes from run to run without asking those that
//! have none of it.

use std::cmp::Reverse;
use std::sync::Arc;

use laicai_core::{AccountId, CellId, Digest, TransferId};

use super::StoreError;
use super::disk::Disk;
use super::tree::{
    Builder, Cursor, FilterBuilder, Output, PAGE, Page, Pages, Root, Shape, is_meant,
};
use crate::book::{Posting, Segment, Settled};
use crate::journal::{R, W};
use crate::model::{Account, AccountFlags, Ledger, PendingState, Transfer, TransferFlags};
use crate::packed::{Layout, Per};

/// Transfers by identifier.
pub(crate) const TRANSFERS: Shape = Shape {
    key: 16,
    row: &Layout::of(
        &Layout::list(
            [
                (16, Per::Row), // identifier
                (16, Per::Row), // debit
                (16, Per::Row), // credit
                (16, Per::Row), // amount
                (16, Per::Row), // reservation it is about
                (16, Per::Row), // the caller's own
                (4, Per::Row),  // ledger
                (2, Per::Row),  // code
                (1, Per::Row),  // flags
                (8, Per::Row),  // timeout
                (4, Per::Row),  // effective
                (8, Per::Row),  // timestamp
                (1, Per::Row),  // how it ended
            ],
            1,
        ),
        false,
    ),
};
/// Movements by account and place in history.
pub(crate) const MOVEMENTS: Shape = Shape {
    key: 24,
    row: &Layout::of(
        &Layout::list(
            [
                (16, Per::Thread), // account
                (8, Per::Row),     // place
                (16, Per::Placed), // transfer
                (16, Per::Row),    // other account
                (16, Per::Row),    // amount
                (1, Per::Row),     // side
                (4, Per::Row),     // effective
                (8, Per::Placed),  // timestamp
                (8, Per::Thread),  // the one before
            ],
            2,
        ),
        true,
    ),
};
/// Accounts by identifier.
pub(crate) const ACCOUNTS: Shape = Shape {
    key: 16,
    row: &Layout::of(
        &Layout::list(
            [
                (16, Per::Row), // identifier
                (4, Per::Row),  // cell
                (4, Per::Row),  // ledger
                (2, Per::Row),  // code
                (1, Per::Row),  // flags
                (16, Per::Row), // debits pending
                (16, Per::Row), // debits posted
                (16, Per::Row), // credits pending
                (16, Per::Row), // credits posted
                (8, Per::Row),  // timestamp
                (8, Per::Row),  // latest movement
            ],
            1,
        ),
        false,
    ),
};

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
    /// Over the identifiers of its transfers.
    pub(crate) filter: Root,
    pub(crate) movements: Root,
    pub(crate) accounts: Root,
    /// The range its transfers' identifiers lie in, or its movements'
    /// places, of which it then has every one.
    pub(crate) least: u128,
    pub(crate) greatest: u128,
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

impl Direct<'_> {
    fn read(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
        let mut page = [0; PAGE];
        self.disk
            .read(&name(self.run), at * PAGE as u64, &mut page)?;
        if is_meant(&page, digest) {
            Ok(page.into())
        } else {
            Err(self.damaged(at))
        }
    }
}

impl Pages for Direct<'_> {
    fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
        self.read(at, digest)
    }

    fn damaged(&self, at: u64) -> StoreError {
        let file = name(self.run);
        StoreError::Damaged { file, page: at }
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
    /// The key each of them is at.
    keys: Vec<Option<Key>>,
    /// The run whose row is next.
    at: Option<usize>,
    /// The least key any other run is at: until the run at hand gets there,
    /// nobody else need be asked.
    until: Option<Key>,
}

/// A key as numbers, which compare faster than bytes and in the same order.
type Key = (u128, u64);

fn number(key: &[u8]) -> Key {
    let (head, tail) = key.split_at(16);
    let tail = tail.try_into().map_or(0, u64::from_be_bytes);
    (wide(head), tail)
}

impl Merged {
    /// At the first row of `runs`, which are given oldest first.
    pub(crate) fn new<'a>(
        table: Table,
        runs: impl Iterator<Item = &'a Run>,
        disk: &dyn Disk,
    ) -> Result<Merged, StoreError> {
        Merged::starting(table, runs, disk, |cursor, pages| cursor.first(pages))
    }

    /// The same, but at the first row whose key is `key` or greater.
    fn from<'a>(
        table: Table,
        runs: impl Iterator<Item = &'a Run>,
        key: &[u8],
        disk: &dyn Disk,
    ) -> Result<Merged, StoreError> {
        Merged::starting(table, runs, disk, |cursor, pages| {
            cursor.at_least(key, pages)
        })
    }

    fn starting<'a>(
        table: Table,
        runs: impl Iterator<Item = &'a Run>,
        disk: &dyn Disk,
        start: impl Fn(&mut Cursor, &Direct<'_>) -> Result<(), StoreError>,
    ) -> Result<Merged, StoreError> {
        let mut merged = Merged {
            runs: runs.map(|run| (run.id, table.cursor(run))).collect(),
            keys: Vec::new(),
            at: None,
            until: None,
        };
        for (run, cursor) in &mut merged.runs {
            start(cursor, &Direct { disk, run: *run })?;
            merged.keys.push(cursor.row().map(|(key, _)| number(key)));
        }
        merged.choose();
        Ok(merged)
    }

    fn choose(&mut self) {
        let mut least: Option<(usize, Key)> = None;
        self.until = None;
        for (i, key) in self.keys.iter().enumerate() {
            let Some(key) = *key else {
                continue;
            };
            if least.is_none_or(|(_, other)| key <= other) {
                self.until = least.map(|(_, key)| key);
                least = Some((i, key));
            } else if self.until.is_none_or(|other| key < other) {
                self.until = Some(key);
            }
        }
        self.at = least.map(|(i, _)| i);
    }

    /// The row next in order.
    pub(crate) fn row(&self) -> Option<(&[u8], &[u8])> {
        self.runs[self.at?].1.row()
    }

    /// The same, key and value in one.
    fn whole(&self) -> Option<&[u8]> {
        self.runs[self.at?].1.whole()
    }

    fn advance(&mut self, run: usize, disk: &dyn Disk) -> Result<(), StoreError> {
        let (id, cursor) = &mut self.runs[run];
        cursor.next(&Direct { disk, run: *id })?;
        self.keys[run] = cursor.row().map(|(key, _)| number(key));
        Ok(())
    }

    /// Goes on, past every row with the same key.
    pub(crate) fn next(&mut self, disk: &dyn Disk) -> Result<(), StoreError> {
        let Some(at) = self.at else {
            return Ok(());
        };
        let key = self.keys[at];
        if key == self.until {
            for older in 0..at {
                if self.keys[older] == key {
                    self.advance(older, disk)?;
                }
            }
        }
        self.advance(at, disk)?;
        let is_least = |key| self.until.is_none_or(|until| key < until);
        if !self.keys[at].is_some_and(is_least) {
            self.choose();
        }
        Ok(())
    }
}

/// Every account that `runs` hold, given oldest first, as the newest of them
/// to have it says, in order. Each of `readers` threads reads a range of
/// identifiers, and they come back a range at a time.
pub(crate) fn accounts(
    runs: &[Run],
    readers: usize,
    disk: &dyn Disk,
) -> Result<Vec<Vec<Account>>, StoreError> {
    let Some(largest) = runs.iter().max_by_key(|run| run.accounts.rows) else {
        return Ok(Vec::new());
    };
    let pages = Direct {
        disk,
        run: largest.id,
    };
    let bounds = Table::Accounts.cursor(largest).divide(readers, &pages)?;
    let read = |part: usize| {
        let from = part
            .checked_sub(1)
            .map_or(&[0; ACCOUNTS.key][..], |at| &bounds[at]);
        let mut rows = Merged::from(Table::Accounts, runs.iter(), from, disk)?;
        let mut some = Vec::new();
        while let Some(row) = rows.row()
            && bounds.get(part).is_none_or(|end| row.0 < end.as_slice())
        {
            some.push(account(row));
            rows.next(disk)?;
        }
        Ok(some)
    };
    if bounds.is_empty() {
        return Ok(vec![read(0)?]);
    }
    std::thread::scope(|scope| {
        let read = &read;
        let readers: Vec<_> = (0..=bounds.len())
            .map(|part| scope.spawn(move || read(part)))
            .collect();
        let done = |reader: std::thread::ScopedJoinHandle<'_, _>| {
            reader.join().map_err(|_| StoreError::Poisoned)?
        };
        readers.into_iter().map(done).collect()
    })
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
    /// See [`Run::least`].
    range: (u128, u128),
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
            range: (u128::MAX, 0),
        }
    }

    fn push(&mut self, table: Table, row: &[u8]) {
        let out = &mut self.out;
        let ranged = match table {
            Table::Transfers => {
                let key = &row[..TRANSFERS.key];
                self.filter.push(key, out);
                self.transfers.push(row, out);
                wide(key)
            }
            Table::Movements => {
                self.movements.push(row, out);
                let (_, place) = number(&row[..MOVEMENTS.key]);
                u128::from(place)
            }
            Table::Accounts => return self.accounts.push(row, out),
        };
        let (least, greatest) = self.range;
        self.range = (least.min(ranged), greatest.max(ranged));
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
        let (least, greatest) = self.range;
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
    Start(Table),
    Transfers(Vec<Settled>),
    Movements(Vec<(AccountId, usize)>),
    Accounts(Vec<Account>),
}

impl Job {
    /// Writes out one table of a stretch.
    pub(crate) fn frozen(id: u64, stretch: Arc<Segment>, table: Table) -> Job {
        Job {
            source: Source::Frozen(stretch, Order::Start(table)),
            writer: Writer::new(id),
        }
    }

    /// Writes several runs of a table as one.
    pub(crate) fn merge(id: u64, inputs: Vec<Run>, table: Table) -> Job {
        Job {
            source: Source::Runs {
                inputs,
                table,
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
                        && let Some(row) = from.whole()
                    {
                        self.writer.push(*table, row);
                        from.next(disk)?;
                        self.writer.drain(disk, CHUNK)?;
                        rows -= 1;
                    }
                    if from.row().is_none() {
                        self.source = Source::Done;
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

/// Writes rows of the table `order` is at. True once there are none left.
fn write_frozen(segment: &Segment, order: &mut Order, rows: &mut u64, writer: &mut Writer) -> bool {
    // Used again for every row.
    let mut row = W(Vec::with_capacity(TRANSFERS.row.width()));
    match order {
        Order::Start(Table::Transfers) => {
            let mut all: Vec<Settled> = segment.settled().cloned().collect();
            all.sort_unstable_by_key(|s| Reverse(s.transfer.id));
            *order = Order::Transfers(all);
            false
        }
        Order::Start(Table::Movements) => {
            let postings = segment.postings().enumerate();
            let mut threads: Vec<(AccountId, usize)> = postings
                .flat_map(|(at, p)| [(p.debit, at), (p.credit, at)])
                .collect();
            threads.sort_unstable_by(|a, b| b.cmp(a));
            *order = Order::Movements(threads);
            false
        }
        Order::Start(Table::Accounts) => {
            let mut all = segment.accounts.clone();
            all.sort_unstable_by_key(|a| Reverse(a.id));
            *order = Order::Accounts(all);
            false
        }
        Order::Transfers(all) => {
            for settled in taken(all, rows) {
                row.0.clear();
                row.0
                    .extend_from_slice(&settled.transfer.id.0.to_be_bytes());
                write_settled(&mut row, &settled);
                writer.push(Table::Transfers, &row.0);
            }
            all.is_empty()
        }
        Order::Movements(all) => {
            for (account, at) in taken(all, rows) {
                row.0.clear();
                row.0
                    .extend_from_slice(&movement_key(account, segment.base + at as u64));
                write_movement(&mut row, account, segment.movement(at, account));
                writer.push(Table::Movements, &row.0);
            }
            all.is_empty()
        }
        Order::Accounts(all) => {
            for account in taken(all, rows) {
                row.0.clear();
                row.0.extend_from_slice(&account.id.0.to_be_bytes());
                write_account(&mut row, &account);
                writer.push(Table::Accounts, &row.0);
            }
            all.is_empty()
        }
    }
}

/// Takes rows off the end, a chunk's worth or as many as `rows` allows.
fn taken<T>(all: &mut Vec<T>, rows: &mut u64) -> impl Iterator<Item = T> {
    let some = usize::try_from(*rows).unwrap_or(usize::MAX);
    let some = some.min(all.len()).min(CHUNK / PAGE * 32);
    *rows -= some as u64;
    all.drain(all.len() - some..).rev()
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

pub(crate) fn write_settled(w: &mut W, settled: &Settled) {
    write_transfer(w, &settled.transfer);
    w.u8(match settled.state {
        None => 0,
        Some(PendingState::Open) => 1,
        Some(PendingState::Posted) => 2,
        Some(PendingState::Voided) => 3,
        Some(PendingState::Expired) => 4,
    });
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

/// `before` is one more than the place of the account's movement before.
pub(crate) fn write_movement(w: &mut W, account: AccountId, (p, before): (&Posting, u64)) {
    let credited = p.credit == account;
    w.u128(p.transfer.0);
    w.u128(if credited { p.debit.0 } else { p.credit.0 });
    w.u128(p.amount);
    w.u8(u8::from(credited));
    w.u32(p.effective);
    w.u64(p.timestamp);
    w.u64(before);
}

/// Where in history the movement before this one is; see [`write_movement`].
pub(crate) fn before((_, value): (&[u8], &[u8])) -> u64 {
    let before = value.last_chunk().expect("a row has all its bytes");
    u64::from_le_bytes(*before)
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

fn write_account(w: &mut W, a: &Account) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::disk::MemDisk;

    /// A run of every `step`th account up to `count`, each marked with the
    /// run's number.
    fn run(id: u64, count: u128, step: usize, disk: &MemDisk) -> Run {
        let mut writer = Writer::new(id);
        for n in (0..count).step_by(step) {
            let mut account = Account::new(AccountId(n), CellId(1), Ledger(1), 1);
            account.timestamp = id;
            let mut row = W(n.to_be_bytes().to_vec());
            write_account(&mut row, &account);
            writer.push(Table::Accounts, &row.0);
        }
        writer.finish(disk).unwrap()
    }

    #[test]
    fn however_many_read_the_accounts_they_read_the_same() {
        for count in [0, 1, 30, 3_000, 40_000] {
            let disk = MemDisk::default();
            let runs = [(0, 1), (1, 3), (2, 7)].map(|(id, step)| run(id, count, step, &disk));
            let newest = |n: u128| match n {
                n if n.is_multiple_of(7) => 2,
                n if n.is_multiple_of(3) => 1,
                _ => 0,
            };
            for readers in [1, 2, 3, 4, 16, 64] {
                let ranges = accounts(&runs, readers, &disk).unwrap();
                if count == 40_000 {
                    assert!(ranges.len() > readers / 2, "{} ranges", ranges.len());
                    let longest = ranges.iter().map(Vec::len).max().unwrap();
                    assert!(longest <= 4 * 40_000 / readers, "{longest} in one");
                }
                let read = ranges.into_iter().flatten();
                let found: Vec<_> = read.map(|a| (a.id.0, a.timestamp)).collect();
                let meant: Vec<_> = (0..count).map(|n| (n, newest(n))).collect();
                assert_eq!(found, meant, "{count} accounts, {readers} readers");
            }
        }
    }

    #[test]
    fn a_damaged_page_is_noticed_by_whoever_reads_it() {
        let disk = MemDisk::default();
        let runs = [run(0, 20_000, 1, &disk)];
        for part in 0..10 {
            let at = |files: &mut Vec<u8>| files.len() / 10 * part + 100;
            let flip = || {
                let mut files = disk.files();
                let bytes = files.files.get_mut(&name(0)).unwrap();
                let at = at(bytes);
                bytes[at] ^= 1;
            };
            flip();
            assert!(accounts(&runs, 4, &disk).is_err(), "part {part}");
            flip();
        }
        assert!(accounts(&runs, 4, &disk).is_ok());
    }
}
