//! A payment house as the book sees it, in one cell.
//!
//! Every party has money here that came in first and cannot go below nothing.
//! Nobody is lent any, so nobody can fail to pay what was passed on.
//!
//! - **A payment that can settle does, in one transfer,** and is final.
//! - **A payment that waits is one open reservation** with all its terms. It
//!   holds no money, and the book alone says who waits ([`House::rebuild`]).
//! - **Payments that settle together are one linked chain,** each for its
//!   full amount; money moves only for each party's difference.
//! - **What waits has to.** After everything that happens, no set of those
//!   waiting could settle ([`House::check`]).

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{
    Account, Book, Command, DurableBook, Ledger, PendingState, Storage, Transfer, code as account,
};
use laicai_core::{AccountId, CellId, TransferId};

use super::clock::{SECOND, date_of};
use crate::chart;

mod day;
mod fault;
mod marks;
mod queue;
mod record;

pub use day::Needs;
pub use fault::{Broken, Failed, Refusal};
pub use marks::{Heard, Mark};
use queue::Turn;
use record::{MINUTES, end_of, id_of, kind, own_id, read, said};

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

/// The reservation, or settled payment, that a payment was when it was first
/// given, by the id of any that it was since.
pub(super) const fn first_of(id: TransferId) -> TransferId {
    TransferId(id.0 & !(0xffff << 96))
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

    /// Gives the house a payment. It settles if it can, by itself or with
    /// others that wait, and otherwise waits. One given again only hears
    /// where it has got to.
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

    /// Takes a payment back that still waits, unless it is half of a trade
    /// that both sides have agreed to.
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

    /// Gives a payment that waits another priority, behind those that have
    /// it.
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

    /// Money comes in, once for each number of the party's own.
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

    /// Money goes out again, any that the party has.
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

    /// Limits how much more a party pays on one day than it is paid, by one
    /// other or by all together. `None` lifts it. Trades are not counted.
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
