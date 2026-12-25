//! The shapes a payment completes among the payments before it.
//!
//! Laundered money moves in shapes that single payments do not show. It
//! comes back round a loop, it is spread through several accounts to one,
//! or it arrives in many small payments and leaves as one. [`Shapes`] keeps
//! the payments of a sliding window and says, for the next one, which such
//! shapes it completes and which payments make them. Every shape here also
//! has honest reasons to exist: this is something for a person to look at.
//!
//! What is counted, within the window and in the order of time:
//!
//! * a **loop** is a sequence of accounts, none of them twice, along which
//!   each payment is later than the one before and the last comes back to
//!   where the first began. Several payments between the same two accounts
//!   do not make several loops;
//! * a **spread** is one source that paid several accounts, each of which
//!   later paid the same target, this payment being the latest to do so;
//! * a **gathering** is a payment covered by the latest payments its payer
//!   received, each at most half as large, from three payers or more.
//!
//! An answer depends on earlier payments only, so nothing that comes later
//! can change it. The work for one answer is bounded by [`Rules::steps`],
//! however busy an account is. Where the bound is met, [`Seen`] says so:
//! what it counts is there, and there may be more.
//!
//! Loops are looked for from both ends. The latest time at which money
//! could leave an account and still come round is worked out backwards from
//! the payer, the earliest at which it could arrive forwards from the
//! payee, always on the side with fewer payments to read. The loops are
//! then walked along accounts from which the way back is known to be open,
//! an idea of Kumar and Calders' 2SCENT (VLDB 2018).

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

/// The most payments a loop is ever looked for with.
pub const LONGEST: usize = 8;

/// The fewest payers a gathering has.
pub const GATHERED_FROM: usize = 3;

/// The fewest accounts a spread goes through.
pub const SPREAD_THROUGH: usize = 2;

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

/// One payment as one of its two accounts has it.
#[derive(Clone, Copy, Debug)]
struct Entry {
    time: u64,
    /// One more than the time of the payment before it between the same two
    /// accounts, or 0 if there is none.
    before: u64,
    /// Where that payment is in the payer's list, if `before` is not 0.
    before_at: u64,
    number: u64,
    amount: u128,
    peer: u32,
    currency: u32,
    /// Whether a later payment went between the same two accounts.
    followed: bool,
}

/// The payments an account made, or those it received, oldest first.
#[derive(Clone, Debug, Default)]
struct Side {
    entries: VecDeque<Entry>,
    /// How many were taken off the front.
    gone: u64,
    parties: usize,
    /// What they come to in each currency, in the currencies' order.
    purses: Vec<Purse>,
}

/// The money of one currency on a [`Side`].
#[derive(Clone, Debug, Default)]
struct Purse {
    currency: u32,
    payments: usize,
    /// Their sum, and how often it went past what a number holds.
    total: u128,
    over: u64,
    /// By number, each payment that is larger than all after it.
    largest: VecDeque<(u64, u128)>,
}

impl Side {
    fn next_at(&self) -> u64 {
        self.gone + self.entries.len() as u64
    }

    fn at(&self, at: u64) -> Option<&Entry> {
        let index = usize::try_from(at.checked_sub(self.gone)?).ok()?;
        self.entries.get(index)
    }

    fn follow(&mut self, at: u64) -> bool {
        let Some(index) = at
            .checked_sub(self.gone)
            .and_then(|i| usize::try_from(i).ok())
        else {
            return false;
        };
        match self.entries.get_mut(index) {
            Some(entry) => {
                entry.followed = true;
                true
            }
            None => false,
        }
    }

    /// Those from `from` on, oldest first.
    fn since(&self, from: u64) -> impl Iterator<Item = &Entry> {
        let first = self.entries.partition_point(|e| e.time < from);
        self.entries.range(first..)
    }

    /// Those from `from` on and before `until`, latest first.
    fn back(&self, from: u64, until: u64) -> impl Iterator<Item = &Entry> {
        let end = match self.entries.back() {
            Some(last) if last.time >= until => self.entries.partition_point(|e| e.time < until),
            _ => self.entries.len(),
        };
        self.entries
            .range(..end)
            .rev()
            .take_while(move |e| e.time >= from)
    }

    fn push(&mut self, entry: Entry) {
        let at = self
            .purses
            .binary_search_by_key(&entry.currency, |p| p.currency);
        let at = at.unwrap_or_else(|at| {
            let currency = entry.currency;
            self.purses.insert(
                at,
                Purse {
                    currency,
                    ..Purse::default()
                },
            );
            at
        });
        let purse = &mut self.purses[at];
        let (total, over) = purse.total.overflowing_add(entry.amount);
        purse.total = total;
        purse.over += u64::from(over);
        purse.payments += 1;
        while purse
            .largest
            .back()
            .is_some_and(|(_, amount)| *amount <= entry.amount)
        {
            purse.largest.pop_back();
        }
        purse.largest.push_back((entry.number, entry.amount));
        self.entries.push_back(entry);
    }

    /// Takes off the first if it is from before `oldest`.
    fn pop_before(&mut self, oldest: u64) -> Option<Entry> {
        let entry = *self.entries.front().filter(|e| e.time < oldest)?;
        self.entries.pop_front();
        self.gone += 1;
        self.parties -= usize::from(!entry.followed);
        let at = self
            .purses
            .binary_search_by_key(&entry.currency, |p| p.currency);
        if let Ok(at) = at {
            let purse = &mut self.purses[at];
            let (total, under) = purse.total.overflowing_sub(entry.amount);
            purse.total = total;
            purse.over -= u64::from(under);
            purse.payments -= 1;
            if purse
                .largest
                .front()
                .is_some_and(|(number, _)| *number == entry.number)
            {
                purse.largest.pop_front();
            }
            if purse.payments == 0 {
                self.purses.remove(at);
            }
        }
        Some(entry)
    }

    fn traffic(&self, currency: u32) -> Traffic {
        let purse = self.purses.binary_search_by_key(&currency, |p| p.currency);
        let purse = purse.ok().map(|at| &self.purses[at]);
        let ends = self.entries.front().zip(self.entries.back());
        Traffic {
            payments: self.entries.len(),
            parties: self.parties,
            total: purse.map_or(0, |p| if p.over > 0 { u128::MAX } else { p.total }),
            largest: purse
                .and_then(|p| p.largest.front())
                .map_or(0, |(_, amount)| *amount),
            times: ends.map(|(first, last)| (first.time, last.time)),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Account {
    paid: Side,
    received: Side,
}

impl Account {
    fn traffic(&self, currency: u32) -> (Traffic, Traffic) {
        (self.paid.traffic(currency), self.received.traffic(currency))
    }
}

/// The latest payment from one account to another.
#[derive(Clone, Copy, Debug)]
struct Latest {
    time: u64,
    number: u64,
    /// Its places in the payer's list and in the payee's.
    paid_at: u64,
    received_at: u64,
}

/// Mixes a pair of account numbers. The numbers are the caller's own, given
/// out in order, so nobody outside chooses them to collide.
#[derive(Clone, Copy, Debug, Default)]
struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        let x = (self.0.rotate_left(5) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = x ^ (x >> 32);
    }
}

type Pairs = HashMap<u64, Latest, BuildHasherDefault<Mix>>;

/// The pairs are kept in this many maps, so that one that grows moves only
/// its own part and no payment waits for all of them to be moved.
const PARTS: usize = 1024;

/// Accounts are kept in blocks for the same reason.
const BLOCK: usize = 4096;

/// How many accounts are looked over, per payment, for entries that have
/// left the window, and how many entries are dropped from each.
const SWEEP: (usize, usize) = (2, 8);

/// What a search knows of an account it has come across.
#[derive(Clone, Copy, Debug)]
struct Known {
    /// The earliest time at which money can go on from here, having come
    /// from the payee; `u64::MAX` if it cannot come here.
    from: u64,
    /// By number of payments still allowed: one more than the time of the
    /// latest payment from here that makes it back to the payer. Money has
    /// to come in before that. 0 if none does.
    until: [u64; LONGEST],
}

/// Room to work in, kept between payments so that none asks for memory.
#[derive(Clone, Debug, Default)]
struct Desk {
    /// By account: the search it was last met in, and its place in `known`.
    met: Vec<(u32, u32)>,
    search: u32,
    known: Vec<Known>,
    /// Accounts reached from the payee, in the order of the number of
    /// payments it took, and where each number ends.
    ahead: Vec<u32>,
    /// Accounts the last step backwards improved.
    behind: Vec<u32>,
    next: Vec<u32>,
    /// The way walked so far: account and payment.
    way: Vec<(u32, u64)>,
}

impl Desk {
    fn clear(&mut self) {
        self.known.clear();
        self.ahead.clear();
        self.behind.clear();
        self.next.clear();
        self.way.clear();
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.met.fill((0, 0));
            self.search = 1;
        }
    }

    fn find(&self, account: u32) -> Option<usize> {
        let (search, place) = self.met[account as usize];
        (search == self.search).then_some(place as usize)
    }

    fn place(&mut self, account: u32) -> usize {
        if let Some(place) = self.find(account) {
            return place;
        }
        let place = self.known.len();
        self.met[account as usize] = (self.search, u32::try_from(place).unwrap_or(u32::MAX));
        self.known.push(Known {
            from: u64::MAX,
            until: [0; LONGEST],
        });
        place
    }

    /// Whether `account` is met for the first time in this search.
    fn first_met(&mut self, account: u32) -> bool {
        let new = self.met[account as usize].0 != self.search;
        self.met[account as usize].0 = self.search;
        new
    }
}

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

    /// What `payment` would complete, and then adds it. A payment from an
    /// account to itself completes nothing and is only counted.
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
    /// but its time has come: what is older than its window is let go.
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

    fn pair(&self, from: u32, to: u32) -> Option<&Latest> {
        let (part, key) = pair(from, to);
        self.pairs[part].get(&key)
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

fn pair(from: u32, to: u32) -> (usize, u64) {
    let key = u64::from(from) << 32 | u64::from(to);
    let mut mix = Mix::default();
    mix.write_u64(key);
    // Bits the maps themselves do not look at first.
    let part = usize::try_from(mix.finish() >> 20).unwrap_or(0) % PARTS;
    (part, key)
}

/// How a search for loops was laid out: how many payments may lie between
/// the payee and the payer, and how many of them were looked at backwards.
struct Plan {
    between: usize,
    backwards: usize,
}

impl Shapes {
    fn loops(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.within);
        // Most payments end here: nothing was received before, or the
        // payee never paid anybody.
        let ends = [
            &self.account(payment.from).received,
            &self.account(payment.to).paid,
        ];
        if ends.map(|side| side.back(oldest, payment.time).next().is_none()) != [false; 2] {
            return;
        }
        let mut desk = std::mem::take(&mut self.desk);
        desk.clear();
        let mut steps = self.rules.steps;
        let plan = self.lay_out(payment, oldest, &mut desk, &mut steps);
        seen.loops_to = plan.between + 1;
        if self.join(&plan, &mut desk, &mut steps, payment) {
            let mut walk = Walk {
                shapes: self,
                desk: &mut desk,
                payment,
                steps,
                shortest: Vec::new(),
                loops: [0; LONGEST + 1],
            };
            let whole = walk.on(payment.to, oldest, plan.between);
            let (loops, shortest) = (walk.loops, std::mem::take(&mut walk.shortest));
            seen.loops = loops;
            if !whole {
                seen.loops_to = 1;
            }
            if !shortest.is_empty() {
                seen.shapes.push(Shape::Loop(shortest));
            }
        } else if steps == 0 {
            seen.loops_to = 1;
        }
        self.desk = desk;
        if seen.loops_to < 2 {
            // Both are too busy to search. Whether the payee paid the payer
            // is known without one.
            let mut steps = self.rules.steps;
            match self.first_between(payment.to, payment.from, oldest, &mut steps) {
                None => seen.loops_to = 2,
                Some(first) if first.time < payment.time => {
                    seen.loops_to = 2;
                    seen.loops[2] = 1;
                    seen.shapes = vec![Shape::Loop(vec![first.number])];
                }
                Some(_) => {}
            }
        }
    }

    /// Works out how early money can arrive going forward from the payee
    /// and how late it can leave going back from the payer, one payment
    /// further each time on the side with less to read, until the two
    /// together reach as far as a loop may be long or the steps run out.
    fn lay_out(&self, payment: Payment, oldest: u64, desk: &mut Desk, steps: &mut usize) -> Plan {
        let far = self.rules.longest_loop - 1;
        let start = desk.place(payment.to);
        desk.known[start].from = oldest;
        desk.ahead.push(payment.to);
        let end = desk.place(payment.from);
        desk.known[end].until = [payment.time.saturating_add(1); LONGEST];
        desk.behind.push(payment.from);
        let (mut forwards, mut backwards) = (0, 0);
        // `ahead` holds every account reached; the last step's begin here.
        let mut new = 0;
        while forwards + backwards < far {
            let ahead: usize = desk.ahead[new..]
                .iter()
                .map(|a| self.account(*a).paid.entries.len())
                .sum();
            let behind: usize = desk
                .behind
                .iter()
                .map(|a| self.account(*a).received.entries.len())
                .sum();
            if behind == 0 {
                // Nothing further back: every way to the payer is known.
                backwards = far - forwards;
                break;
            }
            if ahead == 0 {
                forwards = far - backwards;
                break;
            }
            // Joining the two reads what was read forwards again, once for
            // every payment gone forwards.
            let forwards_costs = ahead.saturating_mul(2 + forwards);
            if behind.min(forwards_costs) > *steps / 2 {
                break;
            }
            if behind <= forwards_costs {
                *steps -= behind;
                backwards += 1;
                self.step_back(payment, oldest, backwards, desk);
            } else {
                *steps -= ahead;
                forwards += 1;
                let from = new;
                new = desk.ahead.len();
                self.step_on(payment, from, desk);
            }
        }
        Plan {
            between: forwards + backwards,
            backwards,
        }
    }

    fn step_on(&self, payment: Payment, new: usize, desk: &mut Desk) {
        let end = desk.ahead.len();
        desk.next.clear();
        for i in new..end {
            let account = desk.ahead[i];
            let place = desk.place(account);
            let from = desk.known[place].from;
            for entry in self.account(account).paid.since(from) {
                if entry.time >= payment.time {
                    break;
                }
                if entry.peer == payment.from || entry.peer == payment.to {
                    continue;
                }
                let there = desk.place(entry.peer);
                if entry.time + 1 < desk.known[there].from {
                    desk.known[there].from = entry.time + 1;
                    desk.next.push(entry.peer);
                }
            }
        }
        desk.next.sort_unstable();
        desk.next.dedup();
        desk.ahead.extend_from_slice(&desk.next);
    }

    fn step_back(&self, payment: Payment, oldest: u64, step: usize, desk: &mut Desk) {
        desk.next.clear();
        let behind = std::mem::take(&mut desk.behind);
        for account in &behind {
            let place = desk.place(*account);
            let until = desk.known[place].until[step - 1];
            for entry in self.account(*account).received.back(oldest, until - 1) {
                if entry.peer == payment.from {
                    continue;
                }
                let there = desk.place(entry.peer);
                if entry.time + 1 > desk.known[there].until[step] {
                    let first = desk.known[there].until[step] == desk.known[there].until[step - 1];
                    desk.known[there].until[step..].fill(entry.time + 1);
                    // Money does not go through the payee again.
                    if first && entry.peer != payment.to {
                        desk.next.push(entry.peer);
                    }
                }
            }
        }
        desk.behind = std::mem::take(&mut desk.next);
        desk.next = behind;
    }

    /// Carries what is known of the way back on to the accounts reached
    /// from the payee. Returns whether there is any loop to be found.
    fn join(&self, plan: &Plan, desk: &mut Desk, steps: &mut usize, payment: Payment) -> bool {
        let mut reached = std::mem::take(&mut desk.ahead);
        reached.sort_unstable();
        reached.dedup();
        for left in plan.backwards + 1..=plan.between {
            for account in &reached {
                let here = desk.place(*account);
                let mut until = desk.known[here].until[left - 1];
                for entry in self.account(*account).paid.since(desk.known[here].from) {
                    if entry.time >= payment.time {
                        break;
                    }
                    if *steps == 0 {
                        desk.ahead = reached;
                        return false;
                    }
                    *steps -= 1;
                    if entry.time + 1 > until
                        && entry.peer != payment.to
                        && let Some(there) = desk.find(entry.peer)
                        && entry.time + 1 < desk.known[there].until[left - 1]
                    {
                        until = entry.time + 1;
                    }
                }
                desk.known[here].until[left..].fill(until);
            }
        }
        desk.ahead = reached;
        let payee = desk.place(payment.to);
        desk.known[payee].until[plan.between] > 0
    }
}

/// A walk along every loop, from the payee to the payer.
struct Walk<'a> {
    shapes: &'a Shapes,
    desk: &'a mut Desk,
    payment: Payment,
    steps: usize,
    shortest: Vec<u64>,
    loops: [u64; LONGEST + 1],
}

impl Walk<'_> {
    /// Goes on from `account` with payments made from `from` on, `left` of
    /// them at most. Returns whether there were steps enough.
    fn on(&mut self, account: u32, from: u64, left: usize) -> bool {
        for entry in self.shapes.account(account).paid.since(from) {
            if entry.time >= self.payment.time {
                break;
            }
            if self.steps == 0 {
                return false;
            }
            self.steps -= 1;
            // Of several payments to one account the first will do: what
            // can follow a later one can follow it too.
            if entry.before > from {
                continue;
            }
            if entry.peer == self.payment.from {
                let length = self.desk.way.len() + 2;
                self.loops[length] += 1;
                if self.shortest.is_empty() || length <= self.shortest.len() {
                    self.shortest.clear();
                    let way = self.desk.way.iter().map(|(_, number)| *number);
                    self.shortest.extend(way);
                    self.shortest.push(entry.number);
                }
                continue;
            }
            let open = left > 1
                && self
                    .desk
                    .find(entry.peer)
                    .is_some_and(|there| entry.time + 1 < self.desk.known[there].until[left - 1]);
            if !open
                || entry.peer == self.payment.to
                || self.desk.way.iter().any(|(on, _)| *on == entry.peer)
            {
                continue;
            }
            self.desk.way.push((entry.peer, entry.number));
            let whole = self.on(entry.peer, entry.time + 1, left - 1);
            self.desk.way.pop();
            if !whole {
                return false;
            }
        }
        true
    }
}

impl Shapes {
    fn spreads(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.spread_within);
        let (through, target) = (payment.from, payment.to);
        let mut desk = std::mem::take(&mut self.desk);
        let mut steps = self.rules.steps;
        // Who else paid the target, and when last; read when first needed.
        let mut others: Option<Vec<Payer>> = None;
        let mut widest: Option<(usize, u32)> = None;
        let payers = self.account(target).received.entries.len();
        for paid in self.account(through).received.back(oldest, payment.time) {
            if steps == 0 {
                seen.spreads_whole = false;
                break;
            }
            steps -= 1;
            // Each source once: at the first payment it made in the window.
            if paid.before > oldest || paid.peer == target {
                continue;
            }
            let source = paid.peer;
            let made = self.account(source).paid.entries.len();
            let cost = made.min(payers);
            if cost > steps {
                seen.spreads_whole = false;
                continue;
            }
            steps -= cost;
            let count = if made <= payers {
                self.account(source)
                    .paid
                    .since(oldest)
                    .take_while(|e| e.time < payment.time)
                    .filter(|e| e.before <= oldest && e.peer != through)
                    .filter(|e| self.pair(e.peer, target).is_some_and(|l| l.time > e.time))
                    .count()
            } else {
                let others = others.get_or_insert_with(|| {
                    desk.clear();
                    self.account(target)
                        .received
                        .back(oldest, u64::MAX)
                        .filter(|e| e.peer != through && desk.first_met(e.peer))
                        .map(|e| Payer {
                            account: e.peer,
                            time: e.time,
                        })
                        .collect()
                });
                others
                    .iter()
                    .filter(|o| {
                        self.first_between(source, o.account, oldest, &mut steps)
                            .is_some_and(|first| first.time < o.time)
                    })
                    .count()
            };
            seen.spreads_whole &= steps > 0;
            let count = count + 1;
            if count >= SPREAD_THROUGH {
                seen.spreads.push(count);
                if widest.is_none_or(|(most, _)| count > most) {
                    widest = Some((count, source));
                }
            }
        }
        self.desk = desk;
        seen.spreads.sort_unstable();
        if let Some((_, source)) = widest {
            // The same payments are read once more as for the count.
            seen.shapes.push(self.legs(source, payment, oldest, payers));
        }
    }

    /// The first payment from one account to another since `oldest`, or as
    /// far back towards it as the steps go.
    fn first_between(&self, from: u32, to: u32, oldest: u64, steps: &mut usize) -> Option<&Entry> {
        let paid = &self.account(from).paid;
        let latest = self.pair(from, to)?;
        let mut entry = paid.at(latest.paid_at).filter(|e| e.time >= oldest)?;
        while entry.before > oldest && *steps > 0 {
            *steps -= 1;
            entry = paid.at(entry.before_at)?;
        }
        Some(entry)
    }

    /// The legs of the spread from `source` that `payment` completes, the
    /// earliest first, the payer's own at the end. `payers` is how many
    /// payments the target received.
    fn legs(&self, source: u32, payment: Payment, oldest: u64, payers: usize) -> Shape {
        let (through, target) = (payment.from, payment.to);
        let mut steps = self.rules.steps;
        let paid = &self.account(source).paid;
        let mut legs: Vec<(u64, Option<u64>)> = if paid.entries.len() <= payers {
            paid.since(oldest)
                .take_while(|e| e.time < payment.time)
                .filter(|e| e.before <= oldest && e.peer != through)
                .filter_map(|first| {
                    let on = self.pair(first.peer, target)?;
                    (on.time > first.time).then_some((first.number, Some(on.number)))
                })
                .collect()
        } else {
            // An account's latest payment to the target has none after it.
            let latest = |e: &&Entry| {
                let on = self.pair(e.peer, target);
                e.peer != through && on.is_some_and(|on| on.number == e.number)
            };
            let received = &self.account(target).received;
            let others = received.back(oldest, u64::MAX).filter(latest);
            others
                .filter_map(|on| {
                    let first = self.first_between(source, on.peer, oldest, &mut steps)?;
                    (first.time < on.time).then_some((first.number, Some(on.number)))
                })
                .collect()
        };
        legs.sort_unstable();
        let mut steps = self.rules.steps;
        let own = self.first_between(source, through, oldest, &mut steps);
        legs.extend(own.map(|first| (first.number, None)));
        Shape::Spread { source, legs }
    }

    fn gathering(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.within);
        let mut desk = std::mem::take(&mut self.desk);
        desk.clear();
        let (mut covered, mut payers, mut steps) = (0u128, 0, self.rules.steps);
        let mut numbers = Vec::new();
        for entry in self
            .account(payment.from)
            .received
            .back(oldest, payment.time)
        {
            if steps == 0 {
                seen.gathered_whole = false;
                break;
            }
            steps -= 1;
            if entry.currency != payment.currency || entry.amount > payment.amount / 2 {
                continue;
            }
            covered = covered.saturating_add(entry.amount);
            payers += usize::from(desk.first_met(entry.peer));
            numbers.push(entry.number);
            if covered >= payment.amount {
                break;
            }
        }
        self.desk = desk;
        if covered >= payment.amount && payers >= GATHERED_FROM {
            seen.gathered = payers;
            seen.shapes.push(Shape::Gathering(numbers));
        }
    }
}

/// An account that paid the target, and when it last did.
struct Payer {
    account: u32,
    time: u64,
}
