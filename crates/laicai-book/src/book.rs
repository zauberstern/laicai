//! The state machine.
//!
//! A [`Book`] is a pure function of the commands it has been given: same
//! commands, same order, same book, on any machine. There is no wall clock,
//! no randomness and no iteration over hash-ordered collections anywhere in
//! here. That single property is what lets the simulator replay a failure
//! from a seed, lets the journal rebuild the book after a crash, and would
//! let a replicated deployment keep many copies in lockstep (state machine
//! replication; see Liskov and Cowling, *Viewstamped Replication Revisited*).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use laicai_core::{AccountId, Digest, Domain, TransferId};

use crate::model::{
    Account, AccountError, Ledger, PendingState, Transfer, TransferError, TransferFlags, signed,
};

/// A settled movement, kept in order for reads "as of" a point in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posting {
    /// The transfer that settled it (the post, for two-phase transfers).
    pub transfer: TransferId,
    /// Debited account.
    pub debit: AccountId,
    /// Credited account.
    pub credit: AccountId,
    /// Amount settled.
    pub amount: u128,
    /// Valid time: when it happened.
    pub effective: u32,
    /// Transaction time: when the book learned of it.
    pub timestamp: u64,
}

impl Posting {
    /// What it adds to `account`'s credit balance, as that stood on
    /// `effective`, for all the book knew by `known_at`.
    pub(crate) fn toward(&self, account: AccountId, effective: u32, known_at: u64) -> i128 {
        if self.timestamp > known_at || self.effective > effective {
            0
        } else if self.credit == account {
            signed(self.amount)
        } else {
            -signed(self.amount)
        }
    }
}

/// Something the book can be told to do. Commands are what the journal
/// stores; replaying them rebuilds the book exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Open accounts.
    CreateAccounts {
        /// Logical time of the batch.
        now: u64,
        /// The accounts.
        accounts: Vec<Account>,
    },
    /// Move value.
    CreateTransfers {
        /// Logical time of the batch.
        now: u64,
        /// The transfers, applied in order.
        transfers: Vec<Transfer>,
    },
    /// Let reservations whose time has come lapse.
    Expire {
        /// Logical time.
        now: u64,
    },
}

/// What the book answered. Only failures are listed, by their index in the
/// batch, mirroring TigerBeetle's sparse result arrays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    /// Accounts that were not created, and why.
    pub account_errors: Vec<(usize, AccountError)>,
    /// Transfers that were not applied, and why.
    pub transfer_errors: Vec<(usize, TransferError)>,
    /// Reservations that lapsed while handling this command.
    pub expired: Vec<TransferId>,
}

/// A broken invariant. Seeing one of these means a bug in the book, never
/// bad input: bad input is refused before it can break anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// Posted debits and credits differ on a ledger.
    PostedImbalance(Ledger),
    /// Pending debits and credits differ on a ledger.
    PendingImbalance(Ledger),
    /// An account's balance constraint does not hold.
    ConstraintBroken(AccountId),
    /// Pending totals disagree with the open reservations.
    PendingDrift(AccountId),
    /// An account's posted totals are not the sum of the movements
    /// recorded for it.
    HistoryDrift(AccountId),
}

/// Remembers how to put things back if a linked chain fails halfway.
enum Undo {
    Account(Account),
    Transfer(TransferId),
    Pending(TransferId, Option<PendingState>),
    ExpiryAdded((u64, TransferId)),
    ExpiryRemoved((u64, TransferId)),
    History(usize),
}

/// The book.
///
/// By itself it keeps everything it was ever told in memory. Under a
/// [`PagedBook`](crate::PagedBook) it hands what is settled over to the disk
/// from time to time, and what it says about transfers and movements is then
/// about the rest: ask the `PagedBook`.
#[derive(Clone, Debug, Default)]
pub struct Book {
    accounts: BTreeMap<AccountId, Account>,
    /// What happened since history was last handed over.
    recent: Segment,
    /// History on its way to the disk.
    frozen: Option<Frozen>,
    /// Transfers on the disk that the command being executed asks about.
    found: BTreeMap<TransferId, Settled>,
    expiries: BTreeSet<(u64, TransferId)>,
    clock: u64,
}

/// A stretch of history.
#[derive(Clone, Debug, Default)]
pub(crate) struct Segment {
    pub(crate) transfers: HashMap<TransferId, Transfer>,
    pub(crate) pending: HashMap<TransferId, PendingState>,
    /// How many of `transfers` were reservations left open by the stretch
    /// before.
    pub(crate) held: usize,
    /// How many movements came before this stretch.
    pub(crate) base: u64,
    pub(crate) history: Vec<Posting>,
    /// For each entry of `history`, where the movement before it through
    /// its debit account is, and the one before it through its credit
    /// account (one more than the place; zero for none). With the head each
    /// account keeps, this reads one account's past without reading
    /// everyone's, and costs a write nothing it was not already touching.
    before: Vec<[u64; 2]>,
    /// The accounts that changed and what they have become, if anybody will
    /// want to know. A stretch can then be written without the book.
    pub(crate) touched: Option<HashMap<AccountId, Account>>,
}

/// A stretch of history that nothing is added to any more, and what the
/// book was when it ended.
#[derive(Clone, Debug)]
pub(crate) struct Frozen {
    pub(crate) segment: Arc<Segment>,
    /// Reservations that were open, which the book holds on to.
    pub(crate) open: Vec<Transfer>,
    pub(crate) clock: u64,
}

/// A transfer nothing can change any more, and how it ended if it was a
/// reservation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    pub(crate) transfer: Transfer,
    pub(crate) state: Option<PendingState>,
}

impl Book {
    /// An empty book.
    pub fn new() -> Book {
        Book::default()
    }

    /// The book's logical clock: the timestamp it will hand out next.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Applies one command.
    ///
    /// # Panics
    ///
    /// If the book has handed history to the disk: it cannot then tell by
    /// itself whether a transfer is new.
    pub fn execute(&mut self, command: &Command) -> Reply {
        assert!(
            self.recent.base == 0 && self.frozen.is_none(),
            "a paged book is executed through its pages"
        );
        self.execute_knowing(command, BTreeMap::new())
    }

    /// Applies one command, given every transfer it names that is on the
    /// disk. Reading them first means that a disk that fails does so before
    /// anything has changed.
    pub(crate) fn execute_knowing(
        &mut self,
        command: &Command,
        found: BTreeMap<TransferId, Settled>,
    ) -> Reply {
        self.found = found;
        let reply = match command {
            Command::CreateAccounts { now, accounts } => self.create_accounts(*now, accounts),
            Command::CreateTransfers { now, transfers } => self.create_transfers(*now, transfers),
            Command::Expire { now } => {
                self.clock = self.clock.max(*now);
                Reply {
                    expired: self.expire(*now),
                    ..Reply::default()
                }
            }
        };
        // They were for this command. Left here, they would pass for being
        // in memory when the next one is looked up.
        self.found.clear();
        reply
    }

    fn create_accounts(&mut self, now: u64, accounts: &[Account]) -> Reply {
        let mut reply = Reply::default();
        let base = self.clock.max(now);
        let Some(end) = base.checked_add(accounts.len() as u64) else {
            reply.account_errors = (0..accounts.len())
                .map(|i| (i, AccountError::TimestampOverflow))
                .collect();
            return reply;
        };
        for (i, a) in accounts.iter().enumerate() {
            let ts = base + i as u64;
            let result = if a.id.0 == 0 {
                Err(AccountError::IdMustNotBeZero)
            } else if let Some(existing) = self.accounts.get(&a.id) {
                let same = existing.cell == a.cell
                    && existing.ledger == a.ledger
                    && existing.code == a.code
                    && existing.flags == a.flags;
                Err(if same {
                    AccountError::Exists
                } else {
                    AccountError::ExistsWithDifferentFields
                })
            } else if a.flags.debits_must_not_exceed_credits
                && a.flags.credits_must_not_exceed_debits
            {
                Err(AccountError::FlagsAreMutuallyExclusive)
            } else if a.debits_pending | a.debits_posted | a.credits_pending | a.credits_posted != 0
            {
                Err(AccountError::BalancesMustBeZero)
            } else {
                let mut a = a.clone();
                a.timestamp = ts;
                self.recent.touch(&a);
                self.accounts.insert(a.id, a);
                Ok(())
            };
            if let Err(e) = result {
                reply.account_errors.push((i, e));
            }
        }
        self.clock = end;
        reply
    }

    fn create_transfers(&mut self, now: u64, transfers: &[Transfer]) -> Reply {
        let mut reply = Reply::default();
        if now < self.clock {
            reply.transfer_errors = (0..transfers.len())
                .map(|i| (i, TransferError::TimestampMustNotRegress))
                .collect();
            return reply;
        }
        let Some(end) = now.checked_add(transfers.len() as u64) else {
            reply.transfer_errors = (0..transfers.len())
                .map(|i| (i, TransferError::TimestampOverflow))
                .collect();
            return reply;
        };
        reply.expired = self.expire(now);
        let base = now;

        // A batch that ends inside a chain is refused whole for that chain:
        // half a corporate action is worse than none.
        let open_tail = transfers
            .iter()
            .rposition(|t| !t.flags.linked)
            .map_or(0, |p| p + 1);
        let mut i = 0;
        while i < open_tail {
            let start = i;
            let mut undo = Vec::new();
            let mut failed: Option<(usize, TransferError)> = None;
            loop {
                let t = &transfers[i];
                if failed.is_none()
                    && let Err(e) = self.apply(t, base + i as u64, &mut undo)
                {
                    failed = Some((i, e));
                }
                i += 1;
                if !t.flags.linked {
                    break;
                }
            }
            if let Some((at, err)) = failed {
                self.rollback(undo);
                for j in start..i {
                    let e = if j == at {
                        err
                    } else {
                        TransferError::LinkedEventFailed
                    };
                    reply.transfer_errors.push((j, e));
                }
            }
        }
        for j in open_tail..transfers.len() {
            let e = if j + 1 == transfers.len() {
                TransferError::LinkedEventChainOpen
            } else {
                TransferError::LinkedEventFailed
            };
            reply.transfer_errors.push((j, e));
        }
        self.clock = end;
        reply
    }

    fn apply(&mut self, t: &Transfer, ts: u64, undo: &mut Vec<Undo>) -> Result<(), TransferError> {
        let TransferFlags {
            pending,
            post_pending,
            void_pending,
            ..
        } = t.flags;
        if u8::from(pending) + u8::from(post_pending) + u8::from(void_pending) > 1 {
            return Err(TransferError::FlagsAreMutuallyExclusive);
        }
        if t.id.0 == 0 {
            return Err(TransferError::IdMustNotBeZero);
        }
        if let Some(existing) = self.transfer(t.id) {
            let mut probe = t.clone();
            probe.timestamp = existing.timestamp;
            // A post or void may leave the amount at zero to mean "all of
            // it", and all of it is what the reservation held. That is not
            // always what was stored: a post may have settled for less.
            if (post_pending || void_pending) && probe.amount == 0 {
                probe.amount = probe
                    .pending_id
                    .and_then(|id| self.transfer(id))
                    .map_or(existing.amount, |reservation| reservation.amount);
            }
            return Err(if probe == *existing {
                TransferError::Exists
            } else {
                TransferError::ExistsWithDifferentFields
            });
        }
        if post_pending || void_pending {
            self.resolve(t, ts, undo)
        } else {
            self.reserve_or_post(t, ts, undo)
        }
    }

    fn reserve_or_post(
        &mut self,
        t: &Transfer,
        ts: u64,
        undo: &mut Vec<Undo>,
    ) -> Result<(), TransferError> {
        if t.pending_id.is_some() {
            return Err(TransferError::PendingIdMustBeEmpty);
        }
        if t.amount == 0 {
            return Err(TransferError::AmountMustNotBeZero);
        }
        if t.debit == t.credit {
            return Err(TransferError::AccountsMustBeDifferent);
        }
        let dr = self
            .accounts
            .get(&t.debit)
            .ok_or(TransferError::DebitAccountNotFound)?;
        let cr = self
            .accounts
            .get(&t.credit)
            .ok_or(TransferError::CreditAccountNotFound)?;
        if dr.ledger != cr.ledger || dr.ledger != t.ledger {
            return Err(TransferError::LedgerMustMatch);
        }
        if dr.cell != cr.cell {
            return Err(TransferError::CellsMustMatch);
        }
        let mut dr = dr.clone();
        let mut cr = cr.clone();
        let add = |v: u128| grow(v, t.amount);
        if t.flags.pending {
            dr.debits_pending = add(dr.debits_pending)?;
            cr.credits_pending = add(cr.credits_pending)?;
        } else {
            dr.debits_posted = add(dr.debits_posted)?;
            cr.credits_posted = add(cr.credits_posted)?;
        }
        check_constraints(&dr)?;
        check_constraints(&cr)?;

        let mut stored = t.clone();
        stored.timestamp = ts;
        let before = if t.flags.pending {
            [0; 2]
        } else {
            self.thread(&mut dr, &mut cr)
        };
        self.put_account(dr, undo);
        self.put_account(cr, undo);
        if t.flags.pending {
            self.set_pending(t.id, PendingState::Open, undo);
            if t.timeout > 0 {
                let key = (ts.saturating_add(t.timeout), t.id);
                self.expiries.insert(key);
                undo.push(Undo::ExpiryAdded(key));
            }
        } else {
            self.record(&stored, t.amount, before, undo);
        }
        self.recent.transfers.insert(t.id, stored);
        undo.push(Undo::Transfer(t.id));
        Ok(())
    }

    fn resolve(
        &mut self,
        t: &Transfer,
        ts: u64,
        undo: &mut Vec<Undo>,
    ) -> Result<(), TransferError> {
        let pid = t.pending_id.ok_or(TransferError::PendingIdRequired)?;
        let p = self
            .transfer(pid)
            .ok_or(TransferError::PendingTransferNotFound)?
            .clone();
        if !p.flags.pending {
            return Err(TransferError::PendingTransferNotPending);
        }
        match self.pending_state(pid) {
            Some(PendingState::Posted) => return Err(TransferError::PendingTransferAlreadyPosted),
            Some(PendingState::Voided) => return Err(TransferError::PendingTransferAlreadyVoided),
            Some(PendingState::Expired) => return Err(TransferError::PendingTransferExpired),
            Some(PendingState::Open) | None => {}
        }
        // Deadlines are enforced at batch boundaries, when `expire` runs: a
        // reservation open at the start of a batch stays resolvable for the
        // whole batch. Every replica draws the line in the same place, which
        // is all that determinism needs.
        if t.debit != p.debit || t.credit != p.credit {
            return Err(TransferError::PendingTransferHasDifferentAccounts);
        }
        if t.ledger != p.ledger {
            return Err(TransferError::LedgerMustMatch);
        }
        let amount = match (t.flags.post_pending, t.amount) {
            (true, 0) => p.amount,
            (true, a) if a > p.amount => return Err(TransferError::ExceedsPendingAmount),
            (true, a) => a,
            (false, a) if a != 0 && a != p.amount => {
                return Err(TransferError::ExceedsPendingAmount);
            }
            (false, _) => p.amount,
        };

        // The whole reservation ends here. Posting less than was held
        // frees the rest; it is not kept back for a second post.
        let mut dr = self.accounts[&p.debit].clone();
        let mut cr = self.accounts[&p.credit].clone();
        dr.debits_pending -= p.amount;
        cr.credits_pending -= p.amount;
        if t.flags.post_pending {
            dr.debits_posted = grow(dr.debits_posted, amount)?;
            cr.credits_posted = grow(cr.credits_posted, amount)?;
        }
        check_constraints(&dr)?;
        check_constraints(&cr)?;

        let mut stored = t.clone();
        stored.amount = amount;
        stored.timestamp = ts;
        let before = if t.flags.post_pending {
            self.thread(&mut dr, &mut cr)
        } else {
            [0; 2]
        };
        self.put_account(dr, undo);
        self.put_account(cr, undo);
        let state = if t.flags.post_pending {
            PendingState::Posted
        } else {
            PendingState::Voided
        };
        self.set_pending(pid, state, undo);
        if let Some(key) = due(&p)
            && self.expiries.remove(&key)
        {
            undo.push(Undo::ExpiryRemoved(key));
        }
        if t.flags.post_pending {
            self.record(&stored, amount, before, undo);
        }
        self.recent.transfers.insert(t.id, stored);
        undo.push(Undo::Transfer(t.id));
        Ok(())
    }

    /// Lapses every open reservation whose deadline is at or before `now`.
    fn expire(&mut self, now: u64) -> Vec<TransferId> {
        let mut lapsed = Vec::new();
        while let Some(&(at, id)) = self.expiries.first() {
            if at > now {
                break;
            }
            self.expiries.pop_first();
            let p = &self.recent.transfers[&id];
            let (debit, credit, amount) = (p.debit, p.credit, p.amount);
            if let Some(a) = self.accounts.get_mut(&debit) {
                a.debits_pending -= amount;
                self.recent.touch(a);
            }
            if let Some(a) = self.accounts.get_mut(&credit) {
                a.credits_pending -= amount;
                self.recent.touch(a);
            }
            self.recent.pending.insert(id, PendingState::Expired);
            lapsed.push(id);
        }
        lapsed
    }

    fn put_account(&mut self, a: Account, undo: &mut Vec<Undo>) {
        self.recent.touch(&a);
        if let Some(prior) = self.accounts.insert(a.id, a) {
            undo.push(Undo::Account(prior));
        }
    }

    fn set_pending(&mut self, id: TransferId, state: PendingState, undo: &mut Vec<Undo>) {
        let prior = self.recent.pending.insert(id, state);
        undo.push(Undo::Pending(id, prior));
    }

    /// Makes the movement about to be recorded the latest through both
    /// accounts, and returns what was latest before.
    fn thread(&self, dr: &mut Account, cr: &mut Account) -> [u64; 2] {
        let here = self.recorded() + 1;
        [
            core::mem::replace(&mut dr.latest, here),
            core::mem::replace(&mut cr.latest, here),
        ]
    }

    fn record(&mut self, t: &Transfer, amount: u128, before: [u64; 2], undo: &mut Vec<Undo>) {
        undo.push(Undo::History(self.recent.history.len()));
        let (debit, credit) = match t.pending_id.and_then(|p| self.transfer(p)) {
            Some(p) => (p.debit, p.credit),
            None => (t.debit, t.credit),
        };
        self.recent.before.push(before);
        self.recent.history.push(Posting {
            transfer: t.id,
            debit,
            credit,
            amount,
            effective: t.effective,
            timestamp: t.timestamp,
        });
    }

    fn rollback(&mut self, undo: Vec<Undo>) {
        for u in undo.into_iter().rev() {
            match u {
                Undo::Account(a) => {
                    self.recent.touch(&a);
                    self.accounts.insert(a.id, a);
                }
                Undo::Transfer(id) => {
                    self.recent.transfers.remove(&id);
                }
                Undo::Pending(id, Some(s)) => {
                    self.recent.pending.insert(id, s);
                }
                Undo::Pending(id, None) => {
                    self.recent.pending.remove(&id);
                }
                Undo::ExpiryAdded(k) => {
                    self.expiries.remove(&k);
                }
                Undo::ExpiryRemoved(k) => {
                    self.expiries.insert(k);
                }
                Undo::History(len) => {
                    self.recent.history.truncate(len);
                    self.recent.before.truncate(len);
                }
            }
        }
    }

    /// A digest of everything the book holds: the clock, every account and
    /// its totals, every transfer and how it stands, every reservation that
    /// can lapse, and every movement, account by account and oldest first.
    /// Two books that answer any question differently have different
    /// digests, so two copies of a journal can be compared by replaying each
    /// and reading out one line.
    pub fn digest(&self) -> Digest {
        let mut transfers: Vec<Settled> = self
            .recent
            .transfers
            .values()
            .map(|t| self.recent.standing(t))
            .collect();
        transfers.sort_unstable_by_key(|s| s.transfer.id);
        let mut threads: Vec<(AccountId, &Posting)> = self
            .recent
            .history
            .iter()
            .flat_map(|p| [(p.debit, p), (p.credit, p)])
            .collect();
        threads.sort_by_key(|(account, _)| *account);
        let done: Result<Digest, core::convert::Infallible> = self.digest_of(
            transfers.into_iter().map(Ok),
            threads.into_iter().map(|(account, p)| Ok((account, *p))),
        );
        match done {
            Ok(digest) => digest,
        }
    }

    /// The same, given every transfer by id and every movement by account
    /// and age.
    pub(crate) fn digest_of<E>(
        &self,
        transfers: impl Iterator<Item = Result<Settled, E>>,
        threads: impl Iterator<Item = Result<(AccountId, Posting), E>>,
    ) -> Result<Digest, E> {
        let mut h = Domain::Book.hasher();
        h.update(&self.clock.to_le_bytes());
        h.update(&(self.accounts.len() as u64).to_le_bytes());
        for a in self.accounts.values() {
            h.update(&a.id.0.to_le_bytes());
            h.update(&a.cell.0.to_le_bytes());
            h.update(&a.ledger.0.to_le_bytes());
            h.update(&a.code.to_le_bytes());
            h.update(&[
                u8::from(a.flags.debits_must_not_exceed_credits),
                u8::from(a.flags.credits_must_not_exceed_debits),
            ]);
            for total in [
                a.debits_pending,
                a.debits_posted,
                a.credits_pending,
                a.credits_posted,
            ] {
                h.update(&total.to_le_bytes());
            }
            h.update(&a.timestamp.to_le_bytes());
        }
        let mut count = 0_u64;
        for settled in transfers {
            let Settled { transfer: t, state } = settled?;
            count += 1;
            for id in [t.id.0, t.debit.0, t.credit.0, t.amount, t.user_data] {
                h.update(&id.to_le_bytes());
            }
            h.update(&t.pending_id.map_or(0, |p| p.0).to_le_bytes());
            h.update(&t.ledger.0.to_le_bytes());
            h.update(&t.code.to_le_bytes());
            h.update(&[
                u8::from(t.flags.linked),
                u8::from(t.flags.pending),
                u8::from(t.flags.post_pending),
                u8::from(t.flags.void_pending),
                match state {
                    None => 0,
                    Some(PendingState::Open) => 1,
                    Some(PendingState::Posted) => 2,
                    Some(PendingState::Voided) => 3,
                    Some(PendingState::Expired) => 4,
                },
            ]);
            h.update(&t.timeout.to_le_bytes());
            h.update(&t.effective.to_le_bytes());
            h.update(&t.timestamp.to_le_bytes());
        }
        // Counted after them and not before, because a stream does not know
        // its length. No transfer has the id zero, so it ends them clearly.
        h.update(&0_u128.to_le_bytes());
        h.update(&count.to_le_bytes());
        h.update(&(self.expiries.len() as u64).to_le_bytes());
        for (due, id) in &self.expiries {
            h.update(&due.to_le_bytes());
            h.update(&id.0.to_le_bytes());
        }
        h.update(&self.recorded().to_le_bytes());
        for thread in threads {
            let (account, p) = thread?;
            for id in [account.0, p.transfer.0, p.debit.0, p.credit.0, p.amount] {
                h.update(&id.to_le_bytes());
            }
            h.update(&p.effective.to_le_bytes());
            h.update(&p.timestamp.to_le_bytes());
        }
        Ok(Digest(*h.finalize().as_bytes()))
    }

    /// A book as it was when a stretch of history ended.
    pub(crate) fn restored(
        accounts: BTreeMap<AccountId, Account>,
        open: Vec<Transfer>,
        clock: u64,
        recorded: u64,
    ) -> Book {
        let mut book = Book {
            accounts,
            clock,
            ..Book::default()
        };
        book.expiries = open.iter().filter_map(due).collect();
        book.recent.base = recorded;
        book.recent.hold(open);
        book.track();
        book
    }

    /// Starts noting which accounts change.
    pub(crate) fn track(&mut self) {
        self.recent.touched.get_or_insert_default();
    }

    /// Ends the current stretch of history and begins another. The one that
    /// ended before must have been let go.
    pub(crate) fn freeze(&mut self) {
        assert!(self.frozen.is_none(), "one stretch at a time");
        let room = self.recent.transfers.len();
        let next = Segment {
            transfers: HashMap::with_capacity(room),
            pending: HashMap::new(),
            held: 0,
            base: self.recorded(),
            history: Vec::with_capacity(room),
            before: Vec::with_capacity(room),
            touched: Some(HashMap::with_capacity(2 * room)),
        };
        let mut segment = core::mem::replace(&mut self.recent, next);
        let mut open: Vec<Transfer> = segment
            .pending
            .extract_if(|_, state| *state == PendingState::Open)
            .filter_map(|(id, _)| segment.transfers.remove(&id))
            .collect();
        open.sort_unstable_by_key(|t| t.id);
        self.recent.hold(open.clone());
        self.frozen = Some(Frozen {
            segment: Arc::new(segment),
            open,
            clock: self.clock,
        });
    }

    /// The stretch of history on its way to the disk.
    pub(crate) fn frozen(&self) -> Option<&Frozen> {
        self.frozen.as_ref()
    }

    /// Lets go of it, now that it is there.
    pub(crate) fn thaw(&mut self) {
        self.frozen = None;
    }

    /// The stretch being added to.
    pub(crate) fn recent(&self) -> &Segment {
        &self.recent
    }

    /// Looks up an account.
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.get(&id)
    }

    /// Looks up a transfer.
    pub fn transfer(&self, id: TransferId) -> Option<&Transfer> {
        let frozen = || self.frozen.as_ref()?.segment.transfers.get(&id);
        let found = || self.found.get(&id).map(|s| &s.transfer);
        let recent = self.recent.transfers.get(&id);
        recent.or_else(frozen).or_else(found)
    }

    /// Where a reservation stands, if `id` names one.
    pub fn pending_state(&self, id: TransferId) -> Option<PendingState> {
        let frozen = || self.frozen.as_ref()?.segment.pending.get(&id).copied();
        let found = || self.found.get(&id)?.state;
        let recent = self.recent.pending.get(&id).copied();
        recent.or_else(frozen).or_else(found)
    }

    /// The accounts whose ids lie in `ids`, in id order. A chart that
    /// numbers a cell's accounts side by side can read one cell this way
    /// without walking everybody else's.
    pub fn accounts_between(
        &self,
        ids: core::ops::RangeInclusive<AccountId>,
    ) -> impl Iterator<Item = &Account> {
        self.accounts.range(ids).map(|(_, account)| account)
    }

    /// Every account, in id order.
    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values()
    }

    /// Settled movements, in the order the book learned of them.
    pub fn postings(&self) -> &[Posting] {
        &self.recent.history
    }

    /// The settled movements into and out of one account, newest first.
    pub fn postings_of(&self, account: AccountId) -> impl Iterator<Item = &Posting> {
        let newest = self.accounts.get(&account).map_or(0, |a| a.latest);
        let mut link = newest;
        core::iter::from_fn(move || {
            let (posting, before) = self.recorded_at(link.checked_sub(1)?)?;
            link = before[usize::from(posting.credit == account)];
            Some(posting)
        })
    }

    /// How many movements were ever recorded.
    pub fn recorded(&self) -> u64 {
        self.recent.base + self.recent.history.len() as u64
    }

    fn recorded_at(&self, place: u64) -> Option<(&Posting, &[u64; 2])> {
        let older = self.frozen.as_ref().map(|f| &*f.segment);
        [Some(&self.recent), older]
            .into_iter()
            .flatten()
            .find_map(|s| {
                let at = usize::try_from(place.checked_sub(s.base)?).ok()?;
                Some((s.history.get(at)?, s.before.get(at)?))
            })
    }

    /// An account's posted credit balance as it stood on `effective`
    /// (valid time), counting only what the book knew by `known_at`
    /// (transaction time).
    ///
    /// The two clocks answer the two questions an auditor asks after a
    /// restatement: "what did you report for March 31 on April 1?" is
    /// `(20260331, t_april_1)`; "what is the truth about March 31 today?" is
    /// `(20260331, u64::MAX)`. See Tom Johnston, *Bitemporal Data*, ch. 1-3.
    pub fn credit_balance_as_of(&self, account: AccountId, effective: u32, known_at: u64) -> i128 {
        self.postings_of(account)
            .map(|p| p.toward(account, effective, known_at))
            .sum()
    }

    /// Checks every invariant the book promises. Cheap enough to run after
    /// every command in simulation; run it in production only when auditing.
    pub fn check(&self) -> Result<(), Violation> {
        self.check_given(&self.moved())
    }

    /// What the movements in memory add up to for each account, debits and
    /// credits.
    pub(crate) fn moved(&self) -> BTreeMap<AccountId, (u128, u128)> {
        let mut moved: BTreeMap<AccountId, (u128, u128)> = BTreeMap::new();
        for id in self.accounts.keys() {
            let of = moved.entry(*id).or_default();
            for p in self.postings_of(*id) {
                of.0 += if p.debit == *id { p.amount } else { 0 };
                of.1 += if p.credit == *id { p.amount } else { 0 };
            }
        }
        moved
    }

    /// The same check, given what all of history adds up to.
    pub(crate) fn check_given(
        &self,
        moved: &BTreeMap<AccountId, (u128, u128)>,
    ) -> Result<(), Violation> {
        let mut by_ledger: BTreeMap<Ledger, [Sum; 4]> = BTreeMap::new();
        let mut reserved: BTreeMap<AccountId, (u128, u128)> = BTreeMap::new();
        for (id, state) in &self.recent.pending {
            if *state == PendingState::Open {
                let t = &self.recent.transfers[id];
                reserved.entry(t.debit).or_default().0 += t.amount;
                reserved.entry(t.credit).or_default().1 += t.amount;
            }
        }
        for a in self.accounts.values() {
            let s = by_ledger.entry(a.ledger).or_default();
            s[0].add(a.debits_posted);
            s[1].add(a.credits_posted);
            s[2].add(a.debits_pending);
            s[3].add(a.credits_pending);
            if check_constraints(a).is_err() {
                return Err(Violation::ConstraintBroken(a.id));
            }
            let (d, c) = reserved.get(&a.id).copied().unwrap_or_default();
            if (d, c) != (a.debits_pending, a.credits_pending) {
                return Err(Violation::PendingDrift(a.id));
            }
            if moved.get(&a.id).copied().unwrap_or_default() != (a.debits_posted, a.credits_posted)
            {
                return Err(Violation::HistoryDrift(a.id));
            }
        }
        for (ledger, [dp, cp, dq, cq]) in by_ledger {
            if dp != cp {
                return Err(Violation::PostedImbalance(ledger));
            }
            if dq != cq {
                return Err(Violation::PendingImbalance(ledger));
            }
        }
        Ok(())
    }
}

impl Segment {
    /// Takes over reservations that are still open.
    fn hold(&mut self, open: Vec<Transfer>) {
        self.held = open.len();
        for t in open {
            self.pending.insert(t.id, PendingState::Open);
            self.transfers.insert(t.id, t);
        }
    }

    fn touch(&mut self, account: &Account) {
        if let Some(touched) = &mut self.touched {
            touched.insert(account.id, account.clone());
        }
    }

    /// A transfer of this stretch and how it stands.
    pub(crate) fn standing(&self, t: &Transfer) -> Settled {
        Settled {
            transfer: t.clone(),
            state: self.pending.get(&t.id).copied(),
        }
    }
}

/// When a reservation lapses, if it does.
fn due(t: &Transfer) -> Option<(u64, TransferId)> {
    (t.timeout > 0).then(|| (t.timestamp.saturating_add(t.timeout), t.id))
}

/// A total over many accounts. One account's total fits in a `u128`; a
/// ledger's need not, and the audit must not trip over its own addition.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Sum {
    low: u128,
    carries: u64,
}

impl Sum {
    fn add(&mut self, amount: u128) {
        let (low, carried) = self.low.overflowing_add(amount);
        self.low = low;
        self.carries += u64::from(carried);
    }
}

/// `total + by`, refused once it would pass `i128::MAX`. Running totals
/// are unsigned, balances are signed differences of them; keeping every
/// total within the signed range is what lets a balance always be exact.
fn grow(total: u128, by: u128) -> Result<u128, TransferError> {
    total
        .checked_add(by)
        .filter(|sum| *sum <= i128::MAX.unsigned_abs())
        .ok_or(TransferError::Overflow)
}

fn check_constraints(a: &Account) -> Result<(), TransferError> {
    if a.flags.debits_must_not_exceed_credits
        && a.debits_pending.saturating_add(a.debits_posted) > a.credits_posted
    {
        return Err(TransferError::ExceedsCredits);
    }
    if a.flags.credits_must_not_exceed_debits
        && a.credits_pending.saturating_add(a.credits_posted) > a.debits_posted
    {
        return Err(TransferError::ExceedsDebits);
    }
    Ok(())
}
