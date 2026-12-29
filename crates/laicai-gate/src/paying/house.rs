//! A payment house as the book sees it.
//!
//! Every party has money here, in as many assets as the house deals in, and
//! what it has cannot go below nothing. The money came in first. Nobody is
//! lent any, so nobody can fail to pay what the house has already passed on.
//!
//! * **A payment that can settle does, in one transfer** from one party's
//!   money to the other's. It is final: nothing here takes one back.
//! * **A payment that has to wait is one open reservation,** from what its
//!   payer has been told to pay to what its payee is to be paid. It holds
//!   no money. The reservation carries all the terms, so the book alone
//!   says who waits, in which sequence and for what ([`House::rebuild`]).
//! * **Payments that settle together are one linked chain,** which the book
//!   takes whole or refuses whole. Each is settled for its full amount, by
//!   its own number. Then what each party pays is set against what it is
//!   paid, and money moves only for the difference.
//! * **What waits has to.** After everything that happens, no set of the
//!   payments still waiting could settle. The house looks for one whenever
//!   something has changed that could have made one possible
//!   ([`House::check`] looks through all of them).
//!
//! All of a house is in one cell, because value never crosses cells.

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{
    Account, Book, Command, DurableBook, JournalError, Ledger, PendingState, Reply, Storage,
    Transfer, code as account,
};
use laicai_core::{AccountId, CellId, Digest, TransferId};

use super::clock::{SECOND, date_of};
use super::release::{Half, Pair, Payment, Question, Queue, release, verify};
use crate::chart;

/// The codes a house writes into the book.
pub mod code {
    /// An account: a party's money in one asset. Never below nothing.
    pub const MONEY: u16 = 64;
    /// An account: what a party has been told to pay. What was settled of it
    /// on its debit side, what that was paid with on its credit side.
    pub const PAYS: u16 = 65;
    /// An account: what a party is to be paid.
    pub const IS_PAID: u16 = 66;
    /// An account: what a party has said about its payments, one entry for
    /// each thing said. No money.
    pub const SAYS: u16 = 67;

    /// A transfer: a payment, waiting or settled.
    pub const PAYMENT: u16 = 64;
    /// A transfer: what a party pays set against what it is paid.
    pub const SET_OFF: u16 = 65;
    /// A transfer: money that moved for the difference.
    pub const DIFFERENCE: u16 = 66;
    /// A transfer: money brought in from outside.
    pub const BROUGHT: u16 = 67;
    /// A transfer: money taken out again.
    pub const TAKEN: u16 = 68;
    /// A transfer: a payment its payer took back.
    pub const CANCELLED: u16 = 69;
    /// A transfer: a payment that was still waiting when the day closed.
    pub const LAPSED: u16 = 70;
    /// A transfer: a payment let go because one of its parties is suspended.
    pub const STOPPED: u16 = 71;
    /// A transfer: a payment let go to wait under another priority.
    pub const CHANGED: u16 = 72;
    /// A transfer: a party keeps some of its money for urgent payments.
    pub const KEEPS: u16 = 73;
    /// A transfer: a party limits what it pays all others.
    pub const LIMITS_ALL: u16 = 74;
    /// A transfer: a party limits what it pays one other.
    pub const LIMITS_ONE: u16 = 75;
    /// A transfer: a party is suspended, or is let back.
    pub const SUSPENDED: u16 = 76;
    /// A transfer: a day is closed.
    pub const CLOSED: u16 = 77;
    /// A transfer: where an order is, by its digest.
    pub const MARK: u16 = 78;
    /// A transfer: a signed order was heard, by its signer's number for it.
    pub const HEARD: u16 = 79;
}

/// The most transfers the house puts into one chain. They have to fit into
/// one frame of the journal, or they could not settle together.
pub const MAX_CHAIN: usize = 70_000;

/// How many payments may wait, however many parties there are. If all of them
/// settle at once, between parties that have nothing else in common, that is
/// one transfer for each and two for either side of it.
const ALWAYS_ROOM: usize = MAX_CHAIN / 5;

/// How many accounts go into the journal in one command.
const BATCH: usize = 10_000;

/// The lowest priority there is. The highest, nought, is urgent.
pub const LAST: u8 = 9;

/// A party in one asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    /// Who, by their number in the house, which is never nought.
    pub party: u32,
    /// In what.
    pub asset: Ledger,
}

/// A payment's name: its payer, and the payer's own number for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    /// Who pays.
    pub party: u32,
    /// The payer's number for it, never used twice.
    pub key: u64,
}

/// An amount of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sum {
    /// What it is counted in.
    pub asset: Ledger,
    /// How much, in the smallest unit the book counts.
    pub amount: u64,
}

/// A payment as its payer gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    /// Its name.
    pub name: Name,
    /// Who is paid.
    pub to: u32,
    /// What.
    pub sum: Sum,
    /// Before which others of the same payer it goes: 0, urgent, to
    /// [`LAST`]. Of those with the same priority the first given goes first.
    pub priority: u8,
    /// What the payee is to pay for it in the same instant, if it is half
    /// of a trade. The payee has to give the other half as an order of its
    /// own, with the same two sums.
    pub against: Option<Sum>,
    /// The minute (since 1970) before which it does not settle, or nought.
    pub from: u32,
    /// The second at which it is let go if it still waits.
    pub till: Option<u64>,
}

/// Where a payment has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is paid, for good.
    Settled,
    /// It waits, for money or for the other half of it.
    Waiting,
    /// Its payer took it back.
    Cancelled,
    /// Its time was up, or its day.
    Lapsed,
    /// It was let go because one of its parties was suspended.
    Stopped,
}

/// Why nothing was done. The house is as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no such party.
    Stranger(u32),
    /// The house does not deal in this.
    Asset(Ledger),
    /// Paying oneself.
    Self_,
    /// An amount of nothing.
    Nothing,
    /// There is no such priority.
    Priority(u8),
    /// The number is taken by something that says otherwise.
    KeyTaken,
    /// This party is suspended.
    Suspended(u32),
    /// The day is closed.
    Closed,
    /// Its time was up before it was given, or before it begins.
    TooLate,
    /// As many payments wait as the house can settle together.
    Full(usize),
    /// The party does not have that much.
    Short,
    /// There is no such payment.
    Unknown,
    /// It does not wait any more.
    Over(Standing),
    /// It is half of a trade both sides have agreed to.
    Agreed,
    /// The time does not go back.
    Past,
    /// More than the book can count.
    TooMuch,
}

/// What went wrong with the house itself. It must not go on.
#[derive(Debug)]
pub enum Failed {
    /// The journal could not be written.
    Journal(JournalError),
    /// The book refused what it should not have, or the checker does not
    /// believe what was worked out. A defect.
    Defect(String),
}

/// What is wrong with a book that should hold a house.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// This reservation is no payment the house could have made.
    Reservation(TransferId),
    /// Something was settled on this account and not paid.
    Uneven(AccountId),
    /// The parties do not have, between them, what was brought in.
    Total(Ledger),
    /// More payments wait than could settle in one chain, among so many
    /// parties.
    Crowded(usize),
    /// Some of what waits could settle.
    Idle,
    /// What the house remembers is not what the book says.
    Memory,
}

/// What came of something, beside itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    /// Payments that had waited and settled, in the sequence of the chain.
    pub settled: Vec<Name>,
    /// Payments that had waited and were let go.
    pub let_go: Vec<Name>,
}

/// An answer: refused, or done and with what effects.
pub type Answer<T> = Result<Result<T, Refusal>, Failed>;

/// A payment that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// The payment.
    pub order: Order,
    /// The reservation that it is.
    pub id: TransferId,
    /// When it came to wait, by the book's count.
    pub since: u64,
    /// When the book lets go of it, by the same count, if ever.
    pub due: Option<u64>,
}

/// A payment's place among its payer's: its priority, then when it came.
type Turn = (u8, u64);

/// The two halves of a trade, as whoever gives the first of them sees it.
/// Trades alike in all of this can stand in for each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Trade {
    gives: u32,
    given: Sum,
    gets: Sum,
    from: u32,
}

/// Everything about one party in one asset that is not its balance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Line {
    waiting: BTreeMap<Turn, Waiting>,
    /// The sum of those.
    outgoing: i128,
    /// The sum of what others' payments that wait would bring.
    incoming: i128,
    /// What is kept back for urgent payments.
    kept: u64,
    /// How much more may go out than come in on one day.
    limit: Option<u64>,
    limits: BTreeMap<u32, u64>,
    /// How much more has gone out than come in today, trades aside.
    out_today: i128,
    /// The same, towards each other party.
    out_to: BTreeMap<u32, i128>,
}

/// A payment house: who is in it, what it deals in, and what waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct House {
    cell: CellId,
    parties: BTreeSet<u32>,
    assets: BTreeSet<Ledger>,
    lines: BTreeMap<Place, Line>,
    /// The halves of trades that wait, in their payer's sequence.
    trades: BTreeMap<Trade, BTreeSet<Turn>>,
    /// Payments that are not to settle yet, by the minute they are.
    later: BTreeMap<(u32, u64), Waiting>,
    /// When the book lets go of those that are only good until then.
    deadlines: BTreeSet<(u64, TransferId)>,
    /// How many wait, those included.
    count: usize,
    suspended: BTreeSet<u32>,
    /// The last day that was closed.
    closed: u32,
    /// The last signed order that was heard of each signer.
    heard: BTreeMap<u32, u64>,
    /// The signed order that was begun last, if nothing says it was done.
    unfinished: Option<Heard>,
    /// The day it is, by the book's clock.
    today: u32,
    /// Where something has changed that may let payments go.
    stirred: BTreeSet<Place>,
}

/// The top byte of the ids a house gives, by what they name.
mod kind {
    pub(super) const PAYMENT: u128 = 1;
    pub(super) const BROUGHT: u128 = 2;
    pub(super) const TAKEN: u128 = 3;
    /// Numbered by the book's clock, which never says the same twice.
    pub(super) const OTHER: u128 = 4;
    /// The end of a reservation, by the reservation's own id.
    pub(super) const END: u128 = 5;
}

const fn id_of(kind: u128, version: u16, name: Name) -> TransferId {
    let name = (name.party as u128) << 64 | name.key as u128;
    TransferId(kind << 120 | (version as u128) << 96 | name)
}

/// The id of what ended a reservation, if it did not settle or lapse.
const fn end_of(id: TransferId) -> TransferId {
    TransferId(id.0 & !(0xff << 120) | kind::END << 120)
}

/// The reservation, or settled payment, that a payment was when it was first
/// given, by the id of any that it was since.
pub(super) const fn first_of(id: TransferId) -> TransferId {
    TransferId(id.0 & !(0xffff << 96))
}

/// The low bits of a number, which is all that is ever asked of it here.
fn low(n: u128, bits: u32) -> u64 {
    u64::try_from(n & ((1 << bits) - 1)).unwrap_or(u64::MAX)
}

fn low_u32(n: u128, bits: u32) -> u32 {
    u32::try_from(low(n, bits)).unwrap_or(u32::MAX)
}

const MINUTES: u32 = 27;

/// An order's terms as its reservation carries them.
fn terms(order: &Order) -> u128 {
    let (asset, amount) = order.against.map_or((0, 0), |s| (s.asset.0, s.amount));
    u128::from(asset) << 96
        | u128::from(amount) << 32
        | u128::from(order.from) << 4
        | u128::from(order.priority)
}

/// The payment a transfer is, waiting or settled at once, if it is one.
fn read(t: &Transfer) -> Option<Order> {
    let against = Sum {
        asset: Ledger(low_u32(t.user_data >> 96, 32)),
        amount: low(t.user_data >> 32, 64),
    };
    Some(Order {
        name: name_of(t.id),
        to: chart::sub_of(t.credit).0,
        sum: Sum {
            asset: t.ledger,
            amount: u64::try_from(t.amount).ok()?,
        },
        priority: u8::try_from(low(t.user_data, 4)).ok()?,
        against: (against.amount > 0).then_some(against),
        from: low_u32(t.user_data >> 4, MINUTES),
        till: (t.timeout > 0).then(|| t.timestamp.saturating_add(t.timeout) / SECOND),
    })
}

fn name_of(id: TransferId) -> Name {
    Name {
        party: low_u32(id.0 >> 64, 32),
        key: low(id.0, 64),
    }
}

impl Order {
    fn place(&self) -> Place {
        Place {
            party: self.name.party,
            asset: self.sum.asset,
        }
    }

    fn payee(&self) -> Place {
        Place {
            party: self.to,
            asset: self.sum.asset,
        }
    }

    fn trade(&self) -> Option<Trade> {
        self.against.map(|gets| Trade {
            gives: self.name.party,
            given: self.sum,
            gets,
            from: self.to,
        })
    }
}

impl Trade {
    /// The same trade from the other side.
    fn other(self) -> Trade {
        Trade {
            gives: self.from,
            given: self.gets,
            gets: self.given,
            from: self.gives,
        }
    }
}

impl Waiting {
    fn turn(&self) -> Turn {
        (self.order.priority, self.since)
    }
}

/// Everything a party can say about its payments, as it is in the book: an
/// amount, or that there is none.
fn said(amount: Option<u64>) -> u128 {
    amount.map_or(1, |a| u128::from(a) + 2)
}

fn heard(amount: u128) -> Option<u64> {
    amount.checked_sub(2).and_then(|a| u64::try_from(a).ok())
}

impl House {
    /// A house nobody has done anything in yet.
    #[must_use]
    pub fn new(cell: CellId, parties: BTreeSet<u32>, assets: BTreeSet<Ledger>) -> House {
        House {
            cell,
            parties,
            assets,
            lines: BTreeMap::new(),
            trades: BTreeMap::new(),
            later: BTreeMap::new(),
            deadlines: BTreeSet::new(),
            count: 0,
            suspended: BTreeSet::new(),
            closed: 0,
            heard: BTreeMap::new(),
            unfinished: None,
            today: 0,
            stirred: BTreeSet::new(),
        }
    }

    /// How many payments may wait here. Together they have to fit one chain.
    #[must_use]
    pub fn room(&self) -> usize {
        let sides = self.parties.len().saturating_mul(self.assets.len());
        let rest = MAX_CHAIN.saturating_sub(sides.saturating_mul(2));
        rest.max(ALWAYS_ROOM)
    }

    /// Who is in it.
    pub fn parties(&self) -> impl Iterator<Item = u32> {
        self.parties.iter().copied()
    }

    /// What it deals in.
    pub fn assets(&self) -> impl Iterator<Item = Ledger> {
        self.assets.iter().copied()
    }

    /// What a party has said of its money here.
    #[must_use]
    pub fn told(&self, place: Place) -> Told {
        let line = self.lines.get(&place);
        line.map_or_else(Told::default, |line| Told {
            kept: line.kept,
            limit: line.limit,
            limits: line.limits.clone(),
        })
    }

    /// Whether a party is suspended.
    #[must_use]
    pub fn is_suspended(&self, party: u32) -> bool {
        self.suspended.contains(&party)
    }

    /// The last day that was closed, as a date, or nought.
    #[must_use]
    pub const fn last_closed(&self) -> u32 {
        self.closed
    }

    /// The account of a party's money.
    #[must_use]
    pub fn money(&self, place: Place) -> AccountId {
        self.account(place, code::MONEY)
    }

    /// Whether an account is some party's money.
    pub(super) fn is_money(id: AccountId) -> bool {
        id.0 & 0xffff == u128::from(code::MONEY)
    }

    /// Where money comes from and goes to.
    #[must_use]
    pub fn outside(&self, asset: Ledger) -> AccountId {
        chart::account(self.cell, asset, account::EXTERNAL, 0)
    }

    /// The other side of everything that is said.
    fn heard(&self, asset: Ledger) -> AccountId {
        self.account(Place { party: 0, asset }, code::SAYS)
    }

    fn account(&self, place: Place, code: u16) -> AccountId {
        chart::account(self.cell, place.asset, code, place.party)
    }

    /// What a party has.
    #[must_use]
    pub fn balance(&self, book: &Book, place: Place) -> i128 {
        let money = book.account(self.money(place));
        money.map_or(0, Account::credit_balance)
    }

    /// The commands that open the accounts `book` does not have. The first
    /// time that is all of them, and later those of whoever joined.
    #[must_use]
    pub fn open(&self, book: &Book) -> Vec<Command> {
        let mut accounts = Vec::new();
        for asset in self.assets() {
            let plain = |id, code| Account::new(id, self.cell, asset, code);
            accounts.push(plain(self.outside(asset), account::EXTERNAL));
            accounts.push(plain(self.heard(asset), code::SAYS));
            for party in self.parties() {
                let place = Place { party, asset };
                let of = |code| plain(self.account(place, code), code);
                let mut pays = of(code::PAYS);
                pays.flags.credits_must_not_exceed_debits = true;
                accounts.push(of(code::MONEY).non_negative());
                accounts.push(pays);
                accounts.push(of(code::IS_PAID).non_negative());
                accounts.push(of(code::SAYS));
            }
        }
        accounts.retain(|a| book.account(a.id).is_none());
        let command = |accounts: &[Account]| Command::CreateAccounts {
            now: book.clock(),
            accounts: accounts.to_vec(),
        };
        accounts.chunks(BATCH).map(command).collect()
    }

    /// Whether an account is one a house in this cell has.
    #[must_use]
    pub fn has(&self, account: &Account) -> bool {
        let known = [
            account::EXTERNAL,
            code::MONEY,
            code::PAYS,
            code::IS_PAID,
            code::SAYS,
        ];
        let party = chart::sub_of(account.id).0;
        known.contains(&account.code)
            && self.assets.contains(&account.ledger)
            && chart::of(self.cell).contains(&account.id)
            && (party == 0 || self.parties.contains(&party))
    }

    /// Reads everything the house remembers back out of the book.
    ///
    /// # Errors
    ///
    /// The book holds something no house could have put there.
    pub fn rebuild(&self, book: &Book) -> Result<House, Broken> {
        let new = House::new(self.cell, self.parties.clone(), self.assets.clone());
        let mut house = House {
            today: date_of(book.clock() / SECOND),
            ..new
        };
        for posting in book.postings() {
            if let Some(t) = book.transfer(posting.transfer) {
                house.recall(&t);
            }
        }
        for t in book.open_reservations() {
            let known = |order: &Order| {
                let ours = house.reservation(t.id, order);
                let same = ours.debit == t.debit && ours.credit == t.credit;
                let here = house.assets.contains(&t.ledger) && ours.user_data == t.user_data;
                let who = [order.name.party, order.to];
                let kind = t.id.0 >> 120 == kind::PAYMENT && t.code == code::PAYMENT;
                same && here
                    && kind
                    && who[0] != who[1]
                    && who.iter().all(|p| house.parties.contains(p))
                    && order.priority <= LAST
            };
            let order = read(&t).filter(known);
            let order = order.ok_or(Broken::Reservation(t.id))?;
            house.enter(
                Waiting {
                    order,
                    id: t.id,
                    since: t.timestamp,
                    due: (t.timeout > 0).then(|| t.timestamp + t.timeout),
                },
                book.clock(),
            );
        }
        house.stirred.clear();
        if house.count > house.room() {
            return Err(Broken::Crowded(house.count));
        }
        Ok(house)
    }

    /// Takes in one settled transfer of the past.
    fn recall(&mut self, t: &Transfer) {
        let party = chart::sub_of(t.debit).0;
        let place = Place {
            party,
            asset: t.ledger,
        };
        match t.code {
            code::PAYMENT if t.effective == self.today && t.user_data >> 32 == 0 => {
                self.count_out(place, chart::sub_of(t.credit).0, t.amount);
            }
            code::KEEPS => self.line(place).kept = heard(t.amount).unwrap_or(0),
            code::LIMITS_ALL => self.line(place).limit = heard(t.amount),
            code::LIMITS_ONE => {
                let other = low_u32(t.user_data, 32);
                self.limit_one(place, other, heard(t.amount));
            }
            code::SUSPENDED => {
                if heard(t.amount).is_some() {
                    self.suspended.insert(party);
                } else {
                    self.suspended.remove(&party);
                }
            }
            code::CLOSED => self.closed = low_u32(t.user_data, 32),
            // Whatever is begun or done next, the one before is over.
            code::MARK => self.unfinished = None,
            code::HEARD => self.hear(Heard::written(t)),
            _ => {}
        }
    }

    fn line(&mut self, place: Place) -> &mut Line {
        self.lines.entry(place).or_default()
    }

    fn limit_one(&mut self, place: Place, other: u32, amount: Option<u64>) {
        let limits = &mut self.line(place).limits;
        match amount {
            Some(amount) => limits.insert(other, amount),
            None => limits.remove(&other),
        };
    }

    /// Counts a payment that settled against today's limits. One that is
    /// half of a trade is not counted: something came back for it, and what
    /// that is worth the two have agreed.
    fn count_out(&mut self, from: Place, to: u32, amount: u128) {
        let amount = i128::try_from(amount).unwrap_or(i128::MAX);
        let back = Place { party: to, ..from };
        for (place, other, amount) in [(from, to, amount), (back, from.party, -amount)] {
            let line = self.line(place);
            line.out_today += amount;
            *line.out_to.entry(other).or_default() += amount;
        }
    }

    /// Lets a payment wait: in its queue, or for its time to come.
    fn enter(&mut self, w: Waiting, clock: u64) {
        self.count += 1;
        self.deadlines.extend(w.due.map(|due| (due, w.id)));
        if u64::from(w.order.from) * 60 > clock / SECOND {
            self.later.insert((w.order.from, w.since), w);
        } else {
            self.queue(w);
        }
    }

    fn queue(&mut self, w: Waiting) {
        let (place, payee) = (w.order.place(), w.order.payee());
        let amount = i128::from(w.order.sum.amount);
        self.line(payee).incoming += amount;
        let line = self.line(place);
        line.outgoing += amount;
        line.waiting.insert(w.turn(), w);
        if let Some(trade) = w.order.trade() {
            self.trades.entry(trade).or_default().insert(w.turn());
        }
        self.stirred.insert(place);
    }

    /// The payment that waits as `id`, wherever it does.
    fn find(&self, t: &Transfer) -> Option<Waiting> {
        let order = read(t)?;
        let line = self.lines.get(&order.place());
        let queued = line.and_then(|l| l.waiting.get(&(order.priority, t.timestamp)));
        queued
            .or_else(|| self.later.get(&(order.from, t.timestamp)))
            .copied()
    }

    /// Forgets a payment that waits no more.
    fn leave(&mut self, w: &Waiting) {
        self.count -= 1;
        if let Some(due) = w.due {
            self.deadlines.remove(&(due, w.id));
        }
        if self.later.remove(&(w.order.from, w.since)).is_some() {
            return;
        }
        let (place, payee) = (w.order.place(), w.order.payee());
        let amount = i128::from(w.order.sum.amount);
        self.line(payee).incoming -= amount;
        let line = self.line(place);
        line.outgoing -= amount;
        line.waiting.remove(&w.turn());
        if let Some(trade) = w.order.trade()
            && let Some(turns) = self.trades.get_mut(&trade)
        {
            turns.remove(&w.turn());
            if turns.is_empty() {
                self.trades.remove(&trade);
            }
        }
        // What was behind it may go now.
        self.stirred.insert(place);
    }

    fn reservation(&self, id: TransferId, order: &Order) -> Transfer {
        let (from, to) = (order.place(), order.payee());
        let (pays, paid) = (
            self.account(from, code::PAYS),
            self.account(to, code::IS_PAID),
        );
        let amount = u128::from(order.sum.amount);
        Transfer::new(id, pays, paid, amount, from.asset, self.today)
            .pending(0)
            .with_code(code::PAYMENT)
            .with_user_data(terms(order))
    }

    fn known(&self, party: u32, asset: Ledger) -> Result<Place, Refusal> {
        if !self.parties.contains(&party) {
            return Err(Refusal::Stranger(party));
        }
        if !self.assets.contains(&asset) {
            return Err(Refusal::Asset(asset));
        }
        Ok(Place { party, asset })
    }

    /// The latest reservation, or settled payment, that goes by this name.
    fn latest(book: &Book, name: Name) -> Option<(u16, Transfer)> {
        let of = |version| book.transfer(id_of(kind::PAYMENT, version, name));
        let mut latest = (0u16, of(0)?);
        // None is left out between the first and the latest. In steps that
        // grow and then shrink it is found in few, however often a priority
        // was changed.
        let (mut step, mut grows) = (1u16, true);
        while step > 0 {
            match latest.0.checked_add(step).and_then(|v| Some((v, of(v)?))) {
                Some(next) => latest = next,
                None => grows = false,
            }
            step = if grows {
                step.saturating_mul(2)
            } else {
                step / 2
            };
        }
        Some(latest)
    }

    fn stands(book: &Book, t: &Transfer) -> Standing {
        match book.pending_state(t.id) {
            None | Some(PendingState::Posted) => Standing::Settled,
            Some(PendingState::Open) => Standing::Waiting,
            Some(PendingState::Expired) => Standing::Lapsed,
            Some(PendingState::Voided) => match book.transfer(end_of(t.id)).map(|e| e.code) {
                Some(code::LAPSED) => Standing::Lapsed,
                Some(code::STOPPED) => Standing::Stopped,
                _ => Standing::Cancelled,
            },
        }
    }

    /// Where a payment has got to.
    #[must_use]
    pub fn standing(&self, book: &Book, name: Name) -> Option<Standing> {
        House::latest(book, name).map(|(_, t)| House::stands(book, &t))
    }

    /// Gives the house a payment. It settles now if it can, by itself or
    /// with others that wait, and waits if it cannot. One given again is
    /// answered with where it has got to, and nothing is done.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn pay<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        order: &Order,
    ) -> Answer<(Standing, Effects)> {
        if let Some(first) = books.book().transfer(id_of(kind::PAYMENT, 0, order.name)) {
            // One that settled at once has nowhere to keep how long it would
            // have waited.
            let waited = first.flags.pending;
            let till = order.till.filter(|_| waited);
            if read(&first) != Some(Order { till, ..*order }) {
                return Ok(Err(Refusal::KeyTaken));
            }
            let standing = self.standing(books.book(), order.name);
            let standing = standing.unwrap_or(Standing::Settled);
            return Ok(Ok((standing, Effects::default())));
        }
        if let Err(refusal) = self.may_pay(books.book(), order) {
            return Ok(Err(refusal));
        }
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let id = id_of(kind::PAYMENT, 0, order.name);
        let clock = books.book().clock();
        let due = u64::from(order.from) * 60 <= clock / SECOND;
        if due && order.against.is_none() && self.covers(books.book(), order) {
            let (from, to) = (order.place(), order.payee());
            let paid = Transfer {
                debit: self.money(from),
                credit: self.money(to),
                flags: laicai_book::TransferFlags::default(),
                ..self.reservation(id, order)
            };
            House::submit(books, vec![paid])?;
            self.count_out(from, order.to, u128::from(order.sum.amount));
            // Whoever was paid may go on now, with their money or with the
            // room this leaves under their limits.
            self.stirred.insert(to);
        } else {
            let mut waits = self.reservation(id, order);
            let due = order.till.map(|till| till.saturating_mul(SECOND));
            waits.timeout = due.map_or(0, |due| due - clock);
            House::submit(books, vec![waits])?;
            let w = Waiting {
                order: *order,
                id,
                since: clock,
                due,
            };
            self.enter(w, clock);
            // Nothing could settle before it came, so whatever can now takes
            // it along, and all that goes before it. If that is everything
            // its payer has waiting, there has to be money for all of it.
            let place = order.place();
            let line = self.lines.get(&place);
            let last = line.and_then(|l| Some((l, l.waiting.last_key_value()?.0)));
            let has = self.balance(books.book(), place);
            let short = |l: &Line, turn| turn == w.turn() && has + l.incoming - l.outgoing < 0;
            if last.is_some_and(|(l, turn)| short(l, *turn)) {
                self.stirred.remove(&place);
            }
        }
        self.settle(books, &mut effects)?;
        let standing = self.standing(books.book(), order.name);
        effects.settled.retain(|n| *n != order.name);
        Ok(Ok((standing.unwrap_or(Standing::Settled), effects)))
    }

    fn may_pay(&self, book: &Book, order: &Order) -> Result<(), Refusal> {
        self.known(order.name.party, order.sum.asset)?;
        self.known(order.to, order.sum.asset)?;
        if order.name.party == order.to {
            return Err(Refusal::Self_);
        }
        if order.sum.amount == 0 {
            return Err(Refusal::Nothing);
        }
        if order.priority > LAST {
            return Err(Refusal::Priority(order.priority));
        }
        if let Some(against) = order.against {
            self.known(order.to, against.asset)?;
            if against.amount == 0 {
                return Err(Refusal::Nothing);
            }
            if against.asset == order.sum.asset {
                return Err(Refusal::Asset(against.asset));
            }
        }
        for party in [order.name.party, order.to] {
            if self.suspended.contains(&party) {
                return Err(Refusal::Suspended(party));
            }
        }
        let second = book.clock() / SECOND;
        if self.closed >= date_of(second) {
            return Err(Refusal::Closed);
        }
        if u64::from(order.from) >= 1 << MINUTES {
            return Err(Refusal::TooMuch);
        }
        let begins = second.max(u64::from(order.from) * 60);
        if order.till.is_some_and(|till| till <= begins) {
            return Err(Refusal::TooLate);
        }
        if self.count >= self.room() {
            return Err(Refusal::Full(self.room()));
        }
        Ok(())
    }

    /// Whether a payment can settle by itself: nothing goes before it, and
    /// there is the money and the room for it.
    fn covers(&self, book: &Book, order: &Order) -> bool {
        let amount = i128::from(order.sum.amount);
        let after = self.balance(book, order.place()) - amount;
        let Some(line) = self.lines.get(&order.place()) else {
            return after >= 0;
        };
        let first = line.waiting.first_key_value();
        let under = |used: i128, limit: Option<&u64>| {
            limit.is_none_or(|limit| used + amount <= i128::from(*limit))
        };
        let used = line.out_to.get(&order.to).copied().unwrap_or(0);
        let kept = if order.priority == 0 { 0 } else { line.kept };
        first.is_none_or(|((priority, _), _)| *priority > order.priority)
            && after >= i128::from(kept)
            && under(line.out_today, line.limit.as_ref())
            && under(used, line.limits.get(&order.to))
    }

    /// Takes a payment back that still waits. Half of a trade that both
    /// sides have agreed to is no longer one side's to take back.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn cancel<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        name: Name,
    ) -> Answer<Effects> {
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let w = match self.waiting(books.book(), name) {
            Ok((w, _)) => w,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if self.agreed(&w) {
            return Ok(Err(Refusal::Agreed));
        }
        self.let_go(books, &[w], code::CANCELLED, &mut effects)?;
        effects.let_go.retain(|n| *n != name);
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// Gives a payment that waits another priority. It goes behind those
    /// that have that priority already.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn change<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        name: Name,
        priority: u8,
    ) -> Answer<Effects> {
        if priority > LAST {
            return Ok(Err(Refusal::Priority(priority)));
        }
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let (w, version) = match self.waiting(books.book(), name) {
            Ok(found) => found,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // Said again, it is done already.
        if w.order.priority == priority {
            return Ok(Ok(effects));
        }
        let Some(version) = version.checked_add(1) else {
            return Ok(Err(Refusal::TooMuch));
        };
        let clock = books.book().clock();
        let order = Order {
            priority,
            ..w.order
        };
        let id = id_of(kind::PAYMENT, version, name);
        let mut again = self.reservation(id, &order);
        // Counted from the second of the two transfers of this chain.
        again.timeout = w.due.map_or(0, |due| (due - clock - 1).max(1));
        let chain = vec![self.end(&w, code::CHANGED).linked(), again];
        House::submit(books, chain)?;
        self.leave(&w);
        self.enter(
            Waiting {
                order,
                id,
                since: clock + 1,
                due: w.due.map(|due| due.max(clock + 2)),
            },
            clock,
        );
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    fn waiting(&self, book: &Book, name: Name) -> Result<(Waiting, u16), Refusal> {
        let (version, t) = House::latest(book, name).ok_or(Refusal::Unknown)?;
        match House::stands(book, &t) {
            Standing::Waiting => {}
            over => return Err(Refusal::Over(over)),
        }
        let w = self.find(&t).ok_or(Refusal::Unknown)?;
        Ok((w, version))
    }

    /// Whether the other half of this trade waits too. Trades that are alike
    /// find their halves in sequence, the first the first.
    fn agreed(&self, w: &Waiting) -> bool {
        let Some(trade) = w.order.trade() else {
            return false;
        };
        let others = self.trades.get(&trade.other()).map_or(0, BTreeSet::len);
        let mine = self.trades.get(&trade);
        // One that waits for its time to come is not among them yet.
        mine.is_some_and(|m| m.contains(&w.turn()) && m.range(..w.turn()).count() < others)
    }

    fn end(&self, w: &Waiting, code: u16) -> Transfer {
        let mut end = self.reservation(end_of(w.id), &w.order).with_code(code);
        end.flags.pending = false;
        end.flags.void_pending = true;
        end.pending_id = Some(w.id);
        end
    }

    /// Lets go of payments that wait, for the reason `code` says.
    fn let_go<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        these: &[Waiting],
        code: u16,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        if these.is_empty() {
            return Ok(());
        }
        let mut chain: Vec<Transfer> = these.iter().map(|w| self.end(w, code).linked()).collect();
        if let Some(last) = chain.last_mut() {
            last.flags.linked = false;
        }
        House::submit(books, chain)?;
        for w in these {
            self.leave(w);
            effects.let_go.push(w.order.name);
        }
        Ok(())
    }

    /// Money comes in, under a number that is the party's own. Said twice it
    /// comes in once.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn bring<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        name: Name,
        sum: Sum,
    ) -> Answer<Effects> {
        self.over_the_door(books, name, sum, true)
    }

    /// Money goes out again: any that the party has, for nothing here has a
    /// claim on it that is not settled.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn take<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        name: Name,
        sum: Sum,
    ) -> Answer<Effects> {
        self.over_the_door(books, name, sum, false)
    }

    fn over_the_door<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        name: Name,
        sum: Sum,
        comes: bool,
    ) -> Answer<Effects> {
        let place = match self.known(name.party, sum.asset) {
            Ok(_) if sum.amount == 0 => return Ok(Err(Refusal::Nothing)),
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let (outside, money) = (self.outside(sum.asset), self.money(place));
        let (kind, code, debit, credit) = if comes {
            (kind::BROUGHT, code::BROUGHT, outside, money)
        } else {
            (kind::TAKEN, code::TAKEN, money, outside)
        };
        let id = id_of(kind, 0, name);
        let amount = u128::from(sum.amount);
        let moved = Transfer::new(id, debit, credit, amount, sum.asset, self.today).with_code(code);
        if let Some(before) = books.book().transfer(id) {
            let same = Transfer {
                timestamp: before.timestamp,
                effective: before.effective,
                ..moved
            } == before;
            return Ok(if same {
                Ok(effects)
            } else {
                Err(Refusal::KeyTaken)
            });
        }
        if !comes && self.balance(books.book(), place) < i128::from(sum.amount) {
            return Ok(Err(Refusal::Short));
        }
        House::submit(books, vec![moved])?;
        if comes {
            self.stirred.insert(place);
        }
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// A party keeps this much of its money for urgent payments.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn keep<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
        kept: Sum,
    ) -> Answer<Effects> {
        let place = match self.known(party, kept.asset) {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        self.line(place).kept = kept.amount;
        self.say(books, place, code::KEEPS, said(Some(kept.amount)), 0)
    }

    /// A party limits how much more it pays, on one day, than it is paid: by
    /// one other party, or by all together. `None` lifts the limit. Trades
    /// are not counted.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn limit<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
        asset: Ledger,
        to: Option<u32>,
        amount: Option<u64>,
    ) -> Answer<Effects> {
        let known = self.known(party, asset).and_then(|place| match to {
            Some(to) if to == party => Err(Refusal::Self_),
            Some(to) => self.known(to, asset).map(|_| place),
            None => Ok(place),
        });
        let place = match known {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let code = if let Some(to) = to {
            self.limit_one(place, to, amount);
            code::LIMITS_ONE
        } else {
            self.line(place).limit = amount;
            code::LIMITS_ALL
        };
        self.say(books, place, code, said(amount), to.unwrap_or(0).into())
    }

    /// Writes down what a party said, and does what follows from it.
    fn say<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        place: Place,
        code: u16,
        amount: u128,
        about: u128,
    ) -> Answer<Effects> {
        let mut effects = Effects::default();
        let id = own_id(books.book().clock(), 0);
        House::submit(books, vec![self.noted(id, place, code, amount, about)])?;
        self.stirred.insert(place);
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    fn noted(
        &self,
        id: TransferId,
        place: Place,
        code: u16,
        amount: u128,
        about: u128,
    ) -> Transfer {
        let says = self.account(place, code::SAYS);
        let heard = self.heard(place.asset);
        Transfer::new(id, says, heard, amount, place.asset, self.today)
            .with_code(code)
            .with_user_data(about)
    }

    /// The number of the last signed order that was heard of a signer, or
    /// nought.
    #[must_use]
    pub fn last_heard(&self, by: u32) -> u64 {
        self.heard.get(&by).copied().unwrap_or(0)
    }

    /// The signed order that was begun last, if nothing says it was done. It
    /// may be done once more: nothing came since.
    #[must_use]
    pub const fn unfinished(&self) -> Option<Heard> {
        self.unfinished
    }

    fn hear(&mut self, heard: Heard) {
        self.heard.insert(heard.by, heard.number);
        self.unfinished = Some(heard);
    }

    /// Writes down where orders are, each by whatever number its giver knows
    /// it and all before it by. If the last of them was signed, that it was
    /// heard is written with it, in one piece.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn mark<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        marks: &[(u128, Mark)],
        heard: Option<Heard>,
    ) -> Result<(), Failed> {
        let place = Place {
            party: self.parties.first().copied().unwrap_or(0),
            asset: self.assets.first().copied().unwrap_or(Ledger(0)),
        };
        if marks.is_empty() {
            return Ok(());
        }
        let clock = books.book().clock();
        let written = marks.iter().map(|(order, mark)| {
            let amount = 1 + u128::from(mark.done) + 2 * u128::from(mark.once);
            (code::MARK, amount, *order)
        });
        let heard_as = |h: Heard| {
            (
                code::HEARD,
                h.number.into(),
                h.order << 32 | u128::from(h.by),
            )
        };
        let written = written.chain(heard.map(heard_as)).enumerate();
        let noted = written.map(|(at, (code, amount, about))| {
            self.noted(own_id(clock, at), place, code, amount, about)
        });
        let noted = noted.collect();
        House::submit(books, noted)?;
        self.unfinished = None;
        if let Some(heard) = heard {
            self.hear(heard);
        }
        Ok(())
    }

    /// Everything [`House::mark`] wrote down, from the first.
    pub fn marks(book: &Book) -> impl Iterator<Item = (u128, Mark)> {
        let all = book.postings().filter_map(|p| book.transfer(p.transfer));
        all.filter(|t| t.code == code::MARK).map(|t| {
            let bits = t.amount.saturating_sub(1);
            let mark = Mark {
                done: bits & 1 != 0,
                once: bits & 2 != 0,
            };
            (t.user_data, mark)
        })
    }

    /// The signed orders that were heard and of which it is written down that
    /// they were done. The mark that comes next after one says so, or says
    /// that a run broke off in it.
    #[must_use]
    pub fn answered(book: &Book) -> BTreeSet<Heard> {
        let mut answered = BTreeSet::new();
        let mut last = None;
        for t in book.postings().filter_map(|p| book.transfer(p.transfer)) {
            if t.code == code::HEARD {
                last = Some(Heard::written(&t));
            } else if t.code == code::MARK {
                let done = t.amount.saturating_sub(1) & 1 != 0;
                answered.extend(last.take().filter(|_| done));
            }
        }
        answered
    }

    /// Tells the house the time, in seconds since 1970. It goes through
    /// every moment in between at which something was to happen. What was
    /// only good until then is let go, and what was not to settle before then
    /// may.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn time<S: Storage>(&mut self, books: &mut DurableBook<S>, second: u64) -> Answer<Effects> {
        let mut effects = Effects::default();
        let clock = books.book().clock();
        if second < clock / SECOND {
            return Ok(Err(Refusal::Past));
        }
        let Some(now) = second.checked_mul(SECOND).filter(|n| *n < u64::MAX / 2) else {
            return Ok(Err(Refusal::TooMuch));
        };
        // Whether a day that begins could change anything. One that began and
        // changed nothing is like the next.
        let mut dawns = true;
        while let Some((moment, dawn)) = self.next_moment(books.book().clock(), now, dawns) {
            let before = self.count;
            self.expire(books, moment, &mut effects)?;
            self.settle(books, &mut effects)?;
            dawns = !dawn || self.count != before;
        }
        if now > books.book().clock() {
            self.expire(books, now, &mut effects)?;
        }
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// The first moment after `clock` and before `now` at which a payment's
    /// time comes, or is up, or limits begin again, and whether it is that.
    fn next_moment(&self, clock: u64, now: u64, dawns: bool) -> Option<(u64, bool)> {
        let from = self.later.keys().next();
        let from = from.map(|(minute, _)| u64::from(*minute) * 60 * SECOND);
        let till = self.deadlines.first().map(|(due, _)| *due);
        let waits = dawns && self.count > self.later.len();
        let day = 86_400 * SECOND;
        let dawn = waits.then(|| (clock / day + 1) * day);
        let ahead = |at: &u64| clock < *at && *at < now;
        let first = [from, till, dawn].into_iter().flatten().filter(ahead).min();
        first.map(|first| (first, Some(first) == dawn))
    }

    fn expire<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        now: u64,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let reply = books
            .submit(&Command::Expire { now })
            .map_err(Failed::Journal)?;
        for id in reply.expired {
            let t = books.book().transfer(id);
            let w = t.and_then(|t| self.find(&t));
            let w = w.ok_or_else(|| Failed::Defect(format!("{id:?} lapsed and did not wait")))?;
            self.leave(&w);
            effects.let_go.push(w.order.name);
        }
        Ok(())
    }

    /// Does what the time asks for, by the book's clock.
    fn wake<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let clock = books.book().clock();
        // The book lets go of what is due with the next command, and that
        // may be the one that would have settled it.
        if self.deadlines.first().is_some_and(|(due, _)| *due <= clock) {
            self.expire(books, clock, effects)?;
        }
        let second = clock / SECOND;
        let today = date_of(second);
        if today != self.today {
            // Limits are for one day.
            self.today = today;
            for (place, line) in &mut self.lines {
                line.out_today = 0;
                line.out_to.clear();
                if !line.waiting.is_empty() {
                    self.stirred.insert(*place);
                }
            }
        }
        while let Some(first) = self.later.first_entry()
            && u64::from(first.key().0) * 60 <= second
        {
            let w = first.remove();
            self.queue(w);
        }
        Ok(())
    }

    /// Writes one chain, which the book is known to accept.
    fn submit<S: Storage>(
        books: &mut DurableBook<S>,
        transfers: Vec<Transfer>,
    ) -> Result<(), Failed> {
        let now = books.book().clock();
        let command = Command::CreateTransfers { now, transfers };
        let reply = books.submit(&command).map_err(Failed::Journal)?;
        if reply == Reply::default() {
            return Ok(());
        }
        let first = reply.transfer_errors.first();
        Err(Failed::Defect(format!(
            "the book refused what it should not: {first:?}"
        )))
    }

    /// Settles all that can settle, after something has changed where it is
    /// `stirred`.
    fn settle<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        loop {
            self.wake(books, effects)?;
            let stirred = core::mem::take(&mut self.stirred);
            let may = |place: &Place| self.may_go(books.book(), *place);
            let start: Vec<Place> = stirred.into_iter().filter(may).collect();
            if start.is_empty() {
                return Ok(());
            }
            self.release(books, &start, effects)?;
            // What has settled was all that could: if more could now, it
            // could have settled along with it.
            self.stirred.clear();
        }
    }

    /// Whether there would be money for the first payment of a queue, if
    /// everybody who has a payment to this party waiting made it.
    fn may_go(&self, book: &Book, place: Place) -> bool {
        self.lines.get(&place).is_some_and(|line| {
            let first = line.waiting.first_key_value();
            first.is_some_and(|(_, w)| {
                self.balance(book, place) + line.incoming >= i128::from(w.order.sum.amount)
            })
        })
    }

    fn release<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        start: &[Place],
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let asked = self.ask(books.book(), start);
        let answer = release(&asked.question);
        let answer = answer.map_err(|e| Failed::Defect(format!("cannot be worked out: {e:?}")))?;
        // The checker's word, and not the solver's.
        let count = verify(&asked.question, &answer);
        let count = count.map_err(|e| Failed::Defect(format!("not proven: {e:?}")))?;
        if count == 0 {
            return Ok(());
        }
        let goes = asked.waiting.iter().zip(&answer.settles);
        let these: Vec<Waiting> = goes.filter(|(_, goes)| **goes).map(|(w, _)| *w).collect();
        House::submit(books, self.together(books.book().clock(), &these))?;
        for w in &these {
            self.leave(w);
            if w.order.against.is_none() {
                let amount = u128::from(w.order.sum.amount);
                self.count_out(w.order.place(), w.order.to, amount);
            }
            effects.settled.push(w.order.name);
        }
        Ok(())
    }

    /// The chain that settles these payments together.
    fn together(&self, clock: u64, these: &[Waiting]) -> Vec<Transfer> {
        let mut chain: Vec<Transfer> = Vec::with_capacity(these.len() * 2);
        let mut add = |t: Transfer| {
            let id = own_id(clock, chain.len());
            chain.push(Transfer { id, ..t }.linked());
        };
        let mut sides: BTreeMap<Place, [u128; 2]> = BTreeMap::new();
        for w in these {
            let mut post = self.reservation(w.id, &w.order);
            post.flags.pending = false;
            post.flags.post_pending = true;
            post.pending_id = Some(w.id);
            add(post);
            let amount = u128::from(w.order.sum.amount);
            sides.entry(w.order.place()).or_default()[0] += amount;
            sides.entry(w.order.payee()).or_default()[1] += amount;
        }
        for (place, [pays, paid]) in sides {
            let of = |code| self.account(place, code);
            let mut set = |debit, credit, amount, code| {
                if amount > 0 {
                    let blank = TransferId(0);
                    let leg = Transfer::new(blank, debit, credit, amount, place.asset, self.today);
                    add(leg.with_code(code));
                }
            };
            let both = pays.min(paid);
            set(of(code::IS_PAID), of(code::PAYS), both, code::SET_OFF);
            let (money, less, more) = (of(code::MONEY), pays - both, paid - both);
            set(money, of(code::PAYS), less, code::DIFFERENCE);
            set(of(code::IS_PAID), money, more, code::DIFFERENCE);
        }
        if let Some(last) = chain.last_mut() {
            last.flags.linked = false;
        }
        chain
    }

    /// The question of what can settle, for these queues and all that can
    /// be helped by them, one after another. Whatever can settle has to take
    /// along a payment from one of these queues, because nothing could
    /// before they changed; and it only takes along queues that are paid by
    /// others it takes along.
    fn ask(&self, book: &Book, start: &[Place]) -> Asked {
        let mut asked = Asked::default();
        let mut numbers: BTreeMap<Place, u32> = BTreeMap::new();
        let mut places: Vec<Place> = Vec::new();
        let mut number = |place: Place, places: &mut Vec<Place>| {
            *numbers.entry(place).or_insert_with(|| {
                places.push(place);
                u32::try_from(places.len() - 1).unwrap_or(u32::MAX)
            })
        };
        for place in start {
            number(*place, &mut places);
        }
        let mut halves: BTreeMap<Trade, Vec<usize>> = BTreeMap::new();
        let mut next = 0;
        while let Some(place) = places.get(next).copied() {
            let from = u32::try_from(next).unwrap_or(u32::MAX);
            next += 1;
            let Some(line) = self.lines.get(&place) else {
                continue;
            };
            for w in line.waiting.values() {
                let to = number(w.order.payee(), &mut places);
                let half = if let Some(trade) = w.order.trade() {
                    if self.trades.contains_key(&trade.other()) {
                        let theirs = Place {
                            party: trade.from,
                            asset: trade.gets.asset,
                        };
                        number(theirs, &mut places);
                    }
                    let place = asked.waiting.len();
                    halves.entry(trade).or_default().push(place);
                    Half::Missing
                } else {
                    Half::Not
                };
                asked.question.payments.push(Payment {
                    from,
                    to,
                    amount: w.order.sum.amount,
                    urgent: w.order.priority == 0,
                    half,
                });
                asked.waiting.push(*w);
            }
        }
        for (trade, mine) in &halves {
            let theirs = halves.get(&trade.other());
            for (mine, theirs) in mine.iter().zip(theirs.into_iter().flatten()) {
                let half = u32::try_from(*theirs).map_or(Half::Missing, Half::With);
                asked.question.payments[*mine].half = half;
            }
        }
        for (from, place) in (0..).zip(&places) {
            let line = self.lines.get(place);
            let left = |limit: u64, used: i128| i128::from(limit) - used;
            asked.question.queues.push(Queue {
                balance: self.balance(book, *place),
                kept: line.map_or(0, |l| l.kept.into()),
                room: line.and_then(|l| Some(left(l.limit?, l.out_today))),
            });
            for (other, limit) in line.into_iter().flat_map(|l| &l.limits) {
                let to = numbers.get(&Place {
                    party: *other,
                    ..*place
                });
                let used = line.and_then(|l| l.out_to.get(other)).copied();
                asked.question.pairs.extend(to.map(|to| Pair {
                    from,
                    to: *to,
                    room: left(*limit, used.unwrap_or(0)),
                }));
            }
        }
        asked.places = places;
        asked
    }

    fn everywhere(&self) -> Vec<Place> {
        let busy = self.lines.iter().filter(|(_, l)| !l.waiting.is_empty());
        busy.map(|(place, _)| *place).collect()
    }

    /// Settles whatever can settle anywhere. A house does this when it
    /// opens, in case the last run ended between a payment and what
    /// followed from it.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn resume<S: Storage>(&mut self, books: &mut DurableBook<S>) -> Result<Effects, Failed> {
        let mut effects = Effects::default();
        self.stirred.extend(self.everywhere());
        self.settle(books, &mut effects)?;
        Ok(effects)
    }

    /// Suspends a party. Everything of its or for it that waits is let go,
    /// and no more is taken. What has settled stays settled, and what it has
    /// stays its own.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn suspend<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
    ) -> Answer<Effects> {
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let place = match self.anywhere(party) {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if !self.suspended.insert(party) {
            return Ok(Ok(effects));
        }
        let its = |w: &&Waiting| w.order.name.party == party || w.order.to == party;
        let these: Vec<Waiting> = self.all_waiting().filter(its).copied().collect();
        self.note_and_let_go(
            books,
            (place, code::SUSPENDED, said(Some(1)), 0),
            (&these, code::STOPPED),
            &mut effects,
        )?;
        self.settle(books, &mut effects)?;
        Ok(Ok(effects))
    }

    /// Lets a suspended party back in, with nothing waiting.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn readmit<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        party: u32,
    ) -> Answer<Effects> {
        let place = match self.anywhere(party) {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        if !self.suspended.remove(&party) {
            return Ok(Ok(Effects::default()));
        }
        self.say(books, place, code::SUSPENDED, said(None), 0)
    }

    /// A place of a party, for what is said of it in every asset.
    fn anywhere(&self, party: u32) -> Result<Place, Refusal> {
        let asset = self.assets.first().copied();
        self.known(party, asset.unwrap_or(Ledger(0)))
    }

    /// Every payment that waits, for whatever it waits.
    pub fn all_waiting(&self) -> impl Iterator<Item = &Waiting> {
        let queued = self.lines.values().flat_map(|l| l.waiting.values());
        queued.chain(self.later.values())
    }

    /// Writes one thing down and lets go of the payments it ends, in one
    /// chain: a crash cannot leave the one without the other.
    fn note_and_let_go<S: Storage>(
        &mut self,
        books: &mut DurableBook<S>,
        (place, code, amount, about): (Place, u16, u128, u128),
        (these, why): (&[Waiting], u16),
        effects: &mut Effects,
    ) -> Result<(), Failed> {
        let id = own_id(books.book().clock(), 0);
        let mut chain = vec![self.noted(id, place, code, amount, about).linked()];
        chain.extend(these.iter().map(|w| self.end(w, why).linked()));
        if let Some(last) = chain.last_mut() {
            last.flags.linked = false;
        }
        House::submit(books, chain)?;
        for w in these {
            self.leave(w);
            effects.let_go.push(w.order.name);
        }
        Ok(())
    }

    /// What everybody still has to bring for all that waits to settle, and
    /// which payments no money would settle.
    #[must_use]
    pub fn needs(&self, book: &Book) -> Needs {
        let asked = self.ask(book, &self.everywhere());
        let mut rich = asked.question.clone();
        for queue in &mut rich.queues {
            // More than all payments there can be come to.
            queue.balance = 1 << 100;
        }
        let settles = release(&rich).map_or_else(
            |_| vec![false; rich.payments.len()],
            |answer| answer.settles,
        );
        let queues = &asked.question.queues;
        let mut after: Vec<i128> = queues.iter().map(|q| q.balance).collect();
        // What a queue has to be left with, once it settles more than what
        // is urgent.
        let mut floor = vec![0; queues.len()];
        // No money makes it later than it is.
        let mut held: Vec<Name> = self.later.values().map(|w| w.order.name).collect();
        for ((p, w), settles) in rich.payments.iter().zip(&asked.waiting).zip(settles) {
            if !settles {
                held.push(w.order.name);
                continue;
            }
            let (from, to) = (p.from as usize, p.to as usize);
            after[from] -= i128::from(p.amount);
            after[to] += i128::from(p.amount);
            if !p.urgent {
                floor[from] = queues[from].kept;
            }
        }
        let short = asked.places.iter().zip(after.iter().zip(&floor));
        let bring = short.filter_map(|(place, (after, floor))| {
            let amount = u128::try_from(floor - after).ok().filter(|a| *a > 0)?;
            Some((*place, amount))
        });
        Needs {
            bring: bring.collect(),
            held,
        }
    }

    /// Closes the day. What waits is let go, with nothing undone: it had
    /// not moved any money. Payments that are not to settle before a later
    /// day stay.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn close<S: Storage>(&mut self, books: &mut DurableBook<S>) -> Answer<(Needs, Effects)> {
        let mut effects = Effects::default();
        self.settle(books, &mut effects)?;
        let Some(asset) = self.assets.first().copied() else {
            return Ok(Err(Refusal::Asset(Ledger(0))));
        };
        if self.closed >= self.today {
            return Ok(Err(Refusal::Closed));
        }
        let needs = self.needs(books.book());
        let today = self.today;
        let over = |w: &&Waiting| date_of(u64::from(w.order.from) * 60) <= today;
        let these: Vec<Waiting> = self.all_waiting().filter(over).copied().collect();
        self.closed = today;
        let party = self.parties.first().copied().unwrap_or(0);
        let place = Place { party, asset };
        self.note_and_let_go(
            books,
            (place, code::CLOSED, said(None), today.into()),
            (&these, code::LAPSED),
            &mut effects,
        )?;
        self.settle(books, &mut effects)?;
        Ok(Ok((needs, effects)))
    }

    /// Whether the book holds a sound house and this is it: every payment
    /// that waits can be read, everything settled is paid, everybody's money
    /// is what was brought in, and nothing waits that could settle.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn check(&self, book: &Book) -> Result<(), Broken> {
        let read = self.rebuild(book)?;
        if read.remembered() != self.remembered() {
            return Err(Broken::Memory);
        }
        let mut money: BTreeMap<Ledger, i128> = BTreeMap::new();
        for a in book.accounts_between(chart::of(self.cell)) {
            let uneven = a.debits_posted != a.credits_posted;
            match a.code {
                code::PAYS | code::IS_PAID if uneven => return Err(Broken::Uneven(a.id)),
                code::MONEY | account::EXTERNAL => {
                    *money.entry(a.ledger).or_default() += a.credit_balance();
                }
                _ => {}
            }
        }
        if let Some((asset, _)) = money.iter().find(|(_, sum)| **sum != 0) {
            return Err(Broken::Total(*asset));
        }
        let asked = self.ask(book, &self.everywhere());
        let answer = release(&asked.question).map_err(|_| Broken::Memory)?;
        match verify(&asked.question, &answer) {
            Ok(0) => Ok(()),
            _ => Err(Broken::Idle),
        }
    }

    /// All of it but what makes no difference.
    fn remembered(&self) -> House {
        let mut all = self.clone();
        for line in all.lines.values_mut() {
            line.out_to.retain(|_, out| *out != 0);
        }
        all.lines.retain(|_, line| *line != Line::default());
        all.stirred.clear();
        all
    }
}

/// What a party has said of its money in one asset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// What is kept back for urgent payments.
    pub kept: u64,
    /// How much more may go out than come in on one day.
    pub limit: Option<u64>,
    /// The same, towards each other party.
    pub limits: BTreeMap<u32, u64>,
}

/// Where an order is that somebody may give again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// It is done. If it is not, it is about to be, and if nothing says
    /// later that it is done, nobody knows whether it was.
    pub done: bool,
    /// It does nothing more if it is given again.
    pub once: bool,
}

/// A signed order, as the house remembers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Heard {
    /// Who signed it: a party, or nought for the house itself.
    pub by: u32,
    /// Which of its signer's it is. The numbers rise.
    pub number: u64,
    /// As much of its digest as the book has room for: 96 bits.
    order: u128,
}

impl Heard {
    /// The signed order of this number, by the digest that was signed.
    #[must_use]
    pub fn new(by: u32, number: u64, signed: Digest) -> Heard {
        let bytes = signed.0.first_chunk().copied().unwrap_or_default();
        Heard {
            by,
            number,
            order: u128::from_le_bytes(bytes) >> 32,
        }
    }

    fn written(t: &Transfer) -> Heard {
        Heard {
            by: low_u32(t.user_data, 32),
            number: u64::try_from(t.amount).unwrap_or(u64::MAX),
            order: t.user_data >> 32,
        }
    }
}

/// What everybody still has to bring.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Who is short, and by how much. If all of them bring it, everything
    /// settles but what is `held`.
    pub bring: Vec<(Place, u128)>,
    /// Payments that money alone does not settle now: their time has not
    /// come, the other half is missing, or a limit stands in the way, of
    /// these or of one before them.
    pub held: Vec<Name>,
}

/// A question, and what its numbers stand for.
#[derive(Default)]
struct Asked {
    question: Question,
    places: Vec<Place>,
    waiting: Vec<Waiting>,
}

/// The id of a transfer the house makes of its own accord.
fn own_id(clock: u64, index: usize) -> TransferId {
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    TransferId(kind::OTHER << 120 | u128::from(clock) << 32 | u128::from(index))
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Stranger(party) => write!(f, "there is no party {party} in this house"),
            Refusal::Asset(_) => f.write_str("the house does not deal in this, or not like this"),
            Refusal::Self_ => f.write_str("nobody pays themselves"),
            Refusal::Nothing => f.write_str("an amount has to be more than nothing"),
            Refusal::Priority(p) => write!(f, "priorities run from 0, urgent, to {LAST}, not {p}"),
            Refusal::KeyTaken => f.write_str("this key is taken by something that says otherwise"),
            Refusal::Suspended(party) => write!(f, "party {party} is suspended"),
            Refusal::Closed => f.write_str("the day is closed"),
            Refusal::TooLate => f.write_str("its time is up before it could settle"),
            Refusal::Full(n) => write!(f, "{n} payments wait already, and no more may"),
            Refusal::Short => f.write_str("the party does not have that much"),
            Refusal::Unknown => f.write_str("there is no such payment"),
            Refusal::Over(Standing::Settled) => f.write_str("it has settled, and that is final"),
            Refusal::Over(_) => f.write_str("it does not wait any more"),
            Refusal::Agreed => f.write_str(
                "both sides have given their half of this trade, and one alone cannot take it back",
            ),
            Refusal::Past => f.write_str("the time does not go back"),
            Refusal::TooMuch => f.write_str("that is more than the house can count"),
        }
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failed::Journal(e) => e.fmt(f),
            Failed::Defect(what) => write!(f, "this is a defect in laicai: {what}"),
        }
    }
}

impl core::error::Error for Failed {}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Broken::Reservation(id) => write!(f, "reservation {id:?} is no payment"),
            Broken::Uneven(id) => write!(f, "account {id:?} was settled and not paid"),
            Broken::Total(_) => {
                f.write_str("the parties do not have, between them, what was brought in")
            }
            Broken::Crowded(n) => {
                write!(
                    f,
                    "{n} payments wait, too many for a house of so many parties"
                )
            }
            Broken::Idle => f.write_str("payments wait that could settle"),
            Broken::Memory => f.write_str("what is remembered is not what the book says"),
        }
    }
}
