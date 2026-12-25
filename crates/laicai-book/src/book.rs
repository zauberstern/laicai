//! The state machine.
//!
//! A [`Book`] is a pure function of the commands it has been given: same
//! commands, same order, same book, on any machine. There is no wall clock,
//! no randomness and no iteration over hash-ordered collections anywhere in
//! here. That single property is what lets the simulator replay a failure
//! from a seed, lets the journal rebuild the book after a crash, and would
//! let a replicated deployment keep many copies in lockstep (state machine
//! replication; see Liskov and Cowling, *Viewstamped Replication Revisited*).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use laicai_core::{AccountId, Digest, Domain, TransferId};

use crate::model::{
    Account, AccountError, Ledger, PendingState, Transfer, TransferError, TransferFlags, signed,
};
use crate::stretch::{Kind, Names, Segment, Settled, due, narrow, wide};
use crate::table::{Hash, Index, Rows, shared};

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
    /// recorded for it, or those do not lead from the latest to the first.
    HistoryDrift(AccountId),
}

/// How many transfers a batch may have and still keep its accounts' places
/// on the stack. A trade in a market is this many or fewer.
const FEW: usize = 8;

/// Places where an account's row may be noted, to be found without hashing.
const NEAR: u128 = 1 << 13;

/// With more accounts than this, looking there first mostly finds another,
/// and nothing is noted any more.
const MANY: usize = 1 << 14;

/// With fewer than this, the index is as small, and a book in which little
/// happens is spared a table of 32 KB.
const SOME: usize = 1 << 8;

/// The place for `id`. Ids of one kind numbered in turn have places of
/// their own. Any that share one are found through the index.
fn near(id: AccountId) -> usize {
    let mixed = (id.0 << 2) ^ (id.0 >> 96);
    usize::try_from(mixed % NEAR).expect("it is less than NEAR")
}

/// The book.
///
/// By itself it keeps everything it was ever told in memory. Under a
/// [`PagedBook`](crate::PagedBook) it hands what is settled over to the disk
/// from time to time, and what it says about transfers and movements is then
/// about the rest: ask the `PagedBook`.
#[derive(Clone, Debug, Default)]
pub struct Book {
    accounts: Accounts,
    /// What happened since history was last handed over.
    recent: Segment,
    /// History on its way to the disk.
    frozen: Option<Frozen>,
    /// Transfers on the disk that the command being executed asks about.
    found: BTreeMap<TransferId, Settled>,
    expiries: BTreeSet<(u64, TransferId)>,
    clock: u64,
}

/// Every account. A row is never removed, so its number is good for as long
/// as the book is.
#[derive(Clone, Debug, Default)]
struct Accounts {
    rows: Rows<Held>,
    index: Index,
    /// One more than the row of an account, at [`near`] its id;
    /// zero for none. Looked at before the index, and empty in a book of [`MANY`].
    near: Vec<u32>,
    /// How many of the first rows are in id order already, which is all of
    /// them after a restart and where numbers are given out in turn.
    sorted: usize,
    /// The order of the others. Only opening an account changes it.
    ordered: BTreeMap<AccountId, usize>,
    /// The accounts that changed in this stretch, if anybody will want to
    /// know.
    touched: Option<Vec<usize>>,
    /// Which stretch this is.
    stretch: u32,
}

/// On two cache lines, side by side, and never on three.
#[derive(Clone, Debug)]
#[repr(align(128))]
pub(crate) struct Held {
    account: Account,
    /// The last stretch in which it changed.
    touched: u32,
}

impl From<Account> for Held {
    fn from(account: Account) -> Held {
        Held {
            account,
            touched: 0,
        }
    }
}

impl Accounts {
    /// All of these, which are given in id order, put in place by as many
    /// as `hands` threads.
    fn ordered(parts: &[Vec<Held>], hands: usize) -> Accounts {
        let empty = Index::default();
        let entries = shared(parts.iter().collect(), hands, |part| {
            empty.entries(part.iter().map(|held| held.account.id.0))
        });
        let mut sorted = 0;
        let entries: Vec<_> = parts
            .iter()
            .zip(entries)
            .map(|(part, entries)| {
                let base = sorted;
                sorted += part.len();
                (base, entries)
            })
            .collect();
        let mut accounts = Accounts {
            rows: Rows::joined(parts, hands),
            index: empty.filled(&entries, hands),
            sorted,
            ..Accounts::default()
        };
        if sorted <= MANY {
            for (at, held) in parts.iter().flatten().enumerate() {
                accounts.note(held.account.id, at);
            }
        }
        accounts
    }

    /// Notes the row of an account where [`Accounts::place`] looks first.
    fn note(&mut self, id: AccountId, at: usize) {
        if at >= MANY {
            self.near = Vec::new();
            return;
        }
        if at == SOME {
            self.near = vec![0; usize::try_from(NEAR).expect("it is small")];
            for at in 0..SOME {
                self.near[near(self.rows[at].account.id)] = narrow(at + 1);
            }
        }
        if let Some(place) = self.near.get_mut(near(id)) {
            *place = narrow(at + 1);
        }
    }

    fn place(&self, id: AccountId) -> Option<usize> {
        let is_it = |at: usize| self.rows[at].account.id == id;
        let noted = self.near.get(near(id)).and_then(|row| row.checked_sub(1));
        if let Some(at) = noted.and_then(|row| usize::try_from(row).ok())
            && is_it(at)
        {
            return Some(at);
        }
        self.index.find(self.index.hash(id.0), is_it)
    }

    fn get(&self, id: AccountId) -> Option<&Account> {
        Some(&self.rows[self.place(id)?].account)
    }

    fn open(&mut self, account: Account) {
        let id = account.id;
        let touched = self.stretch;
        let at = self.rows.push(Held { account, touched });
        self.index.insert(self.index.hash(id.0), at);
        self.note(id, at);
        if self.sorted == at && (at == 0 || self.rows[at - 1].account.id < id) {
            self.sorted += 1;
        } else {
            self.ordered.insert(id, at);
        }
        self.touched.iter_mut().for_each(|all| all.push(at));
    }

    /// An account that is about to change.
    fn changing(&mut self, at: usize) -> &mut Account {
        let held = &mut self.rows[at];
        if let Some(touched) = &mut self.touched
            && held.touched != self.stretch
        {
            held.touched = self.stretch;
            touched.push(at);
        }
        &mut held.account
    }

    /// The accounts whose ids lie in `ids`, in id order.
    fn between(&self, ids: core::ops::RangeInclusive<AccountId>) -> impl Iterator<Item = &Account> {
        let from = self.sorted_below(|id| id < *ids.start());
        let to = self.sorted_below(|id| id <= *ids.end());
        let mut sorted = (from..to).peekable();
        let mut others = self.ordered.range(ids).peekable();
        std::iter::from_fn(move || {
            let at = match (sorted.peek(), others.peek()) {
                (Some(at), Some((id, _))) if self.rows[*at].account.id < **id => sorted.next(),
                (_, Some(_)) => others.next().map(|(_, at)| *at),
                (_, None) => sorted.next(),
            };
            at.map(|at| &self.rows[at].account)
        })
    }

    /// How many of the sorted rows come before the first whose id is not `low`.
    fn sorted_below(&self, low: impl Fn(AccountId) -> bool) -> usize {
        let (mut from, mut to) = (0, self.sorted);
        while from < to {
            let middle = usize::midpoint(from, to);
            if low(self.rows[middle].account.id) {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        from
    }
}

impl Names for Accounts {
    fn name(&self, row: u32) -> (AccountId, Ledger) {
        let account = &self.rows[wide(row)].account;
        (account.id, account.ledger)
    }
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
        // Nearly always there is nothing to hand in, or to clear after.
        if !found.is_empty() {
            self.found = found;
        }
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
        if !self.found.is_empty() {
            self.found.clear();
        }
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
            } else if let Some(existing) = self.accounts.get(a.id) {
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
                self.accounts.open(a);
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
        // An order that only waits, or is given up, is one transfer. It has
        // no chain to look for and nothing to take back.
        if let [t] = transfers
            && !t.flags.linked
        {
            let places = [t.debit, t.credit].map(|id| self.accounts.place(id));
            if let Err(e) = self.apply(t, places, base) {
                reply.transfer_errors.push((0, e));
            }
            self.clock = end;
            return reply;
        }

        // A batch that ends inside a chain is refused whole for that chain:
        // half a corporate action is worse than none.
        let open_tail = transfers
            .iter()
            .rposition(|t| !t.flags.linked)
            .map_or(0, |p| p + 1);
        // A few transfers have their places on the stack.
        let mut few = [[None; 2]; FEW];
        let many;
        let places: &[[Option<usize>; 2]] = if transfers.len() <= FEW {
            for (place, t) in few.iter_mut().zip(transfers) {
                *place = [t.debit, t.credit].map(|id| self.accounts.place(id));
            }
            &few[..transfers.len()]
        } else {
            many = self.places(transfers);
            &many
        };
        let mut i = 0;
        while i < open_tail {
            let start = i;
            let mut failed: Option<(usize, TransferError)> = None;
            loop {
                let t = &transfers[i];
                if failed.is_none()
                    && let Err(e) = self.apply(t, places[i], base + i as u64)
                {
                    failed = Some((i, e));
                }
                i += 1;
                if !t.flags.linked {
                    break;
                }
            }
            if let Some((at, err)) = failed {
                // Those before the one that failed went through, and each
                // says by itself how to take it back.
                for places in places[start..at].iter().rev() {
                    self.take_back(*places);
                }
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

    /// Where the accounts of each transfer are, debit and credit. Finding
    /// them for all at once lets the processor wait for many at a time.
    fn places(&self, transfers: &[Transfer]) -> Vec<[Option<usize>; 2]> {
        let place = |t: &Transfer| [t.debit, t.credit].map(|id| self.accounts.place(id));
        transfers.iter().map(place).collect()
    }

    fn apply(
        &mut self,
        t: &Transfer,
        places: [Option<usize>; 2],
        ts: u64,
    ) -> Result<(), TransferError> {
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
        // Hashed once, to look for it here and to enter it if it is new.
        let hash = self.recent.hash(t.id);
        let recent = self.recent.find(hash, t.id);
        let recent = recent.map(|at| self.recent.settled_at(at, &self.accounts).transfer);
        if let Some(existing) = recent.or_else(|| self.transfer_before(t.id)) {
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
            return Err(if probe == existing {
                TransferError::Exists
            } else {
                TransferError::ExistsWithDifferentFields
            });
        }
        if post_pending || void_pending {
            self.resolve(t, hash, places, ts)
        } else {
            self.reserve_or_post(t, hash, places, ts)
        }
    }

    /// A transfer the stretch in memory does not have.
    fn transfer_before(&self, id: TransferId) -> Option<Transfer> {
        self.standing_before(id).map(|s| s.transfer)
    }

    fn reserve_or_post(
        &mut self,
        t: &Transfer,
        hash: Hash,
        [debit, credit]: [Option<usize>; 2],
        ts: u64,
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
        let debit = debit.ok_or(TransferError::DebitAccountNotFound)?;
        let credit = credit.ok_or(TransferError::CreditAccountNotFound)?;
        let [dr, cr] = [debit, credit].map(|at| &self.accounts.rows[at].account);
        if dr.ledger != cr.ledger || dr.ledger != t.ledger {
            return Err(TransferError::LedgerMustMatch);
        }
        if dr.cell != cr.cell {
            return Err(TransferError::CellsMustMatch);
        }
        let mut dr = dr.clone();
        let mut cr = cr.clone();
        move_value(&mut dr, &mut cr, t.amount, t.flags.pending)?;

        let mut stored = t.clone();
        stored.timestamp = ts;
        let before = if t.flags.pending {
            [0; 2]
        } else {
            self.thread(&mut dr, &mut cr)
        };
        *self.accounts.changing(debit) = dr;
        *self.accounts.changing(credit) = cr;
        let kind = if t.flags.pending {
            self.expiries.extend(due(&stored));
            Kind::Hold(PendingState::Open)
        } else {
            Kind::Move
        };
        let parties = [debit, credit].map(narrow);
        self.recent.enter(hash, stored, kind, parties, before);
        Ok(())
    }

    fn resolve(
        &mut self,
        t: &Transfer,
        hash: Hash,
        [debit, credit]: [Option<usize>; 2],
        ts: u64,
    ) -> Result<(), TransferError> {
        let pid = t.pending_id.ok_or(TransferError::PendingIdRequired)?;
        // An open reservation is handed on from stretch to stretch, so one
        // that can still end is here, and is looked up this once.
        let held = self.recent.place(pid);
        let kind = if let Some(at) = held {
            self.recent.kind(at)
        } else {
            let before = self.standing_before(pid);
            let before = before.ok_or(TransferError::PendingTransferNotFound)?;
            before.state.map_or(Kind::Move, Kind::Hold)
        };
        match kind {
            Kind::Move | Kind::Post | Kind::Void => {
                return Err(TransferError::PendingTransferNotPending);
            }
            Kind::Hold(PendingState::Posted) => {
                return Err(TransferError::PendingTransferAlreadyPosted);
            }
            Kind::Hold(PendingState::Voided) => {
                return Err(TransferError::PendingTransferAlreadyVoided);
            }
            Kind::Hold(PendingState::Expired) => return Err(TransferError::PendingTransferExpired),
            Kind::Hold(PendingState::Open) => {}
        }
        let at = held.expect("it is open");
        // Deadlines are enforced at batch boundaries, when `expire` runs: a
        // reservation open at the start of a batch stays resolvable for the
        // whole batch. Every replica draws the line in the same place, which
        // is all that determinism needs.
        let parties = self.recent.parties_at(at);
        let [Some(debit), Some(credit)] = [debit, credit] else {
            return Err(TransferError::PendingTransferHasDifferentAccounts);
        };
        if [debit, credit].map(narrow) != parties {
            return Err(TransferError::PendingTransferHasDifferentAccounts);
        }
        if t.ledger != self.accounts.rows[debit].account.ledger {
            return Err(TransferError::LedgerMustMatch);
        }
        let reserved = self.recent.amount(at);
        let amount = match (t.flags.post_pending, t.amount) {
            (true, 0) => reserved,
            (true, a) if a > reserved => return Err(TransferError::ExceedsPendingAmount),
            (true, a) => a,
            (false, a) if a != 0 && a != reserved => {
                return Err(TransferError::ExceedsPendingAmount);
            }
            (false, _) => reserved,
        };

        // The whole reservation ends here. Posting less than was held
        // frees the rest; it is not kept back for a second post.
        let [mut dr, mut cr] = [debit, credit].map(|at| self.accounts.rows[at].account.clone());
        let settled = if t.flags.post_pending { amount } else { 0 };
        settle(&mut dr, &mut cr, reserved, settled)?;

        let mut stored = t.clone();
        stored.amount = amount;
        stored.timestamp = ts;
        let before = if t.flags.post_pending {
            self.thread(&mut dr, &mut cr)
        } else {
            [0; 2]
        };
        *self.accounts.changing(debit) = dr;
        *self.accounts.changing(credit) = cr;
        let (state, kind) = if t.flags.post_pending {
            (PendingState::Posted, Kind::Post)
        } else {
            (PendingState::Voided, Kind::Void)
        };
        self.recent.stands(at, state);
        if let Some(key) = self.recent.due(at) {
            self.expiries.remove(&key);
        }
        self.recent
            .enter(hash, stored, kind, [narrow(at); 2], before);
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
            let at = self.recent.place(id).expect("it is open");
            self.recent.stands(at, PendingState::Expired);
            let amount = self.recent.amount(at);
            let [debit, credit] = self.recent.parties_at(at).map(wide);
            let mut dr = self.accounts.rows[debit].account.clone();
            let mut cr = self.accounts.rows[credit].account.clone();
            release(&mut dr, &mut cr, amount);
            *self.accounts.changing(debit) = dr;
            *self.accounts.changing(credit) = cr;
            lapsed.push(id);
        }
        lapsed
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

    /// Takes back the last transfer entered, which was applied in this
    /// batch. Its row, and the movement if it made one, say all it changed.
    fn take_back(&mut self, places: [Option<usize>; 2]) {
        let t = self.recent.take_back();
        // What the reservation it ended had held, if it ended one.
        let mut held = 0;
        if let Some(at) = t.ended {
            self.recent.stands(at, PendingState::Open);
            held = self.recent.amount(at);
            self.expiries.extend(self.recent.due(at));
        } else if let Some(key) = t.due {
            self.expiries.remove(&key);
        }
        let pending = matches!(t.kind, Kind::Hold(_));
        // A reservation and a void record no movement.
        let before = matches!(t.kind, Kind::Move | Kind::Post).then_some(t.before);
        let [debit, credit] = places.map(|at| at.expect("it was found"));
        let dr = self.accounts.changing(debit);
        dr.debits_pending += held;
        if pending {
            dr.debits_pending -= t.amount;
        }
        if let Some([latest, _]) = before {
            dr.debits_posted -= t.amount;
            dr.latest = latest;
        }
        let cr = self.accounts.changing(credit);
        cr.credits_pending += held;
        if pending {
            cr.credits_pending -= t.amount;
        }
        if let Some([_, latest]) = before {
            cr.credits_posted -= t.amount;
            cr.latest = latest;
        }
    }

    /// A digest of everything the book holds: the clock, every account and
    /// its totals, every transfer and how it stands, every reservation that
    /// can lapse, and every movement, account by account and oldest first.
    /// Two books that answer any question differently have different
    /// digests, so two copies of a journal can be compared by replaying each
    /// and reading out one line.
    pub fn digest(&self) -> Digest {
        let mut transfers: Vec<Settled> = self.recent.settled(&self.accounts).collect();
        transfers.sort_unstable_by_key(|s| s.transfer.id);
        let mut threads: Vec<(AccountId, Posting)> = self
            .postings()
            .flat_map(|p| [(p.debit, p), (p.credit, p)])
            .collect();
        threads.sort_by_key(|(account, _)| *account);
        let done: Result<Digest, core::convert::Infallible> =
            self.digest_of(transfers.into_iter().map(Ok), threads.into_iter().map(Ok));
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
        h.update(&(self.accounts.rows.len() as u64).to_le_bytes());
        for a in self.accounts() {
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
        accounts: &[Vec<Held>],
        open: Vec<Transfer>,
        clock: u64,
        recorded: u64,
        hands: usize,
    ) -> Book {
        let mut book = Book {
            clock,
            ..Book::default()
        };
        book.accounts = Accounts::ordered(accounts, hands);
        book.expiries = open.iter().filter_map(due).collect();
        book.recent.base = recorded;
        book.track();
        book.hold(open);
        book
    }

    /// Starts noting what will go to the disk: which accounts change, and
    /// what those of each transfer are called. Nothing has happened yet.
    pub(crate) fn track(&mut self) {
        if self.accounts.touched.is_none() {
            self.recent.spell();
            self.accounts.touched = Some(Vec::new());
            self.accounts.stretch += 1;
        }
    }

    /// How many accounts changed in this stretch.
    pub(crate) fn touched(&self) -> usize {
        self.accounts.touched.as_ref().map_or(0, Vec::len)
    }

    /// Ends the current stretch of history and begins another. The one that
    /// ended before must have been let go.
    pub(crate) fn freeze(&mut self) {
        assert!(self.frozen.is_none(), "one stretch at a time");
        let accounts = &mut self.accounts;
        let touched = accounts.touched.replace(Vec::new()).unwrap_or_default();
        accounts.stretch += 1;
        self.recent.accounts = touched
            .into_iter()
            .map(|at| accounts.rows[at].account.clone())
            .collect();
        self.recent.ended = true;
        let next = self.recent.next();
        let segment = core::mem::replace(&mut self.recent, next);
        let mut open: Vec<Transfer> = segment.open(&self.accounts).collect();
        open.sort_unstable_by_key(|t| t.id);
        self.hold(open.clone());
        self.frozen = Some(Frozen {
            segment: Arc::new(segment),
            open,
            clock: self.clock,
        });
    }

    /// Takes over reservations that are still open.
    fn hold(&mut self, open: Vec<Transfer>) {
        self.recent.held = open.len();
        for t in open {
            let party = |id| narrow(self.accounts.place(id).expect("the reservation has them"));
            let parties = [t.debit, t.credit].map(party);
            let hash = self.recent.hash(t.id);
            let open = Kind::Hold(PendingState::Open);
            self.recent.enter(hash, t, open, parties, [0; 2]);
        }
    }

    /// The stretch of history on its way to the disk.
    pub(crate) fn frozen(&self) -> Option<&Frozen> {
        self.frozen.as_ref()
    }

    /// Lets go of it, now that it is there.
    pub(crate) fn thaw(&mut self) {
        self.frozen = None;
    }

    /// What the accounts are called that a stretch of this book names.
    pub(crate) fn names(&self) -> &impl Names {
        &self.accounts
    }

    /// The stretch being added to.
    pub(crate) fn recent(&self) -> &Segment {
        &self.recent
    }

    /// Looks up an account.
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.get(id)
    }

    /// Looks up a transfer.
    pub fn transfer(&self, id: TransferId) -> Option<Transfer> {
        self.standing(id).map(|s| s.transfer)
    }

    /// Where a reservation stands, if `id` names one.
    pub fn pending_state(&self, id: TransferId) -> Option<PendingState> {
        self.standing(id)?.state
    }

    /// Whether a transfer is in memory.
    pub(crate) fn has(&self, id: TransferId) -> bool {
        let frozen = || self.frozen.as_ref()?.segment.place(id);
        self.recent.place(id).or_else(frozen).is_some()
    }

    /// A transfer and how it stands. The latest stretch to have it is right.
    pub(crate) fn standing(&self, id: TransferId) -> Option<Settled> {
        let recent = self.recent.place(id);
        let recent = recent.map(|at| self.recent.settled_at(at, &self.accounts));
        recent.or_else(|| self.standing_before(id))
    }

    /// The same, for one the latest stretch does not have.
    fn standing_before(&self, id: TransferId) -> Option<Settled> {
        let frozen = || {
            let segment = &self.frozen.as_ref()?.segment;
            Some(segment.settled_at(segment.place(id)?, &self.accounts))
        };
        frozen().or_else(|| self.found.get(&id).cloned())
    }

    /// Every reservation still open, in id order.
    pub fn open_reservations(&self) -> Vec<Transfer> {
        // One still open moves on with every stretch, so the latest has all.
        let mut open: Vec<Transfer> = self.recent.open(&self.accounts).collect();
        open.sort_unstable_by_key(|t| t.id);
        open
    }

    /// The accounts whose ids lie in `ids`, in id order. A chart that
    /// numbers a cell's accounts side by side can read one cell this way
    /// without walking everybody else's.
    pub fn accounts_between(
        &self,
        ids: core::ops::RangeInclusive<AccountId>,
    ) -> impl Iterator<Item = &Account> {
        self.accounts.between(ids)
    }

    /// Every account, in id order.
    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts
            .between(AccountId(u128::MIN)..=AccountId(u128::MAX))
    }

    /// Settled movements, in the order the book learned of them.
    pub fn postings(&self) -> impl ExactSizeIterator<Item = Posting> {
        self.recent.postings(&self.accounts)
    }

    /// The settled movements into and out of one account, newest first.
    pub fn postings_of(&self, account: AccountId) -> impl Iterator<Item = Posting> {
        self.chain(account)
    }

    /// The same, for whoever wants to go on where memory ends.
    pub(crate) fn chain(&self, account: AccountId) -> Chain<'_> {
        Chain {
            book: self,
            account,
            link: self.accounts.get(account).map_or(0, |a| a.latest),
        }
    }

    /// How many movements were ever recorded.
    pub fn recorded(&self) -> u64 {
        self.recent.recorded()
    }

    /// The movement at a place in history, and one more than the place of
    /// the one before it for its debit account and its credit account.
    fn recorded_at(&self, place: u64) -> Option<(Posting, [u64; 2])> {
        let older = self.frozen.as_ref().map(|f| &*f.segment);
        [Some(&self.recent), older]
            .into_iter()
            .flatten()
            .find_map(|s| {
                let at = usize::try_from(place.checked_sub(s.base)?).ok()?;
                (at < s.moved()).then(|| s.movement(s.mover(at), &self.accounts))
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
        for Account { id, .. } in self.accounts() {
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
        for t in self.recent.open(&self.accounts) {
            reserved.entry(t.debit).or_default().0 += t.amount;
            reserved.entry(t.credit).or_default().1 += t.amount;
        }
        for a in self.accounts() {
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

/// One account's movements, newest first, as far back as memory goes.
pub(crate) struct Chain<'a> {
    book: &'a Book,
    account: AccountId,
    /// One more than the place of the next; zero if there is none.
    pub(crate) link: u64,
}

impl Iterator for Chain<'_> {
    type Item = Posting;

    fn next(&mut self) -> Option<Posting> {
        let (posting, before) = self.book.recorded_at(self.link.checked_sub(1)?)?;
        self.link = before[usize::from(posting.credit == self.account)];
        Some(posting)
    }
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

/// Debits `dr` and credits `cr` by `amount`, as a reservation or for good.
/// On an error the two are not to be used: the caller works on copies.
fn move_value(
    dr: &mut Account,
    cr: &mut Account,
    amount: u128,
    pending: bool,
) -> Result<(), TransferError> {
    if pending {
        dr.debits_pending = grow(dr.debits_pending, amount)?;
        cr.credits_pending = grow(cr.credits_pending, amount)?;
    } else {
        dr.debits_posted = grow(dr.debits_posted, amount)?;
        cr.credits_posted = grow(cr.credits_posted, amount)?;
    }
    check_constraints(dr)?;
    check_constraints(cr)
}

/// Frees a reservation of `held` between `dr` and `cr`.
fn release(dr: &mut Account, cr: &mut Account, held: u128) {
    dr.debits_pending -= held;
    cr.credits_pending -= held;
}

/// Ends a reservation of `held` between `dr` and `cr`, moving `settled`
/// of it for good and freeing the rest. Works on copies, like
/// [`move_value`].
fn settle(
    dr: &mut Account,
    cr: &mut Account,
    held: u128,
    settled: u128,
) -> Result<(), TransferError> {
    release(dr, cr, held);
    dr.debits_posted = grow(dr.debits_posted, settled)?;
    cr.credits_posted = grow(cr.credits_posted, settled)?;
    check_constraints(dr)?;
    check_constraints(cr)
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

#[cfg(kani)]
mod proofs;
