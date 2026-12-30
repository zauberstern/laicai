//! A market as the book sees it.
//!
//! Each trader has a cash account and a units account, and neither may go
//! below zero. The market has two escrow accounts, one for each.
//!
//! * **An order that is waiting is one open reservation** from the trader's
//!   account to escrow: a buyer's cash, price times quantity, or a seller's
//!   units. The reservation carries the order's number and price, so the
//!   book alone says who is waiting ([`Venue::rebuild`]).
//! * **A trade settles reservations.** The waiting order's reservation is
//!   posted for what trades, and reserved again for what is left of it,
//!   with its old number and so its old place in the queue. An arriving
//!   order whose trader can cover all of it at its own price pays each
//!   order it meets directly, is paid by escrow once, and is reserved only
//!   for what waits. Any other arriving order is reserved in full first,
//!   posted for what it pays, and reserved again for what waits.
//! * **An order is one chain.** All of the above for one arriving order is
//!   one linked chain of transfers, which the book takes whole or refuses
//!   whole. The order book changes only after the book has said yes.
//!
//! The book is the only judge that refuses. The market asks whether a
//! trader can cover an order only to choose between the two chains, and a
//! trader short of cash is still found out by the reservation at the head
//! of the chain, by the same rule that guards every other account in
//! laicai.

use core::convert::Infallible;
use core::fmt;

use laicai_book::{
    Account, Book, Command, DurableBook, JournalError, Ledger, Reply, Storage, Transfer,
    TransferError, TransferFlags, code as account,
};
use laicai_core::{AccountId, CellId, Currency, InstrumentId, TransferId};

use crate::orders::{Kind, Numbered, Order, Orders, Plan, Refused, Side, Stop};

/// How many waiting orders one arriving order may meet. It bounds the
/// chain one order can ask the book to take: four transfers for each
/// order met, and three more.
pub const MAX_FILLS: usize = 1_000;

/// The codes a market writes into the book.
pub mod code {
    /// An account: what the market holds between a trade's two halves.
    pub const ESCROW: u16 = 50;
    /// A transfer: the reservation that is an order waiting.
    pub const ORDER: u16 = 1;
    /// A transfer: one leg of a trade.
    pub const TRADE: u16 = 2;
    /// A transfer: cash or units paid in from outside.
    pub const DEPOSIT: u16 = 3;
    /// A transfer: an order given up, by its owner or because nothing
    /// was left for it to do.
    pub const RELEASE: u16 = 4;
}

/// Someone who trades here, numbered from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Trader(pub u64);

/// Which market: one instrument, for one currency, in one cell.
///
/// Everyone trading here is in the one cell. Value never crosses cells, so
/// a market is a cell, and its traders are accounts inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Market {
    /// The cell every account of the market is in.
    pub cell: CellId,
    /// What is paid.
    pub currency: Currency,
    /// What is traded.
    pub instrument: InstrumentId,
}

/// The kinds of account, in the top bits of an account's id.
mod kind {
    pub(super) const CASH: u128 = 1;
    pub(super) const UNITS: u128 = 2;
    pub(super) const ESCROW_CASH: u128 = 3;
    pub(super) const ESCROW_UNITS: u128 = 4;
    pub(super) const OUTSIDE_CASH: u128 = 5;
    pub(super) const OUTSIDE_UNITS: u128 = 6;
}

const fn account_id(kind: u128, slot: u32, trader: u64) -> AccountId {
    AccountId(kind << 96 | (slot as u128) << 64 | trader as u128)
}

impl Market {
    /// The ledger an order on `side` pays in: cash for a buyer, units for
    /// a seller.
    #[must_use]
    pub const fn ledger(&self, side: Side) -> Ledger {
        match side {
            Side::Buy => Ledger::currency(self.currency),
            Side::Sell => Ledger::instrument(self.instrument),
        }
    }

    /// The account a trader's order on `side` is paid from: their cash for
    /// a buy, their units for a sell.
    #[must_use]
    pub const fn account(&self, side: Side, trader: Trader) -> AccountId {
        match side {
            Side::Buy => account_id(kind::CASH, 0, trader.0),
            Side::Sell => account_id(kind::UNITS, self.instrument.0, trader.0),
        }
    }

    /// Where the market holds what orders on `side` have put up.
    #[must_use]
    pub const fn escrow(&self, side: Side) -> AccountId {
        match side {
            Side::Buy => account_id(kind::ESCROW_CASH, self.instrument.0, 0),
            Side::Sell => account_id(kind::ESCROW_UNITS, self.instrument.0, 0),
        }
    }

    /// Where deposits come from: the world outside the market, in cash
    /// for `Side::Buy` and in units for `Side::Sell`.
    #[must_use]
    pub const fn outside(&self, side: Side) -> AccountId {
        match side {
            Side::Buy => account_id(kind::OUTSIDE_CASH, 0, 0),
            Side::Sell => account_id(kind::OUTSIDE_UNITS, self.instrument.0, 0),
        }
    }

    /// The commands that open the market in an empty book: its accounts,
    /// and what each trader brings.
    #[must_use]
    pub fn open(&self, now: u64, effective: u32, traders: &[Opening]) -> [Command; 2] {
        let plain = |id, side, code| Account::new(id, self.cell, self.ledger(side), code);
        let mut accounts = Vec::with_capacity(4 + 2 * traders.len());
        for side in [Side::Buy, Side::Sell] {
            accounts.push(plain(self.escrow(side), side, code::ESCROW).non_negative());
            accounts.push(plain(self.outside(side), side, account::EXTERNAL));
        }
        for t in traders {
            let (cash, units) = (account::CASH, account::POSITION);
            accounts.push(plain(self.account(Side::Buy, t.trader), Side::Buy, cash).non_negative());
            accounts
                .push(plain(self.account(Side::Sell, t.trader), Side::Sell, units).non_negative());
        }
        let now = now.max(1);
        let then = now.saturating_add(count(accounts.len()));
        let mut chain = Chain::new(then, effective, 0);
        for t in traders {
            for (side, amount) in [(Side::Buy, t.cash), (Side::Sell, t.units)] {
                if amount > 0 {
                    let (from, to) = (self.outside(side), self.account(side, t.trader));
                    chain.pay(from, to, amount, self.ledger(side), code::DEPOSIT);
                }
            }
        }
        // Linked: a market in which some were paid in and some were not is
        // not one anybody asked for.
        let transfers = chain.linked();
        [
            Command::CreateAccounts { now, accounts },
            Command::CreateTransfers {
                now: then,
                transfers,
            },
        ]
    }

    /// The trader whose account on `side` this is, if it is one.
    fn trader(&self, side: Side, account: AccountId) -> Option<Trader> {
        let trader = Trader(u64::try_from(account.0 & u128::from(u64::MAX)).ok()?);
        (trader.0 > 0 && self.account(side, trader) == account).then_some(trader)
    }
}

/// What a trader has when the market opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    /// Who.
    pub trader: Trader,
    /// Cash, in the currency's minor units.
    pub cash: u128,
    /// Units of the instrument.
    pub units: u128,
}

/// An order as a trader sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Who is asking.
    pub trader: Trader,
    /// The trader's own number for this order, never used twice. Sending
    /// an order again with its key is answered and changes nothing.
    pub key: u64,
    /// Buying or selling.
    pub side: Side,
    /// The worst price accepted, in the currency's minor units per unit.
    pub price: u64,
    /// How many units.
    pub quantity: u64,
    /// What becomes of the part that does not trade at once.
    pub kind: Kind,
}

/// One trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trade {
    /// The number of the order that was waiting.
    pub maker: u64,
    /// The number of the order that arrived.
    pub taker: u64,
    /// Who paid cash and received units.
    pub buyer: Trader,
    /// Who gave units and received cash.
    pub seller: Trader,
    /// The price per unit: the waiting order's.
    pub price: u64,
    /// How many units.
    pub quantity: u64,
}

/// What became of an order the market took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    /// The number the market gave it. Lower numbers came first; cancel
    /// it by this.
    pub number: u64,
    /// The trades it made on arriving, in order.
    pub trades: Vec<Trade>,
    /// How many units now wait in the book.
    pub resting: u64,
    /// How many units were given up.
    pub dropped: u64,
    /// Why it stopped trading early, if it did.
    pub stop: Option<Stop>,
}

/// Why the market did not do as asked. Nothing has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The order itself was not one the book can take.
    Order(Refused),
    /// The trader has used this key before, for the order numbered here.
    KeyTaken {
        /// The order the key was used for.
        number: u64,
    },
    /// No such trader in this market.
    UnknownTrader,
    /// The trader cannot cover the order: a buyer needs price times
    /// quantity in cash that is not already held for other orders, a seller
    /// the units.
    NotEnough,
    /// No order with this number is waiting for this trader.
    NoSuchOrder,
    /// The books cannot count this high. No total of an account may pass
    /// the largest signed 128-bit number, and price times quantity, or
    /// what an account has seen move over its whole life, would.
    TooLarge,
    /// The book refused for a reason the market did not expect. This is a
    /// defect in the market, and the refusal is the book catching it.
    Book(TransferError),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Order(Refused::NoQuantity) => f.write_str("the order asks for no units"),
            Refusal::Order(Refused::NoPrice) => f.write_str("the order names no price"),
            Refusal::Order(Refused::NumberTaken) => {
                f.write_str("an order with this number is waiting already")
            }
            Refusal::Order(Refused::WouldTrade) => {
                f.write_str("the order was to wait, and some of it would trade at once")
            }
            Refusal::KeyTaken { number } => {
                write!(f, "this key was used before, for order {number}")
            }
            Refusal::UnknownTrader => f.write_str("no such trader in this market"),
            Refusal::NotEnough => f.write_str("not enough free cash or units to cover the order"),
            Refusal::NoSuchOrder => f.write_str("no such order is waiting for this trader"),
            Refusal::TooLarge => f.write_str("the books cannot count as high as this order needs"),
            Refusal::Book(e) => write!(f, "the book refused, which it should not have: {e:?}"),
        }
    }
}

/// What is wrong with a book that should hold a market and does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// A reservation into escrow that is not an order: wrong account,
    /// no price, an amount that is not price times a whole quantity, a
    /// number another order has or that is later than the reservation
    /// itself, or a time at which it lapses.
    Reservation(TransferId),
    /// A buyer waits at a price a waiting seller accepts.
    Crossed,
    /// An escrow account is missing, holds something no order explains,
    /// or has kept part of a trade.
    Escrow(AccountId),
    /// The orders in memory are not the orders in the book.
    Drift,
}

/// Something that keeps a book and takes commands for it.
///
/// The market is written against this, so that the same code runs on a
/// bare [`Book`] in memory and on a [`DurableBook`] that writes each
/// command to its journal first.
pub trait Books {
    /// Why a command could not be taken at all, as opposed to refused.
    type Error;

    /// The book, for reading.
    fn book(&self) -> &Book;

    /// Applies one command.
    fn submit(&mut self, command: &Command) -> Result<Reply, Self::Error>;
}

impl Books for Book {
    type Error = Infallible;

    fn book(&self) -> &Book {
        self
    }

    fn submit(&mut self, command: &Command) -> Result<Reply, Infallible> {
        Ok(self.execute(command))
    }
}

impl<S: Storage> Books for DurableBook<S> {
    type Error = JournalError;

    fn book(&self) -> &Book {
        DurableBook::book(self)
    }

    fn submit(&mut self, command: &Command) -> Result<Reply, JournalError> {
        DurableBook::submit(self, command)
    }
}

/// A [`DurableBook`] that is let run ahead of its journal, for whoever
/// answers many orders at once and has them all on the disk first with
/// [`DurableBook::catch_up`].
#[derive(Debug)]
pub struct Ahead<'a, S: Storage>(pub &'a mut DurableBook<S>);

impl<S: Storage> Books for Ahead<'_, S> {
    type Error = Infallible;

    fn book(&self) -> &Book {
        self.0.book()
    }

    fn submit(&mut self, command: &Command) -> Result<Reply, Infallible> {
        Ok(self.0.submit_ahead(command))
    }
}

/// A market and the orders waiting in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Venue {
    market: Market,
    /// In a box, so that what the order book keeps at hand does not push
    /// the rest of the market about in memory. Sixty-four unused bytes here
    /// once cost a crowded market a twentieth of its time.
    orders: Box<Orders>,
    /// The open reservation that each waiting order is.
    held: Numbered<TransferId>,
    max_fills: usize,
    /// Whether every order is held before anything else is done.
    holds_first: bool,
    spare: Spare,
}

/// Room kept from one order for the next: a plan, a chain of transfers
/// and what the chain does to reservations. Whoever uses it clears it
/// first; what the last order left in it means nothing and says nothing
/// about the market, so two markets are the same market whatever room
/// each has.
#[derive(Clone, Debug, Default)]
struct Spare {
    plan: Plan,
    transfers: Vec<Transfer>,
    held: Vec<(u64, Option<TransferId>)>,
}

impl PartialEq for Spare {
    fn eq(&self, _: &Spare) -> bool {
        true
    }
}

impl Eq for Spare {}

impl Venue {
    /// A market with nobody waiting.
    #[must_use]
    pub fn new(market: Market) -> Venue {
        Venue {
            market,
            orders: Box::new(Orders::new()),
            held: Numbered::default(),
            max_fills: MAX_FILLS,
            holds_first: false,
            spare: Spare::default(),
        }
    }

    /// The same market, letting one order meet at most `max_fills` others.
    /// Never more than [`MAX_FILLS`].
    #[must_use]
    pub fn with_max_fills(mut self, max_fills: usize) -> Venue {
        self.max_fills = max_fills.min(MAX_FILLS);
        self
    }

    /// The same market, holding every order whole at its own price before
    /// anything else is done with it, whether or not it trades. This is the
    /// plain way and the slower one: an order that trades costs two
    /// transfers more. What each trader has and holds and the orders left
    /// waiting are the same either way, and so are the answers when both
    /// are given the same clock; a test holds the two together. Escrow's
    /// running totals differ, since less passes through it, and the book's
    /// own count moves on by less, so with no clock the numbers differ. A
    /// running total can count no further than 2^128, and holding first gets
    /// there first: from then on it refuses what the other way still takes.
    #[must_use]
    pub fn holding_first(mut self) -> Venue {
        self.holds_first = true;
        self
    }

    /// Which market this is.
    #[must_use]
    pub fn market(&self) -> &Market {
        &self.market
    }

    /// The orders waiting.
    #[must_use]
    pub fn orders(&self) -> &Orders {
        &self.orders
    }

    /// Reads the waiting orders out of a book: every open reservation into
    /// this market's escrow is one. This is how a market starts again, and
    /// it needs nothing but the book.
    pub fn rebuild(market: Market, book: &Book) -> Result<Venue, Broken> {
        let mut venue = Venue::new(market);
        let mut found = Vec::new();
        for t in book.open_reservations() {
            let side = if t.credit == market.escrow(Side::Buy) {
                Side::Buy
            } else if t.credit == market.escrow(Side::Sell) {
                Side::Sell
            } else {
                continue;
            };
            let order = read(&market, side, &t).ok_or(Broken::Reservation(t.id))?;
            found.push((order, t.id));
        }
        // Oldest first: each then joins the back of its price, which is
        // where the book puts it without looking.
        found.sort_unstable_by_key(|(order, id)| (order.number, id.0));
        for (order, id) in found {
            venue
                .orders
                .rest(order)
                .map_err(|_| Broken::Reservation(id))?;
            venue.held.insert(order.number, id);
        }
        if venue.orders.crossed() {
            return Err(Broken::Crossed);
        }
        Ok(venue)
    }

    /// Whether the market and the book still say the same thing: the
    /// orders in memory are the open reservations in the book, escrow holds
    /// exactly what those orders put up, and no trade has left anything
    /// behind in it.
    pub fn check(&self, book: &Book) -> Result<(), Broken> {
        let fresh = Venue::rebuild(self.market, book)?;
        if fresh.orders != self.orders || fresh.held != self.held {
            return Err(Broken::Drift);
        }
        for side in [Side::Buy, Side::Sell] {
            let id = self.market.escrow(side);
            let escrow = book.account(id).ok_or(Broken::Escrow(id))?;
            let put_up: u128 = self
                .orders
                .waiting(side)
                .map(|o| amount(side, o.price, o.quantity))
                .sum();
            let settled = escrow.debits_posted == escrow.credits_posted;
            if !settled || escrow.debits_pending != 0 || escrow.credits_pending != put_up {
                return Err(Broken::Escrow(id));
            }
        }
        Ok(())
    }

    /// Takes an order: trades what trades, and leaves the rest waiting or
    /// drops it, as its kind says.
    ///
    /// `now` is the time, and is moved up to the book's clock if it is
    /// behind. The order's number is that time, so numbers rise with every
    /// order. `effective` is the day the trades belong to.
    ///
    /// The outer result is the journal's: if the command could not be
    /// written down, nothing happened and the market should stop. The inner
    /// one is the market's answer.
    pub fn place<B: Books>(
        &mut self,
        books: &mut B,
        now: u64,
        effective: u32,
        ask: &Place,
    ) -> Result<Result<Accepted, Refusal>, B::Error> {
        let Some(key) = key_id(ask.trader, ask.key) else {
            return Ok(Err(Refusal::UnknownTrader));
        };
        if let Some(first) = books.book().transfer(key) {
            let number = first.timestamp;
            return Ok(Err(Refusal::KeyTaken { number }));
        }
        let now = now.max(books.book().clock());
        let order = Order {
            number: now,
            party: ask.trader.0,
            side: ask.side,
            price: ask.price,
            quantity: ask.quantity,
        };
        let mut plan = std::mem::take(&mut self.spare.plan);
        let planned = self
            .orders
            .plan_into(&order, ask.kind, self.max_fills, &mut plan);
        if let Err(refused) = planned {
            self.spare.plan = plan;
            return Ok(Err(Refusal::Order(refused)));
        }
        let room = (
            std::mem::take(&mut self.spare.transfers),
            std::mem::take(&mut self.spare.held),
        );
        // An order that trades and is covered pays the orders it meets
        // straight away. Any other is put up first, and the book says no
        // if it must.
        let pays = !self.holds_first && !plan.fills.is_empty();
        let (transfers, mut held) = if pays && self.covered(books.book(), &order) {
            self.paid(key, effective, &order, &plan, room)
        } else {
            self.chain(key, effective, &order, &plan, room)
        };
        let command = Command::CreateTransfers { now, transfers };
        let reply = books.submit(&command)?;
        if let Command::CreateTransfers { transfers, .. } = command {
            self.spare.transfers = transfers;
        }
        if let Some(refusal) = refusal(&reply) {
            (self.spare.plan, self.spare.held) = (plan, held);
            return Ok(Err(refusal));
        }
        self.orders.apply(&order, &plan);
        for (number, reservation) in held.drain(..) {
            match reservation {
                Some(id) => self.held.insert(number, id),
                None => self.held.remove(&number),
            };
        }
        self.spare.held = held;
        let trade = |fill: &crate::orders::Fill| {
            let (taker, maker) = (ask.trader, Trader(fill.maker.party));
            let (buyer, seller) = match ask.side {
                Side::Buy => (taker, maker),
                Side::Sell => (maker, taker),
            };
            Trade {
                maker: fill.maker.number,
                taker: order.number,
                buyer,
                seller,
                price: fill.maker.price,
                quantity: fill.quantity,
            }
        };
        let accepted = Accepted {
            number: order.number,
            trades: plan.fills.iter().map(trade).collect(),
            resting: plan.rests,
            dropped: plan.dropped,
            stop: plan.stop,
        };
        self.spare.plan = plan;
        Ok(Ok(accepted))
    }

    /// Takes a waiting order out of the book and frees what it held.
    /// Only its owner can; to anyone else it is not there. Returns the
    /// order as it stood.
    pub fn cancel<B: Books>(
        &mut self,
        books: &mut B,
        now: u64,
        effective: u32,
        trader: Trader,
        number: u64,
    ) -> Result<Result<Order, Refusal>, B::Error> {
        let own = |o: &&Order| o.party == trader.0;
        let Some(order) = self.orders.get(number).filter(own).copied() else {
            return Ok(Err(Refusal::NoSuchOrder));
        };
        let now = now.max(books.book().clock());
        let mut chain = Chain::over(now, effective, std::mem::take(&mut self.spare.transfers));
        chain.void(self.reservation(number), &self.market, &order);
        let transfers = chain.transfers;
        let command = Command::CreateTransfers { now, transfers };
        let reply = books.submit(&command)?;
        if let Command::CreateTransfers { transfers, .. } = command {
            self.spare.transfers = transfers;
        }
        if let Some(refusal) = refusal(&reply) {
            return Ok(Err(refusal));
        }
        self.orders.cancel(number);
        self.held.remove(&number);
        Ok(Ok(order))
    }

    /// The reservation a waiting order is. An order the market has lost
    /// track of gets an id no transfer has, so that the book refuses the
    /// chain that names it.
    fn reservation(&self, number: u64) -> TransferId {
        self.held.get(&number).copied().unwrap_or(TransferId(0))
    }

    /// Whether the book would let `order` be put up whole at its own
    /// price: the question a reservation asks, asked without making one.
    /// The market is the only writer of its book, so the answer still
    /// holds when the chain arrives.
    fn covered(&self, book: &Book, order: &Order) -> bool {
        let side = order.side;
        let (Some(trader), Some(escrow)) = (
            book.account(self.market.account(side, Trader(order.party))),
            book.account(self.market.escrow(side)),
        ) else {
            return false;
        };
        let most = i128::MAX.unsigned_abs();
        let wanted = amount(side, order.price, order.quantity);
        let Some(held) = trader.debits_pending.checked_add(wanted) else {
            return false;
        };
        let room = escrow
            .credits_pending
            .checked_add(wanted)
            .is_some_and(|sum| sum <= most);
        room && held <= most && held.saturating_add(trader.debits_posted) <= trader.credits_posted
    }

    /// The chain for an order that trades and that its trader can cover,
    /// which [`Venue::covered`] has said. What it trades it pays for at
    /// once, to each order it meets, and nothing of its own is held unless
    /// some of it is left to wait. The first transfer carries the key.
    fn paid(
        &self,
        key: TransferId,
        effective: u32,
        order: &Order,
        plan: &Plan,
        (transfers, mut held): Room,
    ) -> (Vec<Transfer>, Vec<(u64, Option<TransferId>)>) {
        let market = &self.market;
        // Three transfers for each order it meets, one that pays the
        // arriving trader, and one if some of the order waits.
        let mut chain = Chain::over(order.number, effective, transfers);
        chain.transfers.reserve(2 + 3 * plan.fills.len());
        held.clear();
        let taker = Trader(order.party);
        let (side, other) = (order.side, plan.fills[0].maker.side);
        let mut gets: u128 = 0;
        for fill in &plan.fills {
            let maker = &fill.maker;
            // The arriving trader pays the waiting one, at the waiting price.
            let owed = amount(side, maker.price, fill.quantity);
            let id = if chain.transfers.is_empty() {
                key
            } else {
                chain.next()
            };
            let (from, to) = (
                market.account(side, taker),
                market.account(side, Trader(maker.party)),
            );
            chain.pay_as(id, from, to, owed, market.ledger(side), code::TRADE);
            // The waiting order gives what it trades into escrow, and
            // keeps its place for the rest.
            let traded = amount(other, maker.price, fill.quantity);
            chain.post(self.reservation(maker.number), market, maker, traded);
            if fill.left() > 0 {
                let again = chain.next();
                chain.reserve(again, market, maker, fill.left());
                held.push((maker.number, Some(again)));
            } else {
                held.push((maker.number, None));
            }
            gets += traded;
        }
        // All of that leaves escrow for the arriving trader, at once.
        let (from, to) = (market.escrow(other), market.account(other, taker));
        chain.pay(from, to, gets, market.ledger(other), code::TRADE);
        if plan.rests > 0 {
            let again = chain.next();
            chain.reserve(again, market, order, plan.rests);
            held.push((order.number, Some(again)));
        }
        (chain.linked(), held)
    }

    /// The chain of transfers that is `order` doing what `plan` says, and
    /// what it does to the reservation of each order it touches. The whole
    /// order is held first, so this is also how the book comes to refuse
    /// an order that is not covered.
    fn chain(
        &self,
        key: TransferId,
        effective: u32,
        order: &Order,
        plan: &Plan,
        (transfers, mut held): Room,
    ) -> (Vec<Transfer>, Vec<(u64, Option<TransferId>)>) {
        let market = &self.market;
        // At most: the order's reservation, three transfers for each
        // order it meets and one more to pay that order, then the
        // settling of its own reservation and what is reserved again.
        let mut chain = Chain::over(order.number, effective, transfers);
        chain.transfers.reserve(3 + 4 * plan.fills.len());
        held.clear();

        // The whole order is put up first, at its own price. If the trader
        // cannot cover it, the chain ends here and nothing else is tried.
        chain.reserve(key, market, order, order.quantity);
        if plan.fills.is_empty() {
            if plan.rests == 0 {
                chain.void(key, market, order);
            } else {
                held.push((order.number, Some(key)));
            }
            return (chain.linked(), held);
        }

        // Each waiting order gives what it trades into its escrow, keeps
        // its place for the rest, and the arriving trader is paid from that
        // escrow.
        let taker = Trader(order.party);
        let mut gives: u128 = 0;
        for fill in &plan.fills {
            let maker = &fill.maker;
            let side = maker.side;
            let traded = amount(side, maker.price, fill.quantity);
            chain.post(self.reservation(maker.number), market, maker, traded);
            if fill.left() > 0 {
                let again = chain.next();
                chain.reserve(again, market, maker, fill.left());
                held.push((maker.number, Some(again)));
            } else {
                held.push((maker.number, None));
            }
            let (from, to) = (market.escrow(side), market.account(side, taker));
            chain.pay(from, to, traded, market.ledger(side), code::TRADE);
            gives += amount(order.side, maker.price, fill.quantity);
        }

        // The arriving order pays for what it got, at the prices it met.
        // Settling its reservation for that much frees the rest of it.
        let side = order.side;
        chain.post(key, market, order, gives);
        for fill in &plan.fills {
            let maker = Trader(fill.maker.party);
            let owed = amount(side, fill.maker.price, fill.quantity);
            let (from, to) = (market.escrow(side), market.account(side, maker));
            chain.pay(from, to, owed, market.ledger(side), code::TRADE);
        }
        if plan.rests > 0 {
            let again = chain.next();
            chain.reserve(again, market, order, plan.rests);
            held.push((order.number, Some(again)));
        }
        (chain.linked(), held)
    }
}

/// What `quantity` units cost an order on `side` at `price`: cash for a
/// buyer, the units themselves for a seller. Two 64-bit numbers multiplied
/// fit in 128 bits.
fn amount(side: Side, price: u64, quantity: u64) -> u128 {
    match side {
        Side::Buy => u128::from(price) * u128::from(quantity),
        Side::Sell => u128::from(quantity),
    }
}

/// The id of the first reservation of the order a trader gave `key`. The
/// top bit is clear; every other id the market makes has it set.
fn key_id(trader: Trader, key: u64) -> Option<TransferId> {
    let known = trader.0 > 0 && trader.0 <= u64::MAX >> 1;
    known.then(|| TransferId(u128::from(trader.0) << 64 | u128::from(key)))
}

/// An id for a transfer the market makes itself: the top bit, and the
/// timestamp the book will give the transfer, which no other transfer has.
fn minted(timestamp: u64) -> TransferId {
    TransferId(1 << 127 | u128::from(timestamp))
}

/// An order's number and price, as a reservation carries them.
fn pack(number: u64, price: u64) -> u128 {
    u128::from(number) << 64 | u128::from(price)
}

/// The order an open reservation into `side`'s escrow is, if it is one.
fn read(market: &Market, side: Side, t: &Transfer) -> Option<Order> {
    let party = market.trader(side, t.debit)?.0;
    let number = u64::try_from(t.user_data >> 64).ok()?;
    let price = u64::try_from(t.user_data & u128::from(u64::MAX)).ok()?;
    if t.code != code::ORDER || t.ledger != market.ledger(side) || price == 0 {
        return None;
    }
    // An order's number is the moment it was first reserved, so it is
    // never later than the reservation that stands for it now. And the
    // market's reservations do not lapse: one that did would leave the
    // order book holding an order the book had let go.
    if number == 0 || number > t.timestamp || t.timeout != 0 {
        return None;
    }
    let quantity = match side {
        Side::Buy if !t.amount.is_multiple_of(u128::from(price)) => return None,
        Side::Buy => t.amount / u128::from(price),
        Side::Sell => t.amount,
    };
    let quantity = u64::try_from(quantity).ok()?;
    Some(Order {
        number,
        party,
        side,
        price,
        quantity,
    })
}

/// The market's answer to a book that refused. The transfer that failed
/// is the one that is not merely undone with its chain.
fn refusal(reply: &Reply) -> Option<Refusal> {
    let undone = |e: &TransferError| *e == TransferError::LinkedEventFailed;
    let errors = &reply.transfer_errors;
    let (at, error) = errors.iter().find(|(_, e)| !undone(e)).or(errors.first())?;
    Some(match (at, error) {
        (0, TransferError::ExceedsCredits) => Refusal::NotEnough,
        (0, TransferError::DebitAccountNotFound) => Refusal::UnknownTrader,
        (_, TransferError::Overflow) => Refusal::TooLarge,
        (_, e) => Refusal::Book(*e),
    })
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Room for a chain and for what it does to reservations.
type Room = (Vec<Transfer>, Vec<(u64, Option<TransferId>)>);

/// The transfers of one command, in order. The book stamps the transfer
/// at place `i` with the command's time plus `i`, and the ids the market
/// makes are made from that stamp.
struct Chain {
    now: u64,
    effective: u32,
    transfers: Vec<Transfer>,
}

impl Chain {
    /// A chain that uses the room of an earlier one.
    fn over(now: u64, effective: u32, mut transfers: Vec<Transfer>) -> Chain {
        transfers.clear();
        Chain {
            now,
            effective,
            transfers,
        }
    }

    fn new(now: u64, effective: u32, most: usize) -> Chain {
        Chain {
            now,
            effective,
            transfers: Vec::with_capacity(most),
        }
    }

    /// The id the next transfer gets, unless it is given another.
    fn next(&self) -> TransferId {
        minted(self.now.saturating_add(count(self.transfers.len())))
    }

    /// Holds what `quantity` units of `order` cost, as the reservation
    /// `id`, carrying the order's number and price.
    fn reserve(&mut self, id: TransferId, market: &Market, order: &Order, quantity: u64) {
        let side = order.side;
        let (from, to) = (
            market.account(side, Trader(order.party)),
            market.escrow(side),
        );
        let held = amount(side, order.price, quantity);
        // Built where it is pushed: a transfer is large to hand along.
        self.transfers.push(Transfer {
            flags: TransferFlags {
                pending: true,
                ..TransferFlags::default()
            },
            code: code::ORDER,
            user_data: pack(order.number, order.price),
            ..Transfer::new(id, from, to, held, market.ledger(side), self.effective)
        });
    }

    /// Ends `order`'s reservation, moving `settled` of it into escrow and
    /// freeing the rest.
    fn post(&mut self, reservation: TransferId, market: &Market, order: &Order, settled: u128) {
        self.resolve(reservation, market, order, settled, code::TRADE);
    }

    /// Ends `order`'s reservation and frees all of it.
    fn void(&mut self, reservation: TransferId, market: &Market, order: &Order) {
        self.resolve(reservation, market, order, 0, code::RELEASE);
    }

    fn resolve(
        &mut self,
        reservation: TransferId,
        market: &Market,
        order: &Order,
        settled: u128,
        code: u16,
    ) {
        let side = order.side;
        let (from, to) = (
            market.account(side, Trader(order.party)),
            market.escrow(side),
        );
        let ledger = market.ledger(side);
        let id = self.next();
        self.transfers.push(Transfer {
            pending_id: Some(reservation),
            flags: TransferFlags {
                post_pending: code == code::TRADE,
                void_pending: code != code::TRADE,
                ..TransferFlags::default()
            },
            code,
            ..Transfer::new(id, from, to, settled, ledger, self.effective)
        });
    }

    /// Moves `amount` for good.
    fn pay(&mut self, from: AccountId, to: AccountId, amount: u128, ledger: Ledger, code: u16) {
        self.pay_as(self.next(), from, to, amount, ledger, code);
    }

    /// Moves `amount` for good, as the transfer `id`.
    fn pay_as(
        &mut self,
        id: TransferId,
        from: AccountId,
        to: AccountId,
        amount: u128,
        ledger: Ledger,
        code: u16,
    ) {
        self.transfers.push(Transfer {
            code,
            ..Transfer::new(id, from, to, amount, ledger, self.effective)
        });
    }

    /// The transfers, each but the last linked to the one after.
    fn linked(mut self) -> Vec<Transfer> {
        if let Some((_, rest)) = self.transfers.split_last_mut() {
            for t in rest {
                t.flags.linked = true;
            }
        }
        self.transfers
    }
}
