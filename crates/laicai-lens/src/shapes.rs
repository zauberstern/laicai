//! The shapes a payment completes among those before it in a sliding window.
//! Each also has honest reasons to exist, so this is for a person to look at.
//!
//! - A **loop** is a sequence of accounts, none twice, along which each
//!   payment is later than the one before and the last comes back to the
//!   first. Several payments between the same two accounts do not make
//!   several loops.
//! - A **spread** is one source that paid several accounts, each of which
//!   later paid the same target, this payment being the latest.
//! - A **gathering** is a payment covered by the latest payments its payer
//!   received, each at most half as large, from three payers or more.
//!
//! Nothing later changes an answer. The work for one is bounded by
//! [`Rules::steps`], and [`Seen`] says where the bound was met.
//!
//! Loops are looked for from both ends, on the side with fewer payments to
//! read, and then walked along accounts from which the way back is known to
//! be open (after 2SCENT, Kumar and Calders, VLDB 2018).

mod fans;
mod ledger;
mod rounds;

use ledger::{Account, Entry, Latest, Pairs, pair};
use rounds::Desk;

/// The most payments a loop is ever looked for with.
pub const LONGEST: usize = 8;

/// The fewest payers a gathering has.
pub const GATHERED_FROM: usize = 3;

/// A payment from one account to another. Accounts are numbered from zero,
/// best without gaps: memory is kept for the highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payment {
    /// When, in a unit of the caller's choosing. Less than `u64::MAX`.
    pub time: u64,
    /// The account that pays.
    pub from: u32,
    /// The account that is paid.
    pub to: u32,
    /// The currency, by any numbering. Amounts are compared within one.
    pub currency: u32,
    /// How much, in the currency's smallest unit.
    pub amount: u128,
}

/// How far back to look, and how hard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// How far a loop and a gathering reach back, in the unit of
    /// [`Payment::time`]. A payment exactly this old still counts.
    pub within: u64,
    /// The same for a spread; no more than `within`.
    pub spread_within: u64,
    /// The most payments a loop has, from 2 to [`LONGEST`].
    pub longest_loop: usize,
    /// How many earlier payments may be read to look for loops, for
    /// spreads and for a gathering, each.
    pub steps: usize,
}

/// A shape a payment completes, and the earlier payments that make it, each
/// by its place in the order they were added, the first being 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Money that comes back: the payments in the order it went round.
    Loop(Vec<u64>),
    /// One source, several accounts, one target.
    Spread {
        /// The source.
        source: u32,
        /// For each account on the way, the payment it received and the
        /// latest it made to the target. The last account is the payer,
        /// and its second payment the one asked about, so it has only one.
        legs: Vec<(u64, Option<u64>)>,
    },
    /// Many small payments in and this one out: the latest first.
    Gathering(Vec<u64>),
}

/// What an account paid or received in the window before a payment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// How many payments.
    pub payments: usize,
    /// How many different accounts were at the other end.
    pub parties: usize,
    /// How much together, in the currency of the payment asked about;
    /// `u128::MAX` if it is more than that.
    pub total: u128,
    /// The largest of them in that currency, or 0.
    pub largest: u128,
    /// When the first and the latest were, in any currency.
    pub times: Option<(u64, u64)>,
}

/// What was found for one payment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// How many loops it closes, by their number of payments.
    pub loops: [u64; LONGEST + 1],
    /// Loops of up to this many payments were all counted. Less than
    /// [`Rules::longest_loop`] where the bound on work was met.
    pub loops_to: usize,
    /// How many accounts each spread it completes goes through, this
    /// payer's included, for every source with more than one.
    pub spreads: Vec<usize>,
    /// Whether every source was looked at.
    pub spreads_whole: bool,
    /// How many payers the gathering it pays out has, or 0.
    pub gathered: usize,
    /// Whether the payments received were read as far as was needed.
    pub gathered_whole: bool,
    /// What the payer paid, and received, before; and the payee.
    pub payer: (Traffic, Traffic),
    /// The same for the payee.
    pub payee: (Traffic, Traffic),
    /// When this payer last paid this payee.
    pub last_paid: Option<u64>,
    /// Whether everything older than the window had been left out of the
    /// four [`Traffic`] figures.
    pub traffic_whole: bool,
    /// The shortest loop, the widest spread and the gathering, where there
    /// are any.
    pub shapes: Vec<Shape>,
}

/// A payment that is not taken: it is older than one that came before it,
/// or at `u64::MAX`, which is after everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Late {
    /// The time of the latest payment.
    pub latest: u64,
}

/// The pairs are kept in this many maps, so that one that grows moves only
/// its own part and no payment waits for all of them to be moved.
const PARTS: usize = 1024;

/// Accounts are kept in blocks for the same reason.
const BLOCK: usize = 4096;

/// How many accounts are looked over, per payment, for entries that have
/// left the window, and how many entries are dropped from each.
const SWEEP: (usize, usize) = (2, 8);

/// The payments of a sliding window, and the shapes the next one completes.
#[derive(Clone, Debug)]
pub struct Shapes {
    rules: Rules,
    accounts: Vec<Vec<Account>>,
    pairs: Vec<Pairs>,
    desk: Desk,
    latest: u64,
    added: u64,
    swept: usize,
}

impl Shapes {
    /// Nothing paid yet. Rules outside what [`Rules`] allows are brought
    /// within it.
    pub fn new(rules: Rules) -> Shapes {
        Shapes {
            rules: Rules {
                spread_within: rules.spread_within.min(rules.within),
                longest_loop: rules.longest_loop.clamp(2, LONGEST),
                ..rules
            },
            accounts: Vec::new(),
            pairs: vec![Pairs::default(); PARTS],
            desk: Desk::default(),
            latest: 0,
            added: 0,
            swept: 0,
        }
    }

    /// The rules in force.
    pub fn rules(&self) -> Rules {
        self.rules
    }

    /// How many payments were added.
    pub fn added(&self) -> u64 {
        self.added
    }

    /// What `payment` completes, and adds it. A payment from an account to
    /// itself completes nothing.
    ///
    /// # Errors
    ///
    /// The payment is older than the last one added or asked about. Nothing
    /// has changed.
    pub fn pay(&mut self, payment: Payment) -> Result<Seen, Late> {
        let seen = self.look(payment)?;
        self.put(payment);
        Ok(seen)
    }

    /// Adds `payment` without asking what it completes.
    ///
    /// # Errors
    ///
    /// As for [`Shapes::pay`].
    pub fn add(&mut self, payment: Payment) -> Result<(), Late> {
        self.on_time(payment)?;
        self.room_for(payment.from.max(payment.to));
        self.put(payment);
        Ok(())
    }

    fn on_time(&self, payment: Payment) -> Result<(), Late> {
        if payment.time < self.latest || payment.time == u64::MAX {
            return Err(Late {
                latest: self.latest,
            });
        }
        Ok(())
    }

    /// What `payment` would complete if it were made now. It is not added,
    /// but what is older than its window is let go.
    ///
    /// # Errors
    ///
    /// The payment is older than the last one added or asked about.
    pub fn look(&mut self, payment: Payment) -> Result<Seen, Late> {
        self.on_time(payment)?;
        self.latest = payment.time;
        self.room_for(payment.from.max(payment.to));
        let mut seen = Seen {
            loops_to: self.rules.longest_loop,
            spreads_whole: true,
            gathered_whole: true,
            ..Seen::default()
        };
        seen.traffic_whole = self.forget(payment);
        seen.payer = self.account(payment.from).traffic(payment.currency);
        seen.payee = self.account(payment.to).traffic(payment.currency);
        let oldest = payment.time.saturating_sub(self.rules.within);
        let last = self
            .pair(payment.from, payment.to)
            .map(|latest| latest.time);
        seen.last_paid = last.filter(|time| *time >= oldest);
        if payment.from != payment.to {
            self.loops(payment, &mut seen);
            self.spreads(payment, &mut seen);
            self.gathering(payment, &mut seen);
        }
        Ok(seen)
    }

    fn account(&self, account: u32) -> &Account {
        &self.accounts[account as usize / BLOCK][account as usize % BLOCK]
    }

    fn account_mut(&mut self, account: u32) -> &mut Account {
        &mut self.accounts[account as usize / BLOCK][account as usize % BLOCK]
    }

    fn room_for(&mut self, account: u32) {
        while self.accounts.len() * BLOCK <= account as usize {
            self.accounts.push(vec![Account::default(); BLOCK]);
        }
        let room = self.accounts.len() * BLOCK;
        self.desk.met.resize(room, (0, 0));
    }

    fn put(&mut self, payment: Payment) {
        let number = self.added;
        self.added += 1;
        self.latest = payment.time;
        self.sweep();
        if payment.from == payment.to {
            return;
        }
        let (part, key) = pair(payment.from, payment.to);
        let before = self.pairs[part].get(&key).copied();
        let mut entry = Entry {
            time: payment.time,
            before: before.map_or(0, |b| b.time.saturating_add(1)),
            before_at: before.map_or(0, |b| b.paid_at),
            number,
            amount: payment.amount,
            peer: payment.to,
            currency: payment.currency,
            followed: false,
        };
        let paid = &mut self.account_mut(payment.from).paid;
        let known = before.is_some_and(|b| paid.follow(b.paid_at));
        paid.parties += usize::from(!known);
        let paid_at = paid.next_at();
        paid.push(entry);
        entry.peer = payment.from;
        let received = &mut self.account_mut(payment.to).received;
        let known = before.is_some_and(|b| received.follow(b.received_at));
        received.parties += usize::from(!known);
        let received_at = received.next_at();
        received.push(entry);
        self.pairs[part].insert(
            key,
            Latest {
                time: payment.time,
                number,
                paid_at,
                received_at,
            },
        );
    }

    /// Drops what has left the window from the lists of both accounts of
    /// `payment`, and says whether that is all of it.
    fn forget(&mut self, payment: Payment) -> bool {
        let oldest = payment.time.saturating_sub(self.rules.within);
        let steps = self.rules.steps;
        let mut whole = true;
        for account in [payment.from, payment.to] {
            whole &= self.drop_paid(account, oldest, steps);
            whole &= self.drop_received(account, oldest, steps);
        }
        whole
    }

    /// Looks over a few accounts for what has left the window, so that one
    /// nobody pays any more does not keep its entries for ever.
    fn sweep(&mut self) {
        let accounts = self.accounts.len() * BLOCK;
        let oldest = self.latest.saturating_sub(self.rules.within);
        for _ in 0..SWEEP.0 {
            self.swept = if self.swept + 1 < accounts {
                self.swept + 1
            } else {
                0
            };
            let account = u32::try_from(self.swept).unwrap_or(0);
            self.drop_paid(account, oldest, SWEEP.1);
            self.drop_received(account, oldest, SWEEP.1);
        }
    }

    fn drop_paid(&mut self, account: u32, oldest: u64, most: usize) -> bool {
        for _ in 0..most {
            let Some(entry) = self.account_mut(account).paid.pop_before(oldest) else {
                return true;
            };
            if !entry.followed {
                let (part, key) = pair(account, entry.peer);
                self.pairs[part].remove(&key);
            }
        }
        let side = &self.account(account).paid;
        side.entries.front().is_none_or(|e| e.time >= oldest)
    }

    fn drop_received(&mut self, account: u32, oldest: u64, most: usize) -> bool {
        let side = &mut self.account_mut(account).received;
        for _ in 0..most {
            if side.pop_before(oldest).is_none() {
                return true;
            }
        }
        side.entries.front().is_none_or(|e| e.time >= oldest)
    }
}
