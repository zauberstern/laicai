//! A book whose settled history is on the disk.

use std::collections::BTreeMap;
use std::sync::Arc;

use laicai_core::{AccountId, Digest, TransferId};

use crate::book::{Book, Command, Posting, Reply, Violation};
use crate::journal::Mark;
use crate::model::{Account, PendingState, Transfer};
use crate::store::disk::Disk;
use crate::store::run::{self, Table};
use crate::store::{Row, Sizes, Store, StoreError, named};
use crate::stretch::{Segment, Settled};

/// A [`Book`] that keeps in memory what can still change and the rest in
/// sorted files. It answers alike, except that asking about the past can fail
/// with the disk. Without files it is a plain book.
#[derive(Debug, Default)]
pub struct PagedBook {
    book: Book,
    store: Option<Store>,
    /// Transfers and accounts since [`PagedBook::settle`] was last called.
    owed: u64,
}

/// A [`PagedBook`] and where it was found to be.
#[derive(Debug)]
pub struct Opened {
    /// The book.
    pub book: PagedBook,
    /// Where in the journal it is; commands after that are to be replayed.
    pub mark: Mark,
    /// The digest of the checkpoint it was read from, if there was one.
    pub checkpoint: Option<Digest>,
    /// Whether there is history of an earlier format, which is not read. It
    /// stays until a checkpoint of this one takes its place.
    pub outdated: bool,
}

impl From<Book> for PagedBook {
    fn from(book: Book) -> PagedBook {
        PagedBook {
            book,
            ..PagedBook::default()
        }
    }
}

impl PagedBook {
    /// Opens the history in `disk`; an empty directory is an empty book.
    ///
    /// # Errors
    ///
    /// If something there is not what was written. The directory can then be
    /// moved away and built again from the journal.
    pub fn open(disk: Arc<dyn Disk>, sizes: Sizes) -> Result<Opened, StoreError> {
        let (store, found, outdated) = Store::open(disk, sizes)?;
        let checkpoint = found.as_ref().map(|f| f.digest);
        let (mut book, mark) =
            found.map_or_else(|| (Book::new(), Mark::START), |f| (f.book, f.mark));
        book.track();
        Ok(Opened {
            book: PagedBook {
                book,
                store: Some(store),
                owed: 0,
            },
            mark,
            checkpoint,
            outdated,
        })
    }

    /// Empties `disk` of a history that is not to be begun from. The journal
    /// has all of it.
    pub fn clear(disk: &dyn Disk) -> Result<(), StoreError> {
        Store::clear(disk)
    }

    /// Applies one command.
    ///
    /// # Errors
    ///
    /// If the disk fails or a page is damaged. The book is then unchanged.
    pub fn execute(&mut self, command: &Command) -> Result<Reply, StoreError> {
        let known = self.look_up(command)?;
        Ok(self.apply(command, known))
    }

    /// Reads what a command will need to know.
    pub(crate) fn look_up(
        &self,
        command: &Command,
    ) -> Result<BTreeMap<TransferId, Settled>, StoreError> {
        let Command::CreateTransfers { transfers, .. } = command else {
            return Ok(BTreeMap::new());
        };
        let away = named(transfers).filter(|id| !self.book.has(*id));
        let found = self.find(away.collect())?;
        Ok(found.into_iter().map(|s| (s.transfer.id, s)).collect())
    }

    fn find(&self, ids: Vec<TransferId>) -> Result<Vec<Settled>, StoreError> {
        self.store.as_ref().map_or(Ok(Vec::new()), |s| s.find(ids))
    }

    /// Applies a command, given what [`PagedBook::look_up`] found for it.
    pub(crate) fn apply(
        &mut self,
        command: &Command,
        known: BTreeMap<TransferId, Settled>,
    ) -> Reply {
        self.owed += match command {
            Command::CreateAccounts { accounts, .. } => accounts.len() as u64,
            Command::CreateTransfers { transfers, .. } => transfers.len() as u64,
            Command::Expire { .. } => 1,
        };
        self.book.execute_knowing(command, known)
    }

    /// Moves history towards the disk, by a share in proportion to what was
    /// executed since the last call. The journal has been synced up to
    /// `mark`, the last command executed.
    ///
    /// # Errors
    ///
    /// If the disk fails. The book in memory is still right but settles
    /// nothing further, and the process should restart.
    pub fn settle(&mut self, mark: Mark) -> Result<(), StoreError> {
        self.move_on(Some(mark))
    }

    /// [`PagedBook::settle`] while the journal is still being synced. Runs
    /// that are being written are written further, and nothing begins that
    /// needs to know how far the journal has got: see [`PagedBook::ends_next`].
    ///
    /// # Errors
    ///
    /// As [`PagedBook::settle`].
    pub fn settle_meanwhile(&mut self) -> Result<(), StoreError> {
        self.move_on(None)
    }

    /// Whether history goes no further before a [`PagedBook::settle`] that
    /// knows how far the journal has got.
    pub fn ends_next(&self) -> bool {
        let ends = |store: &Store| store.ends_next(&self.book);
        self.store.as_ref().is_some_and(ends)
    }

    fn move_on(&mut self, mark: Option<Mark>) -> Result<(), StoreError> {
        let owed = std::mem::take(&mut self.owed);
        match &mut self.store {
            Some(store) => store.settle(&mut self.book, owed, mark),
            None => Ok(()),
        }
    }

    /// The digest of a checkpoint that is written but not yet in place.
    /// Whoever keeps a record makes this durable on it, then calls
    /// [`PagedBook::publish`]; until then history goes no further.
    pub fn unpublished(&self) -> Option<Digest> {
        self.store.as_ref()?.unpublished()
    }

    /// The digest of the checkpoint a restart would begin at.
    pub fn published(&self) -> Option<Digest> {
        self.store.as_ref()?.published()
    }

    /// Lets the next restart begin at the checkpoint last written.
    pub fn publish(&mut self) -> Result<(), StoreError> {
        self.store.as_mut().map_or(Ok(()), Store::publish)
    }

    /// What is in memory: every account, every open reservation, and the
    /// latest transfers and movements.
    pub fn memory(&self) -> &Book {
        &self.book
    }

    /// Looks up an account.
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.book.account(id)
    }

    fn standing(&self, id: TransferId) -> Result<Option<Settled>, StoreError> {
        if let Some(settled) = self.book.standing(id) {
            return Ok(Some(settled));
        }
        Ok(self.find(vec![id])?.pop())
    }

    /// Looks up a transfer.
    pub fn transfer(&self, id: TransferId) -> Result<Option<Transfer>, StoreError> {
        Ok(self.standing(id)?.map(|s| s.transfer))
    }

    /// Where a reservation stands, if `id` names one.
    pub fn pending_state(&self, id: TransferId) -> Result<Option<PendingState>, StoreError> {
        Ok(self.standing(id)?.and_then(|s| s.state))
    }

    /// The settled movements into and out of one account, newest first.
    /// After an error there is nothing more.
    pub fn postings_of(
        &self,
        account: AccountId,
    ) -> impl Iterator<Item = Result<Posting, StoreError>> {
        let mut recent = self.book.chain(account);
        let mut past = None;
        std::iter::from_fn(move || {
            if past.is_none() {
                if let Some(posting) = recent.next() {
                    return Some(Ok(posting));
                }
                past = Some(self.store.as_ref()?.past(account, recent.link));
            }
            past.as_mut()?.next()
        })
    }

    /// As [`Book::credit_balance_as_of`].
    pub fn credit_balance_as_of(
        &self,
        account: AccountId,
        effective: u32,
        known_at: u64,
    ) -> Result<i128, StoreError> {
        self.postings_of(account)
            .map(|p| Ok(p?.toward(account, effective, known_at)))
            .sum()
    }

    /// The stretches of history in memory, oldest first.
    fn stretches(&self) -> impl Iterator<Item = &Segment> {
        let frozen = self.book.frozen().map(|f| &*f.segment);
        frozen.into_iter().chain([self.book.recent()])
    }

    fn all(
        &self,
        table: Table,
        memory: Vec<Row>,
    ) -> Result<Box<dyn Iterator<Item = Result<Row, StoreError>> + '_>, StoreError> {
        Ok(match &self.store {
            Some(store) => Box::new(store.all(table, memory)?),
            None => Box::new(memory.into_iter().map(Ok)),
        })
    }

    fn movements(&self) -> Result<impl Iterator<Item = Result<Row, StoreError>>, StoreError> {
        let mut memory: Vec<Row> = Vec::new();
        for stretch in self.stretches() {
            for at in 0..stretch.moved() {
                let (p, before) = stretch.movement(stretch.mover(at), self.book.names());
                for (account, before) in [p.debit, p.credit].into_iter().zip(before) {
                    let place = stretch.base + at as u64;
                    memory.push(run::movement_row(account, place, &p, before).to_vec());
                }
            }
        }
        memory.sort_unstable();
        self.all(Table::Movements, memory)
    }

    /// Every transfer in id order. Of those in memory, only the ones that
    /// `wanted` picks.
    fn settled(
        &self,
        wanted: impl Fn(&Settled) -> bool,
    ) -> Result<impl Iterator<Item = Result<Settled, StoreError>>, StoreError> {
        let mut memory: Vec<Row> = self
            .stretches()
            .flat_map(|stretch| stretch.settled(self.book.names()))
            .filter(|s| wanted(s))
            .map(|s| run::settled_row(&s).to_vec())
            .collect();
        memory.sort_unstable();
        let rows = self.all(Table::Transfers, memory)?;
        Ok(rows.map(|row| row.map(|row| run::settled(&row))))
    }

    /// The transfers whose ids come before `end`, in id order. Reads no
    /// others, so those with low ids can be had from a book of any size.
    pub fn transfers_below(&self, end: TransferId) -> Result<Vec<Transfer>, StoreError> {
        let within =
            |s: &Result<Settled, StoreError>| s.as_ref().map_or(true, |s| s.transfer.id < end);
        let rows = self.settled(|s| s.transfer.id < end)?.take_while(within);
        rows.map(|row| row.map(|s| s.transfer)).collect()
    }

    /// As [`Book::digest`], and equal to it for the same commands. Reads all
    /// of history.
    pub fn digest(&self) -> Result<Digest, StoreError> {
        self.book.digest_of(
            self.settled(|_| true)?,
            self.movements()?
                .map(|row| row.map(|row| run::movement(&row)))
                .map(|row| row.map(|(account, posting, _)| (account, posting))),
        )
    }

    /// As [`Book::check`]. Reads all of history.
    pub fn check(&self) -> Result<Result<(), Violation>, StoreError> {
        let mut moved: BTreeMap<AccountId, (u128, u128)> = BTreeMap::new();
        // A statement goes from movement to movement and not through this
        // table, so each has to name the one before it here.
        let mut last = None;
        let ends_at = |last: Option<(AccountId, u64)>| {
            last.filter(|(id, end)| self.account(*id).is_none_or(|a| a.latest != *end))
        };
        for row in self.movements()? {
            let row = row?;
            let (account, p, before) = run::movement(&row);
            if last.is_none_or(|(id, _)| id != account) {
                if let Some((broken, _)) = ends_at(last) {
                    return Ok(Err(Violation::HistoryDrift(broken)));
                }
                last = Some((account, 0));
            }
            if last != Some((account, before)) {
                return Ok(Err(Violation::HistoryDrift(account)));
            }
            last = Some((account, run::place(&row) + 1));
            let of = moved.entry(account).or_default();
            if p.credit == account {
                of.1 += p.amount;
            } else {
                of.0 += p.amount;
            }
        }
        if let Some((broken, _)) = ends_at(last) {
            return Ok(Err(Violation::HistoryDrift(broken)));
        }
        Ok(self.book.check_given(&moved))
    }

    /// Runs in each level, smallest first.
    pub fn levels(&self) -> Vec<usize> {
        self.store.as_ref().map(Store::shape).unwrap_or_default()
    }

    /// Rows a restart reads to have every account back.
    pub fn account_rows(&self) -> u64 {
        self.store.as_ref().map_or(0, Store::account_rows)
    }
}
