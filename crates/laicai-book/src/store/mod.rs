//! Settled history, on the disk.
//!
//! The book in memory is small and changes; what is settled is large and
//! does not. This is the second half. It is a log-structured merge tree
//! (O'Neil et al., 1996) with nothing in it that depends on a clock or on
//! chance.
//!
//! **Runs.** After a fixed number of transfers the book lets go of what has
//! settled, and that becomes sorted runs: one of transfers, one of movements
//! and one of the accounts that changed. Eight runs of one level are
//! merged into one of the next. So a transfer is written once a level, and
//! the number of levels grows with the logarithm of history.
//!
//! **No pauses.** A run is written while transfers come in, by a thread of
//! its own, and takes its place after a fixed number of them, by when it has
//! long been done. So what is in which run is a function of the commands
//! alone, and only a disk that cannot keep up makes anybody wait.
//!
//! **Checkpoints.** Each time the book's latest stretch is on the disk, a
//! checkpoint names all runs and the place in the journal they reach. A
//! restart reads the accounts from the runs and replays the journal from
//! there. It is written first and named second, so that its digest can go on
//! the record in between, and a restart need trust no other. The journal stays the truth: a directory lost or damaged can be
//! moved away, and the next start builds another.

use std::io;
use std::num::NonZero;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use laicai_core::{Digest, TransferId};

use crate::book::{Book, Settled};
use crate::journal::Mark;
use crate::model::Transfer;
use cache::Cache;
use checkpoint::Checkpoint;
use disk::Disk;
use run::{Direct, Job, Merged, Run, Table};
use tree::{Cursor, Filter, Page, Pages};

mod cache;
mod checkpoint;
pub mod disk;
pub(crate) mod run;
pub mod tree;

/// Why history could not be read or written.
#[derive(Debug)]
pub enum StoreError {
    /// The operating system said no.
    Io(io::Error),
    /// A page is not what was written there. History can be rebuilt from
    /// the journal: move the directory away and start again.
    Damaged {
        /// The file.
        file: String,
        /// The page in it.
        page: u64,
    },
    /// The history is that of other books.
    OtherBooks,
    /// An earlier write failed; nothing further is accepted.
    Poisoned,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "history i/o: {e}"),
            StoreError::Damaged { file, page } => write!(
                f,
                "history damaged at page {page} of {file}; move its directory away, and it is \
                 built again from the journal"
            ),
            StoreError::OtherBooks => f.write_str(
                "this history belongs to different books; move its directory away, and one is \
                 built from the journal",
            ),
            StoreError::Poisoned => f.write_str("history closed by an earlier failure"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// How large things are. The defaults suit a server; tests use small ones to
/// get through many levels quickly.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    /// Transfers in a stretch, at the least.
    pub stretch: usize,
    /// Runs of a level merged into one of the next.
    pub fanout: usize,
    /// Pages kept in memory.
    pub cache: usize,
    /// Whether runs are written by threads of their own. When a run is done
    /// is decided by the commands either way; without threads, so is every
    /// step before it, which is what a simulator needs.
    pub threads: bool,
}

impl Default for Sizes {
    fn default() -> Sizes {
        Sizes {
            stretch: 32 << 10,
            fanout: 8,
            // 64 MiB.
            cache: 16 << 10,
            threads: true,
        }
    }
}

/// Rows an unfinished run gets for each transfer that comes in, if it has no
/// thread. A transfer is at most five rows (itself, a movement and an
/// account on either side), and a run has as many transfers' time as
/// it holds.
const ROWS_EACH: u64 = 6;

/// A run being written, and when it has to be done.
struct Underway {
    by: Worker,
    /// Transfers still to come in before then.
    due: u64,
}

enum Worker {
    Here(Box<Job>),
    Thread(JoinHandle<Result<Run, StoreError>>),
}

impl Underway {
    fn start(mut job: Job, due: usize, threads: bool, disk: &Arc<dyn Disk>) -> Underway {
        let by = if threads {
            let disk = disk.clone();
            Worker::Thread(std::thread::spawn(move || {
                job.step(u64::MAX, &*disk)?;
                job.finish(&*disk)
            }))
        } else {
            Worker::Here(Box::new(job))
        };
        Underway {
            by,
            due: due as u64,
        }
    }

    /// Counts `transfers` more, and does their share of the work if nobody
    /// else is doing it. True once the run is due.
    fn advance(&mut self, transfers: u64, disk: &dyn Disk) -> Result<bool, StoreError> {
        self.due = self.due.saturating_sub(transfers);
        if let Worker::Here(job) = &mut self.by {
            job.step(transfers.saturating_mul(ROWS_EACH), disk)?;
        }
        Ok(self.due == 0)
    }

    /// The finished run, waiting for it if need be.
    fn wait(self, disk: &dyn Disk) -> Result<Run, StoreError> {
        match self.by {
            Worker::Here(mut job) => {
                job.step(u64::MAX, disk)?;
                job.finish(disk)
            }
            Worker::Thread(thread) => thread.join().map_err(|_| StoreError::Poisoned)?,
        }
    }
}

/// The runs of one table of history.
struct Levels {
    table: Table,
    /// Smallest first; within a level, oldest first. Everything in a level
    /// is newer than everything in the next.
    runs: Vec<Vec<Run>>,
    /// The oldest runs of a level on their way to the next.
    merges: Vec<Option<Underway>>,
}

impl Levels {
    fn new(table: Table, runs: Vec<Vec<Run>>) -> Levels {
        let merges = runs.iter().map(|_| None).collect();
        Levels {
            table,
            runs,
            merges,
        }
    }

    /// Adds the newest run of a level.
    fn push(&mut self, level: usize, run: Run) {
        if self.runs.len() == level {
            self.runs.push(Vec::new());
            self.merges.push(None);
        }
        self.runs[level].push(run);
    }

    fn newest_first(&self) -> impl Iterator<Item = &Run> {
        self.runs.iter().flat_map(|level| level.iter().rev())
    }

    fn oldest_first(&self) -> impl Iterator<Item = &Run> {
        self.runs.iter().rev().flatten()
    }
}

/// The runs, and the work on them.
pub(crate) struct Store {
    disk: Arc<dyn Disk>,
    cache: Mutex<Cache>,
    sizes: Sizes,
    /// Transfers and movements are written and merged side by side. Neither
    /// has to wait for the other, and there are as many runs of each.
    history: [Levels; 2],
    /// The runs that hold accounts, oldest first. An account is as the last
    /// of them to have it says.
    accounts: Vec<Run>,
    /// Which of those are becoming one, and the work.
    condensing: Option<(std::ops::Range<usize>, Underway)>,
    /// The book's frozen stretch on its way to the disk, a run for each
    /// table and the accounts last, and where in the journal it ends.
    flush: Option<([Underway; 3], Mark)>,
    /// The number the next run gets.
    next: u64,
    /// Files the next checkpoint will not name.
    spent: Vec<u64>,
    /// Files the unpublished one does not name.
    unnamed: Vec<u64>,
    /// Which books these are.
    origin: Digest,
    /// The checkpoint a restart would begin at.
    published: Option<Digest>,
    /// A checkpoint written and not yet given its name.
    unpublished: Option<Digest>,
    /// Files no checkpoint names any more.
    unwanted: Vec<u64>,
    removing: Option<JoinHandle<io::Result<()>>>,
    poisoned: bool,
}

/// What a directory with a checkpoint in it holds.
pub(crate) struct Found {
    /// The book as it was at `mark`.
    pub(crate) book: Book,
    pub(crate) mark: Mark,
    /// The checkpoint's digest.
    pub(crate) digest: Digest,
}

/// A run's pages, by way of the cache, which keeps them packed.
struct Cached<'a> {
    store: &'a Store,
    run: u64,
}

impl Pages for Cached<'_> {
    fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
        let cache = || self.store.cache.lock().map_err(|_| StoreError::Poisoned);
        let run = self.store.direct(self.run);
        let held = cache()?.get(self.run, at);
        let page = if let Some(page) = held {
            page
        } else {
            let page = run.closed(at, digest)?;
            cache()?.put(self.run, at, page.clone());
            page
        };
        run.open(page, at)
    }
}

impl Store {
    /// Opens a directory. If it holds a checkpoint, also returns the book as
    /// it was then and where in the journal that is.
    pub(crate) fn open(
        disk: Arc<dyn Disk>,
        sizes: Sizes,
        origin: Digest,
    ) -> Result<(Store, Option<Found>), StoreError> {
        let found = Checkpoint::read(&*disk)?;
        let (mut history, mut changed) = ([const { Vec::new() }; 2], Vec::new());
        let mut next = 0;
        let mut book = None;
        if let Some((checkpoint, digest)) = found {
            if checkpoint.origin != origin {
                return Err(StoreError::OtherBooks);
            }
            for run in checkpoint
                .history
                .iter()
                .flatten()
                .flatten()
                .chain(&checkpoint.accounts)
            {
                let file = run::name(run.id);
                if disk.len(&file)? != Some(run.pages * tree::PAGE as u64) {
                    return Err(StoreError::Damaged {
                        file,
                        page: run.pages,
                    });
                }
            }
            history = checkpoint.history;
            changed = checkpoint.accounts;
            next = checkpoint.next;
            let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
            let readers = if sizes.threads { cores } else { 1 };
            let accounts = run::accounts(&changed, readers, &*disk)?;
            let was = Book::restored(
                accounts,
                checkpoint.open,
                checkpoint.clock,
                checkpoint.recorded,
            );
            book = Some(Found {
                book: was,
                mark: checkpoint.mark,
                digest,
            });
        }
        // What the checkpoint does not name was being written when the
        // machine died, or was about to be removed.
        for file in disk.names()? {
            let mut runs = history.iter().flatten().flatten().chain(&changed);
            let named = runs.any(|run| run::name(run.id) == file);
            if file == checkpoint::UNFINISHED || (file.starts_with("run-") && !named) {
                disk.remove(&file)?;
            }
        }
        let [transfers, movements] = history;
        let store = Store {
            disk,
            cache: Mutex::new(Cache::new(sizes.cache)),
            sizes,
            history: [
                Levels::new(Table::Transfers, transfers),
                Levels::new(Table::Movements, movements),
            ],
            accounts: changed,
            condensing: None,
            flush: None,
            next,
            spent: Vec::new(),
            unnamed: Vec::new(),
            origin,
            published: book.as_ref().map(|found: &Found| found.digest),
            unpublished: None,
            unwanted: Vec::new(),
            removing: None,
            poisoned: false,
        };
        Ok((store, book))
    }

    /// Empties a directory of whatever this store has written there.
    pub(crate) fn clear(disk: &dyn Disk) -> Result<(), StoreError> {
        // The checkpoint first: what is left without one is nothing. A file
        // removed may be back after a crash, and one renamed is not.
        if disk.len(checkpoint::NAME)?.is_some() {
            disk.rename(checkpoint::NAME, checkpoint::UNFINISHED)?;
        }
        if disk.len(checkpoint::UNFINISHED)?.is_some() {
            disk.remove(checkpoint::UNFINISHED)?;
        }
        for file in disk.names()? {
            if file.starts_with("run-") {
                disk.remove(&file)?;
            }
        }
        Ok(())
    }

    fn direct(&self, run: u64) -> Direct<'_> {
        Direct {
            disk: &*self.disk,
            run,
        }
    }

    /// Does the share of work that `transfers` more of them bring with them.
    /// `mark` is where the journal is, and it and all it holds are durable:
    /// a checkpoint must never know more than the journal.
    pub(crate) fn settle(
        &mut self,
        book: &mut Book,
        transfers: u64,
        mark: Mark,
    ) -> Result<(), StoreError> {
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        // Until this returns well, what is on the disk is not known.
        self.poisoned = true;
        self.advance_flush(book, transfers)?;
        self.advance_merges(transfers)?;
        self.condense(transfers)?;
        if self.is_full(book) && self.unpublished.is_none() {
            // Only a batch larger than a stretch finds the last one still
            // on its way.
            self.advance_flush(book, u64::MAX)?;
            book.freeze();
            let stretch = book.frozen().expect("just now").segment.clone();
            let tables = [Table::Transfers, Table::Movements, Table::Accounts];
            let parts = tables.map(|part| {
                let job = Job::frozen(self.number(), stretch.clone(), part);
                self.start(job, self.sizes.stretch)
            });
            self.flush = Some((parts, mark));
        }
        self.poisoned = false;
        Ok(())
    }

    fn start(&self, job: Job, due: usize) -> Underway {
        Underway::start(job, due, self.sizes.threads, &self.disk)
    }

    fn is_full(&self, book: &Book) -> bool {
        let recent = book.recent();
        let settled = recent.transfers.len() - recent.held;
        settled.max(book.touched() / 2) >= self.sizes.stretch
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    fn advance_flush(&mut self, book: &mut Book, transfers: u64) -> Result<(), StoreError> {
        let Some((parts, _)) = &mut self.flush else {
            return Ok(());
        };
        if self.unpublished.is_some() {
            return Ok(());
        }
        // All are due at once.
        let mut due = true;
        for part in parts {
            due &= part.advance(transfers, &*self.disk)?;
        }
        if !due {
            return Ok(());
        }
        let ([transfers, movements, accounts], mark) = self.flush.take().expect("just seen");
        for (levels, run) in self.history.iter_mut().zip([transfers, movements]) {
            levels.push(0, run.wait(&*self.disk)?);
        }
        self.accounts.push(accounts.wait(&*self.disk)?);
        let frozen = book.frozen().expect("held until now");
        let digest = Checkpoint {
            origin: self.origin,
            mark,
            clock: frozen.clock,
            recorded: frozen.segment.base + frozen.segment.postings().len() as u64,
            next: self.next,
            open: frozen.open.clone(),
            history: self.history.each_ref().map(|levels| levels.runs.clone()),
            accounts: self.accounts.clone(),
        }
        .write(&*self.disk)?;
        self.unpublished = Some(digest);
        // What is spent from here on, this checkpoint still names.
        self.unnamed = std::mem::take(&mut self.spent);
        book.thaw();
        Ok(())
    }

    /// The digest of a checkpoint that [`Store::publish`] would publish.
    pub(crate) fn unpublished(&self) -> Option<Digest> {
        self.unpublished
    }

    /// The digest of the checkpoint a restart would begin at.
    pub(crate) fn published(&self) -> Option<Digest> {
        self.published
    }

    /// Puts the checkpoint last written in the place of the one before. A
    /// restart begins there from now on, and what only the one before
    /// needed is removed.
    pub(crate) fn publish(&mut self) -> Result<(), StoreError> {
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        let Some(digest) = self.unpublished.take() else {
            return Ok(());
        };
        self.poisoned = true;
        self.disk.rename(checkpoint::UNFINISHED, checkpoint::NAME)?;
        self.published = Some(digest);
        self.unwanted.append(&mut self.unnamed);
        // Taking a large file off a disk can take as long as writing it.
        // Nobody waits for that: what cannot be removed yet is next time.
        if self.removing.as_ref().is_none_or(JoinHandle::is_finished) {
            let (disk, runs) = (self.disk.clone(), std::mem::take(&mut self.unwanted));
            let remove = move || {
                runs.iter()
                    .try_for_each(|run| disk.remove(&run::name(*run)))
            };
            if let Some(last) = self.removing.take() {
                last.join().map_err(|_| StoreError::Poisoned)??;
            }
            if self.sizes.threads {
                self.removing = Some(std::thread::spawn(remove));
            } else {
                remove()?;
            }
        }
        self.poisoned = false;
        Ok(())
    }

    fn advance_merges(&mut self, transfers: u64) -> Result<(), StoreError> {
        let Sizes {
            fanout, threads, ..
        } = self.sizes;
        for levels in &mut self.history {
            let mut level = 0;
            // What a run of the next level holds, at the least.
            let mut holds = self.sizes.stretch;
            while level < levels.runs.len() {
                holds = holds.saturating_mul(fanout);
                let runs = levels.runs[level].len();
                if levels.merges[level].is_none() && runs >= fanout {
                    let inputs = levels.runs[level][..fanout].to_vec();
                    let job = Job::merge(self.next, inputs, levels.table);
                    self.next += 1;
                    let merge = Underway::start(job, holds, threads, &self.disk);
                    levels.merges[level] = Some(merge);
                }
                // A level twice as long as it should be is behind, and every
                // read pays for it. Batches larger than a stretch can do that.
                let behind = runs >= 2 * fanout;
                let transfers = if behind { u64::MAX } else { transfers };
                if let Some(run) = &mut levels.merges[level]
                    && run.advance(transfers, &*self.disk)?
                {
                    let run = levels.merges[level].take().expect("just seen");
                    let run = run.wait(&*self.disk)?;
                    let old = levels.runs[level].drain(..fanout);
                    self.spent.extend(old.map(|run| run.id));
                    levels.push(level + 1, run);
                }
                level += 1;
            }
        }
        Ok(())
    }

    /// Makes one run of the last few that hold accounts whenever those after
    /// the first of them have as many rows as it does. Each run then has
    /// more rows than all after it together, so there are few of them, and
    /// what a restart reads is in proportion to the accounts there are and
    /// not to how often they changed.
    fn condense(&mut self, transfers: u64) -> Result<(), StoreError> {
        if self.condensing.is_none() {
            let rows = |run: &Run| run.accounts.rows;
            let all = self.accounts.iter().map(rows).sum::<u64>();
            let mut newer = all;
            let from = self.accounts.iter().position(|run| {
                newer -= rows(run);
                newer > 0 && newer >= rows(run)
            });
            if let Some(from) = from {
                let inputs = self.accounts[from..].to_vec();
                let rows = inputs.iter().map(rows).sum::<u64>();
                // A transfer brings two rows at the most, and time for more.
                let due = usize::try_from(rows / 4).unwrap_or(usize::MAX);
                let job = Job::merge(self.number(), inputs, Table::Accounts);
                self.condensing = Some((from..self.accounts.len(), self.start(job, due)));
            }
        }
        if let Some((_, run)) = &mut self.condensing
            && run.advance(transfers, &*self.disk)?
        {
            let (these, run) = self.condensing.take().expect("just seen");
            let run = run.wait(&*self.disk)?;
            let old = self.accounts.splice(these, [run]);
            self.spent.extend(old.map(|run| run.id));
        }
        Ok(())
    }

    /// Rows a restart reads to have every account.
    pub(crate) fn account_rows(&self) -> u64 {
        self.accounts.iter().map(|run| run.accounts.rows).sum()
    }

    /// The settled transfers among `ids`.
    pub(crate) fn find(&self, mut ids: Vec<TransferId>) -> Result<Vec<Settled>, StoreError> {
        ids.sort_unstable();
        ids.dedup();
        let mut found = Vec::new();
        let Some((least, greatest)) = ids.first().copied().zip(ids.last().copied()) else {
            return Ok(found);
        };
        let (least, greatest) = (least.0.to_be_bytes(), greatest.0.to_be_bytes());
        for run in self.history[0].newest_first() {
            if greatest < run.least || run.greatest < least {
                continue;
            }
            let pages = Cached {
                store: self,
                run: run.id,
            };
            let mut filter = Filter::new(run::TRANSFERS.key, run.filter);
            let mut cursor = Table::Transfers.cursor(run);
            for id in &ids {
                let key = id.0.to_be_bytes();
                if key < run.least || run.greatest < key || !filter.may_hold(&key, &pages)? {
                    continue;
                }
                cursor.at_most(&key, &pages)?;
                if let Some(row) = cursor.row()
                    && row.0 == key
                {
                    found.push(run::settled(row));
                }
            }
        }
        Ok(found)
    }

    /// An account's movements that are on the disk, newest first.
    pub(crate) fn past(&self, account: laicai_core::AccountId) -> Past<'_> {
        Past {
            store: self,
            account,
            runs: self.history[1]
                .newest_first()
                .collect::<Vec<_>>()
                .into_iter(),
            at: None,
        }
    }

    /// Every row of a table, in order, with `memory`'s rows among them,
    /// which are given in order and are newer.
    pub(crate) fn all(
        &self,
        table: Table,
        memory: Vec<Row>,
    ) -> Result<impl Iterator<Item = Result<Row, StoreError>>, StoreError> {
        let mut levels = self.history.iter();
        let levels = levels.find(|levels| levels.table == table);
        let levels = levels.expect("accounts are all in memory");
        let mut merged = Merged::new(table, levels.oldest_first(), &*self.disk)?;
        let mut memory = memory.into_iter().peekable();
        Ok(std::iter::from_fn(move || {
            let Some((key, value)) = merged.row() else {
                return memory.next().map(Ok);
            };
            if memory
                .peek()
                .is_some_and(|(other, _)| other.as_slice() < key)
            {
                return memory.next().map(Ok);
            }
            let row = (key.to_vec(), value.to_vec());
            Some(merged.next(&*self.disk).map(|()| row))
        }))
    }

    /// Runs in each level, for tests and for the curious.
    pub(crate) fn shape(&self) -> Vec<usize> {
        self.history[0].runs.iter().map(Vec::len).collect()
    }
}

impl Drop for Store {
    /// Waits for the threads, which would otherwise go on writing to a
    /// directory somebody else may be opening.
    fn drop(&mut self) {
        if let Some(thread) = self.removing.take() {
            drop(thread.join());
        }
        let flush = self.flush.take().into_iter().flat_map(|(runs, _)| runs);
        let accounts = self.condensing.take().map(|(_, run)| run);
        let merges = self.history.iter_mut().flat_map(|l| l.merges.drain(..));
        for run in merges.flatten().chain(flush).chain(accounts) {
            if let Worker::Thread(thread) = run.by {
                drop(thread.join());
            }
        }
    }
}

/// A key and what is under it.
pub(crate) type Row = (Vec<u8>, Vec<u8>);

/// See [`Store::past`].
pub(crate) struct Past<'a> {
    store: &'a Store,
    account: laicai_core::AccountId,
    runs: std::vec::IntoIter<&'a Run>,
    at: Option<(Cached<'a>, Cursor)>,
}

impl Past<'_> {
    fn step(&mut self) -> Result<Option<crate::Posting>, StoreError> {
        loop {
            if let Some((pages, cursor)) = &mut self.at
                && let Some(row) = cursor.row()
            {
                let (account, posting) = run::movement(row);
                if account == self.account {
                    cursor.back(pages)?;
                    return Ok(Some(posting));
                }
            }
            let Some(run) = self.runs.next() else {
                return Ok(None);
            };
            let pages = Cached {
                store: self.store,
                run: run.id,
            };
            // Most accounts are in few runs, and most runs say so at once.
            let mut filter = Filter::new(run::TRANSFERS.key, run.filter);
            if !filter.may_hold(&self.account.0.to_be_bytes(), &pages)? {
                continue;
            }
            let mut cursor = Table::Movements.cursor(run);
            cursor.at_most(&run::movement_key(self.account, u64::MAX), &pages)?;
            self.at = Some((pages, cursor));
        }
    }
}

impl Iterator for Past<'_> {
    type Item = Result<crate::Posting, StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        let step = self.step();
        if step.is_err() {
            // One error, and then nothing: the caller has been told.
            self.runs = Vec::new().into_iter();
            self.at = None;
        }
        step.transpose()
    }
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("levels", &self.shape())
            .finish_non_exhaustive()
    }
}

/// The transfers a command names that a book has to know about.
pub(crate) fn named(transfers: &[Transfer]) -> impl Iterator<Item = TransferId> {
    transfers
        .iter()
        .flat_map(|t| [Some(t.id), t.pending_id])
        .flatten()
}
