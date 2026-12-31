//! A run: one stretch of settled history, sorted, in one file.
//!
//! It holds transfers by identifier with a filter over them, movements by
//! account and age, or the accounts that changed. A movement knows the place
//! of the one before it, and a run which places it holds, so reading an
//! account's past skips the runs that have none of it.

use std::cmp::Reverse;
use std::sync::Arc;

use laicai_core::share::shared;
use laicai_core::{AccountId, CellId, Digest, TransferId};

use super::StoreError;
use super::disk::Disk;
use super::tree::{
    Builder, Cursor, FilterBuilder, Output, PAGE, Page, Pages, Root, Sweep, is_meant,
};
use crate::book::Posting;
use crate::model::{Account, AccountFlags, Ledger, PendingState, Transfer, TransferFlags};
use crate::packed::{Field, Layout, Per};
use crate::stretch::{Segment, Settled, Spelled, narrow as row_number, wide};

/// Transfers by identifier.
const TRANSFERS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(16, Per::Row), // debit
        Field::new(16, Per::Row), // credit
        Field::new(16, Per::Row), // amount
        Field::new(16, Per::Row), // the reservation it is about
        Field::new(16, Per::Row), // the caller's own
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
        Field::new(8, Per::Row),  // timeout
        Field::new(4, Per::Row),  // effective
        Field::new(8, Per::Row),  // timestamp
        Field::new(1, Per::Row),  // how it ended
    ],
};
/// Movements by account and place in history.
const MOVEMENTS: Layout = Layout {
    keys: 2,
    fields: &[
        Field::new(16, Per::Thread), // account
        Field::new(8, Per::Row),     // place
        Field::new(16, Per::Placed), // transfer
        Field::new(16, Per::Row),    // the other account
        Field::new(16, Per::Row),    // amount
        Field::new(1, Per::Row),     // whether the account was credited
        Field::new(4, Per::Row),     // effective
        Field::new(8, Per::Placed),  // timestamp
        Field::new(8, Per::Thread),  // one more than the place of the one before
    ],
};
/// Accounts by identifier.
const ACCOUNTS: Layout = Layout {
    keys: 1,
    fields: &[
        Field::new(16, Per::Row), // identifier
        Field::new(4, Per::Row),  // cell
        Field::new(4, Per::Row),  // ledger
        Field::new(2, Per::Row),  // code
        Field::new(1, Per::Row),  // flags
        Field::new(16, Per::Row), // debits pending
        Field::new(16, Per::Row), // debits posted
        Field::new(16, Per::Row), // credits pending
        Field::new(16, Per::Row), // credits posted
        Field::new(8, Per::Row),  // timestamp
        Field::new(8, Per::Row),  // one more than the place of the last movement
    ],
};
/// Bytes of a transfer's identifier in a filter.
pub(crate) const ID: usize = 16;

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

/// The run whose file this is, if it is one's.
pub(crate) fn number(file: &str) -> Option<u64> {
    let id = u64::from_str_radix(file.strip_prefix("run-")?, 16).ok()?;
    (name(id) == file).then_some(id)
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
    pub(crate) fn cursor(self, run: &Run, sweep: Sweep) -> Cursor {
        let root = match self {
            Table::Transfers => run.transfers,
            Table::Movements => run.movements,
            Table::Accounts => run.accounts,
        };
        Cursor::new(self.layout(), root, sweep)
    }

    /// Of how many numbers a row's key is.
    pub(crate) fn keys(self) -> usize {
        self.layout().keys
    }

    fn layout(self) -> &'static Layout {
        match self {
            Table::Transfers => &TRANSFERS,
            Table::Movements => &MOVEMENTS,
            Table::Accounts => &ACCOUNTS,
        }
    }
}

/// Reads one table of several runs as if they were one. Where two have a
/// row under the same key, as happens with accounts, the newer run's counts.
pub(crate) struct Merged {
    table: Table,
    /// Oldest first.
    runs: Vec<(u64, Cursor)>,
    /// The key each of them is at.
    keys: Vec<Option<Key>>,
    /// The run whose row is next.
    at: Option<usize>,
    /// The least key any other run is at: until the run at hand gets there,
    /// nobody else need be asked.
    until: Option<Key>,
    /// Rows gone past.
    read: u64,
}

/// The numbers a row is sorted by, if need be with a zero after them.
type Key = [u128; 2];

fn key(table: Table, row: &[u128]) -> Key {
    let second = row[1..table.keys()].first();
    [row[0], second.copied().unwrap_or_default()]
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
        key: &[u128],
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
            table,
            runs: runs
                .map(|run| (run.id, table.cursor(run, Sweep::All)))
                .collect(),
            keys: Vec::new(),
            at: None,
            until: None,
            read: 0,
        };
        for (run, cursor) in &mut merged.runs {
            start(cursor, &Direct { disk, run: *run })?;
            merged.keys.push(cursor.row().map(|row| key(table, row)));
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
    pub(crate) fn row(&self) -> Option<&[u128]> {
        self.runs[self.at?].1.row()
    }

    fn advance(&mut self, run: usize, disk: &dyn Disk) -> Result<(), StoreError> {
        let (id, cursor) = &mut self.runs[run];
        cursor.next(&Direct { disk, run: *id })?;
        self.read += 1;
        self.keys[run] = cursor.row().map(|row| key(self.table, row));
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

/// Where in history a movement is.
pub(crate) fn place(row: &[u128]) -> u64 {
    u64::try_from(row[1]).expect("it was written as eight bytes")
}

/// Every account that `runs` hold, given oldest first, as the newest of them
/// to have it says, in order. As many as `readers` threads each read a range
/// of identifiers at a time, and that is how they come back.
pub(crate) fn accounts<T: Send>(
    runs: &[Run],
    readers: usize,
    disk: &dyn Disk,
    keep: impl Fn(Account) -> T + Sync,
) -> Result<Vec<Vec<T>>, StoreError> {
    let Some(largest) = runs.iter().max_by_key(|run| run.accounts.rows) else {
        return Ok(Vec::new());
    };
    let pages = Direct {
        disk,
        run: largest.id,
    };
    // More ranges than readers, for they are not equally quick.
    let parts = if readers > 1 { 4 * readers } else { 1 };
    let bounds = Table::Accounts
        .cursor(largest, Sweep::Some)
        .divide(parts, &pages)?;
    let read = |part: usize| {
        let from = part.checked_sub(1).map_or(&[0][..], |at| &bounds[at]);
        let mut rows = Merged::from(Table::Accounts, runs.iter(), from, disk)?;
        let share = usize::try_from(largest.accounts.rows).unwrap_or_default() / (bounds.len() + 1);
        let mut some = Vec::with_capacity(share + share / 4);
        while let Some(row) = rows.row()
            && bounds.get(part).is_none_or(|end| row[0] < end[0])
        {
            some.push(keep(account(row)));
            rows.next(disk)?;
        }
        Ok(some)
    };
    let ranges = (0..=bounds.len()).collect();
    shared(ranges, readers, read).into_iter().collect()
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
            transfers: Builder::new(&TRANSFERS),
            filter: FilterBuilder::new(ID),
            movements: Builder::new(&MOVEMENTS),
            accounts: Builder::new(&ACCOUNTS),
            range: (u128::MAX, 0),
        }
    }

    fn push(&mut self, table: Table, row: &[u128]) {
        let out = &mut self.out;
        let ranged = match table {
            Table::Transfers => {
                self.filter.push(&row[0].to_be_bytes(), out);
                self.transfers.push(row, out);
                row[0]
            }
            Table::Movements => {
                self.movements.push(row, out);
                row[1]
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
            std::mem::replace(&mut self.transfers, Builder::new(&TRANSFERS)),
            std::mem::replace(&mut self.movements, Builder::new(&MOVEMENTS)),
            std::mem::replace(&mut self.accounts, Builder::new(&ACCOUNTS)),
        ];
        let filter = std::mem::replace(&mut self.filter, FilterBuilder::new(ID));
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

/// Sorting a stretch takes as long as writing one in so many of its rows.
const SORTING: usize = 4;

/// A run being written.
pub(crate) struct Job {
    source: Source,
    writer: Writer,
    /// The rows there are to read, and those it has.
    rows: u64,
    read: u64,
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
    /// With each its place in the stretch and the row of its transfer.
    Movements(Vec<(AccountId, u32, u32)>),
    Accounts(Vec<Account>),
}

impl Job {
    /// Writes out one table of a stretch.
    pub(crate) fn frozen(id: u64, stretch: Arc<Segment>, table: Table) -> Job {
        Job {
            rows: Job::rows(&stretch, table),
            read: 0,
            source: Source::Frozen(stretch, Order::Start(table)),
            writer: Writer::new(id),
        }
    }

    /// Writes several runs of a table as one.
    pub(crate) fn merge(id: u64, inputs: Vec<Run>, table: Table) -> Job {
        let rows = |run: &Run| run.transfers.rows + run.movements.rows + run.accounts.rows;
        Job {
            rows: inputs.iter().map(rows).sum(),
            read: 0,
            source: Source::Runs {
                inputs,
                table,
                rows: None,
            },
            writer: Writer::new(id),
        }
    }

    /// The rows it reads, or a few more, and what sorting them counts for.
    fn rows(stretch: &Segment, table: Table) -> u64 {
        let rows = match table {
            Table::Transfers => stretch.len(),
            Table::Movements => 2 * stretch.moved(),
            Table::Accounts => stretch.accounts.len(),
        };
        (rows + rows / SORTING) as u64
    }

    /// The share of its rows that it has read, of `whole`.
    pub(crate) fn read(&self, whole: u64) -> u64 {
        let share = u128::from(self.read) * u128::from(whole) / u128::from(self.rows.max(1));
        u64::try_from(share).unwrap_or(whole).min(whole)
    }

    /// Writes up to `rows` rows. True once there are none left.
    pub(crate) fn step(&mut self, mut rows: u64, disk: &dyn Disk) -> Result<bool, StoreError> {
        while rows > 0 && !matches!(self.source, Source::Done) {
            match &mut self.source {
                Source::Frozen(stretch, order) => {
                    if let Order::Start(_) = order {
                        self.read = self.rows / (SORTING as u64 + 1);
                    }
                    let before = rows;
                    let done = write_frozen(stretch, order, &mut rows, &mut self.writer);
                    self.read += before - rows;
                    if done {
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
                        && let Some(row) = from.row()
                    {
                        self.writer.push(*table, row);
                        from.next(disk)?;
                        self.writer.drain(disk, CHUNK)?;
                        rows -= 1;
                    }
                    self.read = from.read;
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
    match order {
        Order::Start(Table::Transfers) => {
            let mut all: Vec<Settled> = segment.settled(&Spelled).collect();
            all.sort_unstable_by_key(|s| Reverse(s.transfer.id));
            *order = Order::Transfers(all);
            false
        }
        Order::Start(Table::Movements) => {
            let mut threads: Vec<(AccountId, u32, u32)> = Vec::with_capacity(2 * segment.moved());
            for at in 0..segment.moved() {
                let by = segment.mover(at);
                let [debit, credit] = segment.between(by);
                let (at, by) = (row_number(at), row_number(by));
                threads.extend([(debit, at, by), (credit, at, by)]);
            }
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
                writer.push(Table::Transfers, &settled_row(&settled));
            }
            all.is_empty()
        }
        Order::Movements(all) => {
            for (account, at, by) in taken(all, rows) {
                let (posting, before) = segment.movement(wide(by), &Spelled);
                let before = before[usize::from(posting.credit == account)];
                let place = segment.base + u64::from(at);
                let row = movement_row(account, place, &posting, before);
                writer.push(Table::Movements, &row);
            }
            all.is_empty()
        }
        Order::Accounts(all) => {
            for account in taken(all, rows) {
                writer.push(Table::Accounts, &account_row(&account));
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

/// Everything about a transfer, in the order of [`TRANSFERS`], where how it
/// ended comes after it.
pub(crate) fn transfer_row(t: &Transfer) -> [u128; 12] {
    let flags = u8::from(t.flags.linked)
        | u8::from(t.flags.pending) << 1
        | u8::from(t.flags.post_pending) << 2
        | u8::from(t.flags.void_pending) << 3;
    [
        t.id.0,
        t.debit.0,
        t.credit.0,
        t.amount,
        t.pending_id.map_or(0, |p| p.0),
        t.user_data,
        t.ledger.0.into(),
        t.code.into(),
        flags.into(),
        t.timeout.into(),
        t.effective.into(),
        t.timestamp.into(),
    ]
}

/// A transfer from what [`transfer_row`] made of it, or `None` if nothing
/// it makes looks like that.
pub(crate) fn transfer(row: &[u128]) -> Option<Transfer> {
    let [
        id,
        debit,
        credit,
        amount,
        pending,
        user_data,
        ledger,
        code,
        flags,
        timeout,
        effective,
        timestamp,
    ] = *row.first_chunk()?;
    Some(Transfer {
        id: TransferId(id),
        debit: AccountId(debit),
        credit: AccountId(credit),
        amount,
        pending_id: (pending != 0).then_some(TransferId(pending)),
        ledger: Ledger(narrow(ledger)?),
        code: narrow(code)?,
        flags: TransferFlags {
            linked: flags & 1 != 0,
            pending: flags & 2 != 0,
            post_pending: flags & 4 != 0,
            void_pending: flags & 8 != 0,
        },
        timeout: narrow(timeout)?,
        effective: narrow(effective)?,
        user_data,
        timestamp: narrow(timestamp)?,
    })
}

fn narrow<T: TryFrom<u128>>(number: u128) -> Option<T> {
    number.try_into().ok()
}

pub(crate) fn settled_row(settled: &Settled) -> [u128; 13] {
    let mut row = [0; 13];
    row[..12].copy_from_slice(&transfer_row(&settled.transfer));
    row[12] = match settled.state {
        None => 0,
        Some(PendingState::Open) => 1,
        Some(PendingState::Posted) => 2,
        Some(PendingState::Voided) => 3,
        Some(PendingState::Expired) => 4,
    };
    row
}

/// Reads a row back. It has passed its digest, so it is what was written.
pub(crate) fn settled(row: &[u128]) -> Settled {
    let state = match row[12] {
        1 => Some(PendingState::Open),
        2 => Some(PendingState::Posted),
        3 => Some(PendingState::Voided),
        4 => Some(PendingState::Expired),
        _ => None,
    };
    let transfer = transfer(row).expect(WRITTEN);
    Settled { transfer, state }
}

const WRITTEN: &str = "a row holds what was written";

/// Movements of one account lie side by side, oldest first. `before` is one
/// more than the place of the account's movement before this one.
pub(crate) fn movement_row(account: AccountId, place: u64, p: &Posting, before: u64) -> [u128; 9] {
    let credited = p.credit == account;
    [
        account.0,
        place.into(),
        p.transfer.0,
        if credited { p.debit.0 } else { p.credit.0 },
        p.amount,
        credited.into(),
        p.effective.into(),
        p.timestamp.into(),
        before.into(),
    ]
}

/// The movement in a row, whose it is, and what [`movement_row`] was told
/// came before it.
pub(crate) fn movement(row: &[u128]) -> (AccountId, Posting, u64) {
    let read = || {
        let [
            account,
            _,
            transfer,
            other,
            amount,
            credited,
            effective,
            timestamp,
            before,
        ] = *row.first_chunk()?;
        let (account, other) = (AccountId(account), AccountId(other));
        let (debit, credit) = if credited == 1 {
            (other, account)
        } else {
            (account, other)
        };
        let posting = Posting {
            transfer: TransferId(transfer),
            debit,
            credit,
            amount,
            effective: narrow(effective)?,
            timestamp: narrow(timestamp)?,
        };
        Some((account, posting, narrow(before)?))
    };
    read().expect(WRITTEN)
}

fn account_row(a: &Account) -> [u128; 11] {
    let flags = u8::from(a.flags.debits_must_not_exceed_credits)
        | u8::from(a.flags.credits_must_not_exceed_debits) << 1;
    [
        a.id.0,
        a.cell.0.into(),
        a.ledger.0.into(),
        a.code.into(),
        flags.into(),
        a.debits_pending,
        a.debits_posted,
        a.credits_pending,
        a.credits_posted,
        a.timestamp.into(),
        a.latest.into(),
    ]
}

pub(crate) fn account(row: &[u128]) -> Account {
    let read = || {
        let [
            id,
            cell,
            ledger,
            code,
            flags,
            debits_pending,
            debits_posted,
            credits_pending,
            credits_posted,
            timestamp,
            latest,
        ] = *row.first_chunk()?;
        let mut a = Account::new(
            AccountId(id),
            CellId(narrow(cell)?),
            Ledger(narrow(ledger)?),
            narrow(code)?,
        );
        a.flags = AccountFlags {
            debits_must_not_exceed_credits: flags & 1 != 0,
            credits_must_not_exceed_debits: flags & 2 != 0,
        };
        a.debits_pending = debits_pending;
        a.debits_posted = debits_posted;
        a.credits_pending = credits_pending;
        a.credits_posted = credits_posted;
        a.timestamp = narrow(timestamp)?;
        a.latest = narrow(latest)?;
        Some(a)
    };
    read().expect(WRITTEN)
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
            writer.push(Table::Accounts, &account_row(&account));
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
                let ranges = accounts(&runs, readers, &disk, |a| a).unwrap();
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
            assert!(accounts(&runs, 4, &disk, |a| a).is_err(), "part {part}");
            flip();
        }
        assert!(accounts(&runs, 4, &disk, |a| a).is_ok());
    }
}
