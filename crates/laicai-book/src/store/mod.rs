//! Settled history on the disk: a log-structured merge tree (O'Neil et al.,
//! 1996) in which nothing depends on a clock or on chance.
//!
//! **Runs.** After a fixed number of transfers what has settled becomes three
//! sorted runs: transfers, movements, and the accounts that changed. Eight
//! runs of one level merge into one of the next.
//!
//! **No pauses.** A thread writes a run while transfers come in, and it takes
//! its place after a fixed number of them. So what is in which run follows
//! from the commands alone, and only a disk that cannot keep up makes anybody
//! wait. Then everybody waits a little, and not one batch for all of it.
//!
//! **Checkpoints.** A checkpoint names all runs and the place in the journal
//! they reach; a restart replays the journal from there. It is written first
//! and named second, so that its digest can go on the signed record in
//! between. The journal stays the truth: this directory can be lost and built
//! again.

use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

use laicai_core::share::cores;
use laicai_core::{Digest, TransferId};

use crate::book::{Book, Held};
use crate::journal::Mark;
use crate::model::{Account, Transfer};
use crate::stretch::Settled;
use cache::Cache;
use checkpoint::{Begin, Checkpoint};
use disk::Disk;
use run::{Direct, Job, Merged, Run, Table};
use tree::{Cursor, Filter, Page, Pages, Sweep};

mod cache;
pub(crate) mod checkpoint;
pub mod disk;
pub(crate) mod run;
pub(crate) mod tree;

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
/// thread. A transfer is at most five: itself, and a movement and an account
/// on either side.
const ROWS_EACH: u64 = 6;

/// Rows a thread writes before it says how far it has got.
const PIECE: u64 = 4 << 10;

/// How far it may fall behind before anybody waits for it: by the last
/// transfers to come in, and by one part in so many of its work.
const LAG: u64 = 8;

/// A run being written, and when it has to be done.
struct Underway {
    by: Worker,
    /// Transfers still to come in before then.
    due: u64,
    /// What that was at first.
    given: u64,
}

enum Worker {
    Here(Box<Job>),
    Thread(JoinHandle<Result<Run, StoreError>>, Arc<Progress>),
}

/// How far a thread has got with its run, as the transfers by which it had to.
#[derive(Default)]
struct Progress {
    by: Mutex<u64>,
    moved: Condvar,
}

impl Progress {
    fn is_at(&self, transfers: u64) {
        *self.by.lock().unwrap_or_else(PoisonError::into_inner) = transfers;
        self.moved.notify_one();
    }

    fn wait_for(&self, transfers: u64) {
        let by = self.by.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.moved.wait_while(by, |by| *by < transfers));
    }
}

/// Lets go whoever waits for a thread that ends, however it ends.
struct Ends(Arc<Progress>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.is_at(u64::MAX);
    }
}

impl Underway {
    fn start(mut job: Job, due: usize, threads: bool, disk: &Arc<dyn Disk>) -> Underway {
        let due = due as u64;
        let by = if threads {
            let (disk, progress) = (disk.clone(), Arc::new(Progress::default()));
            let ends = Ends(progress.clone());
            let work = move || {
                while !job.step(PIECE, &*disk)? {
                    ends.0.is_at(job.read(due));
                }
                job.finish(&*disk)
            };
            Worker::Thread(std::thread::spawn(work), progress)
        } else {
            Worker::Here(Box::new(job))
        };
        Underway {
            by,
            due,
            given: due,
        }
    }

    /// Counts `transfers` more, and does their share of the work if nobody
    /// else is doing it. True once the run is due. A thread that has fallen
    /// behind is waited for a little each time and not all at the end.
    fn advance(&mut self, transfers: u64, disk: &dyn Disk) -> Result<bool, StoreError> {
        let before = self.given - self.due;
        self.due = self.due.saturating_sub(transfers);
        match &mut self.by {
            Worker::Here(job) => {
                job.step(transfers.saturating_mul(ROWS_EACH), disk)?;
            }
            Worker::Thread(_, progress) => {
                progress.wait_for(before.saturating_sub(self.given / LAG));
            }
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
            Worker::Thread(thread, _) => thread.join().map_err(|_| StoreError::Poisoned)?,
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
    /// The checkpoint a restart would begin at.
    published: Option<Digest>,
    /// A checkpoint written and not yet given its name.
    unpublished: Option<Digest>,
    /// Files no checkpoint names any more.
    unwanted: Vec<u64>,
    removing: Option<JoinHandle<io::Result<()>>>,
    poisoned: bool,
    /// See [`Checkpoint::most`].
    most: u128,
}

/// What a directory with a checkpoint in it holds.
pub(crate) struct Found {
    /// The book as it was at `mark`.
    pub(crate) book: Book,
    pub(crate) mark: Mark,
    /// The checkpoint's digest.
    pub(crate) digest: Digest,
}

/// A run's pages, by way of the cache.
struct Cached<'a> {
    store: &'a Store,
    run: u64,
}

impl Pages for Cached<'_> {
    fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
        let cache = || self.store.cache.lock().map_err(|_| StoreError::Poisoned);
        let held = cache()?.get(self.run, at);
        if let Some(page) = held {
            return Ok(page);
        }
        let page = self.store.direct(self.run).page(at, digest)?;
        cache()?.put(self.run, at, page.clone());
        Ok(page)
    }

    fn damaged(&self, at: u64) -> StoreError {
        self.store.direct(self.run).damaged(at)
    }
}

impl Store {
    /// Opens a directory. If it holds a checkpoint, also returns the book as
    /// it was then and where in the journal that is. Last comes whether it
    /// holds history of an earlier format.
    pub(crate) fn open(
        disk: Arc<dyn Disk>,
        sizes: Sizes,
    ) -> Result<(Store, Option<Found>, bool), StoreError> {
        let begin = Checkpoint::read(&*disk)?;
        let outdated = matches!(begin, Begin::Outdated);
        let (mut history, mut changed) = ([const { Vec::new() }; 2], Vec::new());
        let (mut next, mut most) = (0, 0);
        let mut book = None;
        if let Begin::At(checkpoint, digest) = begin {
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
            (next, most) = (checkpoint.next, checkpoint.most);
            let readers = if sizes.threads { cores() } else { 1 };
            let accounts = run::accounts(&changed, readers, &*disk, Held::from)?;
            let was = Book::restored(
                &accounts,
                checkpoint.open,
                checkpoint.clock,
                checkpoint.recorded,
                readers,
            );
            book = Some(Found {
                book: was,
                mark: checkpoint.mark,
                digest,
            });
        }
        // What the checkpoint does not name was half written or about to go.
        // Runs of an earlier format stay until a new checkpoint replaces
        // theirs: if the journal cannot be read, the laicai that wrote them
        // can still go on.
        let mut spent = Vec::new();
        for file in disk.names()? {
            if outdated && let Some(id) = run::number(&file) {
                next = next.max(id.saturating_add(1));
                spent.push(id);
                continue;
            }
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
            spent,
            unnamed: Vec::new(),
            published: book.as_ref().map(|found: &Found| found.digest),
            unpublished: None,
            unwanted: Vec::new(),
            removing: None,
            poisoned: false,
            most,
        };
        Ok((store, book, outdated))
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
    /// a checkpoint must never know more than the journal. Without one, what
    /// is under way goes on and no stretch ends.
    pub(crate) fn settle(
        &mut self,
        book: &mut Book,
        transfers: u64,
        mark: Option<Mark>,
    ) -> Result<(), StoreError> {
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        // Until this returns well, what is on the disk is not known.
        self.poisoned = true;
        self.advance_flush(book, transfers)?;
        self.advance_merges(transfers)?;
        self.condense(transfers)?;
        if let Some(mark) = mark
            && self.ends_next(book)
        {
            // Only a batch larger than a stretch finds the last one still
            // on its way.
            self.advance_flush(book, u64::MAX)?;
            book.freeze();
            let stretch = book.frozen().expect("just now").segment.clone();
            let greatest = stretch.accounts.iter().map(Account::greatest).max();
            self.most = self.most.max(greatest.unwrap_or_default());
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

    /// Whether a stretch ends as soon as there is a mark for it.
    pub(crate) fn ends_next(&self, book: &Book) -> bool {
        self.is_full(book) && self.unpublished.is_none()
    }

    fn is_full(&self, book: &Book) -> bool {
        let recent = book.recent();
        let settled = recent.len() - recent.held;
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
            mark,
            clock: frozen.clock,
            recorded: frozen.segment.recorded(),
            most: self.most,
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

    /// Merges the last few runs of accounts whenever those after the first of
    /// them have as many rows as it. So there are few, and what a restart
    /// reads grows with the accounts and not with how often they changed.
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
    pub(crate) fn find(&self, ids: Vec<TransferId>) -> Result<Vec<Settled>, StoreError> {
        let pages = |run| Cached { store: self, run };
        find(self.history[0].newest_first(), ids, pages)
    }

    /// An account's movements that are on the disk, newest first. `link` is
    /// one more than the place of the newest of them, or zero.
    pub(crate) fn past(&self, account: laicai_core::AccountId, link: u64) -> Past<'_> {
        Past {
            store: self,
            account,
            link,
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
            let Some(row) = merged.row() else {
                return memory.next().map(Ok);
            };
            let keys = table.keys();
            if memory
                .peek()
                .is_some_and(|other| other[..keys] < row[..keys])
            {
                return memory.next().map(Ok);
            }
            let row = row.to_vec();
            Some(merged.next(&*self.disk).map(|()| row))
        }))
    }

    /// Runs in each level, for tests and for the curious.
    pub(crate) fn shape(&self) -> Vec<usize> {
        self.history[0].runs.iter().map(Vec::len).collect()
    }
}

/// The settled transfers among `ids` that are in `runs`.
pub(crate) fn find<'a, P: Pages>(
    runs: impl Iterator<Item = &'a Run>,
    mut ids: Vec<TransferId>,
    pages: impl Fn(u64) -> P,
) -> Result<Vec<Settled>, StoreError> {
    ids.sort_unstable();
    ids.dedup();
    let mut found = Vec::new();
    let Some((least, greatest)) = ids.first().copied().zip(ids.last().copied()) else {
        return Ok(found);
    };
    for run in runs {
        if greatest.0 < run.least || run.greatest < least.0 {
            continue;
        }
        let pages = pages(run.id);
        let mut filter = Filter::new(run::ID, run.filter);
        let mut cursor = Table::Transfers.cursor(run, Sweep::Some);
        for id in &ids {
            let within = run.least <= id.0 && id.0 <= run.greatest;
            if !within || !filter.may_hold(&id.0.to_be_bytes(), &pages)? {
                continue;
            }
            cursor.at_most(&[id.0], &pages)?;
            if let Some(row) = cursor.row()
                && row[0] == id.0
            {
                found.push(run::settled(row));
            }
        }
    }
    Ok(found)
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
            if let Worker::Thread(thread, _) = run.by {
                drop(thread.join());
            }
        }
    }
}

/// A row of any of the tables.
pub(crate) type Row = Vec<u128>;

/// See [`Store::past`].
pub(crate) struct Past<'a> {
    store: &'a Store,
    account: laicai_core::AccountId,
    link: u64,
    /// The run the last movement was in, and the place in it.
    at: Option<(&'a Run, Cursor)>,
}

impl Past<'_> {
    fn step(&mut self, place: u64) -> Result<crate::Posting, StoreError> {
        let holds = |run: &Run| run.least <= u128::from(place) && u128::from(place) <= run.greatest;
        let pages = |run: &Run| Cached {
            store: self.store,
            run: run.id,
        };
        let key = [self.account.0, place.into()];
        let (run, cursor) = match &mut self.at {
            // Movements of one account in one run lie side by side.
            Some((run, cursor)) if holds(run) => {
                cursor.back(&pages(run))?;
                (*run, cursor)
            }
            at => {
                let mut runs = self.store.history[1].newest_first();
                let run = runs.find(|run| holds(run)).ok_or_else(|| lost(None))?;
                let mut cursor = Table::Movements.cursor(run, Sweep::Some);
                cursor.at_most(&key, &pages(run))?;
                let (run, cursor) = at.insert((run, cursor));
                (*run, cursor)
            }
        };
        let row = cursor.row().filter(|row| row.starts_with(&key));
        let row = row.ok_or_else(|| lost(Some(run)))?;
        let (_, posting, before) = run::movement(row);
        self.link = before;
        Ok(posting)
    }
}

/// A movement is not where another says it is, although every page is what
/// was written: so what was written was wrong.
fn lost(run: Option<&Run>) -> StoreError {
    StoreError::Damaged {
        file: run.map_or_else(|| checkpoint::NAME.to_owned(), |run| run::name(run.id)),
        page: 0,
    }
}

impl Iterator for Past<'_> {
    type Item = Result<crate::Posting, StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        let step = self.step(self.link.checked_sub(1)?);
        if step.is_err() {
            // One error, and then nothing: the caller has been told.
            self.link = 0;
        }
        Some(step)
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use laicai_core::{AccountId, CellId, Currency};

    use super::disk::MemDisk;
    use super::*;
    use crate::{Command, Ledger, code};

    /// Transfers in the stretch below, and in each batch that comes after it.
    const STRETCH: u64 = 24_000;
    const BATCH: u64 = STRETCH / 8;

    /// A disk that takes its time, or takes nothing.
    struct Slow(MemDisk, bool);

    impl Disk for Slow {
        fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
            std::thread::sleep(Duration::from_millis(3));
            if self.1 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            self.0.append(name, bytes)
        }
        fn sync(&self, name: &str) -> io::Result<()> {
            self.0.sync(name)
        }
        fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
            self.0.read(name, at, into)
        }
        fn len(&self, name: &str) -> io::Result<Option<u64>> {
            self.0.len(name)
        }
        fn names(&self) -> io::Result<Vec<String>> {
            self.0.names()
        }
        fn rename(&self, from: &str, to: &str) -> io::Result<()> {
            self.0.rename(from, to)
        }
        fn remove(&self, name: &str) -> io::Result<()> {
            self.0.remove(name)
        }
    }

    /// Writes the movements of a stretch.
    fn job() -> Job {
        let eur = Ledger::currency(Currency::EUR);
        let account = |n| Account::new(AccountId(n), CellId(1), eur, code::CASH);
        let transfer = |n: u64| {
            let id = TransferId(u128::from(n) + 1);
            // Amounts of all sizes, or they would fit in one page.
            let amount = u128::from(n.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 8) + 1;
            Transfer::new(id, AccountId(1), AccountId(2), amount, eur, 20_261_220)
        };
        let mut book = Book::default();
        book.track();
        let accounts = vec![account(1), account(2)];
        book.execute(&Command::CreateAccounts { now: 1, accounts });
        for batch in 0..8 {
            let these = batch * BATCH..(batch + 1) * BATCH;
            let transfers = these.map(transfer).collect();
            let now = book.clock();
            let reply = book.execute(&Command::CreateTransfers { now, transfers });
            assert_eq!(reply.transfer_errors.len(), 0);
        }
        book.freeze();
        let stretch = book.frozen().unwrap().segment.clone();
        Job::frozen(1, stretch, Table::Movements)
    }

    fn writing(disk: &Arc<dyn Disk>) -> Underway {
        Underway::start(job(), usize::try_from(STRETCH).unwrap(), true, disk)
    }

    #[test]
    fn every_batch_waits_for_its_share_of_a_run() {
        let disk: Arc<dyn Disk> = Arc::new(Slow(MemDisk::default(), false));
        let mut run = writing(&disk);
        for batch in 0..8 {
            let due = run.advance(BATCH, &*disk).unwrap();
            assert_eq!(due, batch == 7);
            let Worker::Thread(_, progress) = &run.by else {
                panic!("it was given a thread");
            };
            let by = *progress.by.lock().unwrap();
            let least = (batch * BATCH).saturating_sub(STRETCH / LAG);
            assert!(by >= least, "batch {batch}: at {by}, not {least}");
        }
        let run = run.wait(&*disk).unwrap();
        assert_eq!(run.movements.rows, 2 * STRETCH);
    }

    #[test]
    fn nobody_waits_for_a_thread_whose_disk_is_full() {
        let disk: Arc<dyn Disk> = Arc::new(Slow(MemDisk::default(), true));
        let mut run = writing(&disk);
        while !run.advance(BATCH, &*disk).unwrap() {}
        assert!(matches!(run.wait(&*disk), Err(StoreError::Io(_))));
    }

    #[test]
    fn a_job_has_read_all_its_rows_when_it_is_done_and_never_goes_back() {
        let disk: Arc<dyn Disk> = Arc::new(MemDisk::default());
        let run = writing(&disk).wait(&*disk).unwrap();
        let merge = Job::merge(2, vec![run.clone(), run], Table::Movements);
        for mut job in [job(), merge] {
            let mut last = 0;
            while !job.step(PIECE, &*disk).unwrap() {
                assert!(job.read(1_000) > last, "{last}");
                last = job.read(1_000);
            }
            assert_eq!(job.read(1_000), 1_000);
        }
    }
}
