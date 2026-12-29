//! A strategy replayed in a real ledger: what it would have been left with,
//! and whether it would have been left at all.
//!
//! A backtest that multiplies weights by returns cannot go bankrupt. It
//! can lose more than everything on one day and win it back the next, and
//! what it prints then is a number and not a result. Here the account
//! begins with a sum and every gain, loss, fee and funding payment is a
//! booking in a [`Book`] whose cash cannot go below nothing. The margin of
//! what is held is a reservation: money that is there but cannot be spent.
//! When the book has no room for it, the account is closed, and it stays
//! closed.
//!
//! * [`Day`] is what the markets did, and what the strategy then wants.
//! * [`Replay`] keeps the account, day by day.
//!
//! What is held are contracts settled in cash every day, as perpetual
//! futures are. Prices are billionths of a dollar, what is held is counted
//! in millionths of a coin or a share, and money is in millionths of a
//! dollar.

use core::fmt;
use std::collections::BTreeMap;

use laicai_book::{Account, Book, Command, Ledger, Transfer, TransferFlags, code as account};
use laicai_core::{AccountId, CellId, Currency, TransferId};

/// A million, of which shares of the whole are counted.
pub const MILLION: u64 = 1_000_000;
/// The most a price may be: ten million dollars.
pub const DEAREST: u64 = 10_000_000_000_000_000;
/// The most the account may begin with: a billion dollars.
pub const LARGEST: u64 = 1_000_000_000_000_000;

/// The most a day may make: a trillion dollars. Beyond it a tape is wrong,
/// or whoever wrote it owns everything.
const MOST: i128 = 1_000_000_000_000_000_000;
/// The most that may be held, long and short added.
const WIDEST: u128 = 1_000_000_000_000_000_000_000_000;

/// What one contract did in a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// The highest price of the day.
    pub high: u64,
    /// The lowest.
    pub low: u64,
    /// The last.
    pub close: u64,
    /// What a holder paid that day for holding, in billionths of what was
    /// held. Below zero the holder was paid.
    pub funding: i64,
}

/// A day: what happened, and what is wanted at its close.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Day {
    /// The date, `yyyymmdd`.
    pub date: u32,
    /// Every contract that traded.
    pub prices: BTreeMap<u32, Price>,
    /// If anything is to be changed at the close: how much of each contract
    /// is wanted, in millionths of what the account is worth, below zero to
    /// be short. What is not named is sold.
    pub wants: Option<BTreeMap<u32, i64>>,
}

/// What trading costs and what holding needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    /// What the account begins with, in millionths of a dollar.
    pub purse: u64,
    /// Fee and slippage, in millionths of what is traded.
    pub fee: u64,
    /// The margin, in millionths of what is held, long and short added.
    pub margin: u64,
    /// Whether the margin is also asked for at the worst moment of a day:
    /// everything long at its low and everything short at its high, at once.
    /// It never was as bad as that, so an account that lives through it
    /// would have lived.
    pub worst: bool,
}

impl Default for Terms {
    fn default() -> Terms {
        Terms {
            purse: 1_000_000 * MILLION,
            fee: 1_000,
            margin: 50_000,
            worst: false,
        }
    }
}

/// What a day did to the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed {
    /// The date.
    pub date: u32,
    /// What the account was worth before, in millionths of a dollar.
    pub before: u64,
    /// What it is worth now.
    pub after: u64,
    /// The least it could have been worth during the day, before the day's
    /// fees.
    pub least: i128,
    /// Whether it was closed that day for want of margin.
    pub ruined: bool,
}

/// What is wrong with a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayError {
    /// It does not come after the one before.
    Backwards,
    /// This contract has a price that is none: nothing, too much, a close
    /// outside the day's range, or a thousand times yesterday's while held.
    Price(u32),
    /// More is wanted of this contract than a hundred times the account,
    /// or it has no price that day.
    Want(u32),
    /// The account would be worth more than a trillion dollars, or hold a
    /// million times that.
    TooMuch,
}

impl fmt::Display for DayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DayError::Backwards => write!(f, "it does not come after the day before it"),
            DayError::Price(c) => write!(f, "contract {c} has a price that is none"),
            DayError::TooMuch => write!(f, "it would make more than a trillion dollars"),
            DayError::Want(c) => write!(
                f,
                "contract {c} is wanted without a price, or for more than a hundred times the account"
            ),
        }
    }
}

/// The codes this module writes into a book.
pub mod code {
    /// The account that stands for the venue.
    pub const VENUE: u16 = 70;
    /// A transfer: what a contract gained or lost in a day.
    pub const SETTLED: u16 = 71;
    /// A transfer: funding paid or received.
    pub const FUNDING: u16 = 72;
    /// A transfer: fee and slippage of a trade.
    pub const FEE: u16 = 73;
    /// A reservation: the margin of what is held overnight.
    pub const MARGIN: u16 = 74;
    /// The reservation given back.
    pub const FREED: u16 = 75;
}

const CELL: CellId = CellId(1);
const CASH: AccountId = AccountId(1);
const VENUE: AccountId = AccountId(2);
const FEES: AccountId = AccountId(3);
const OUTSIDE: AccountId = AccountId(4);

/// So much of a contract, bought or sold short, and what it was last
/// settled at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    units: i128,
    price: u64,
}

/// What `units` are worth at a price, in millionths of a dollar, rounded
/// down. Settling is always from one such value to the next, so what is
/// rounded away one day is not lost the day after.
fn worth(units: i128, price: u64) -> i128 {
    (units * i128::from(price)).div_euclid(1_000_000_000)
}

/// An account and the book it is kept in.
#[derive(Debug)]
pub struct Replay {
    terms: Terms,
    book: Book,
    log: Vec<Command>,
    ids: u128,
    held: BTreeMap<u32, Held>,
    margin: Option<TransferId>,
    last: u32,
    ruined: bool,
    fees: u128,
    funding: i128,
    unpaid: u128,
    traded: u128,
}

impl Replay {
    /// Opens the account.
    #[must_use]
    pub fn new(terms: Terms) -> Replay {
        let ledger = Ledger::currency(Currency::USD);
        let new = |id, code| Account::new(id, CELL, ledger, code);
        let accounts = vec![
            new(CASH, account::CASH).non_negative(),
            new(VENUE, code::VENUE),
            new(FEES, account::FEES),
            new(OUTSIDE, account::EXTERNAL),
        ];
        let mut replay = Replay {
            terms: Terms {
                purse: terms.purse.min(LARGEST),
                fee: terms.fee.min(MILLION),
                margin: terms.margin.min(MILLION),
                ..terms
            },
            book: Book::new(),
            log: Vec::new(),
            ids: 0,
            held: BTreeMap::new(),
            margin: None,
            last: 0,
            ruined: false,
            fees: 0,
            funding: 0,
            unpaid: 0,
            traded: 0,
        };
        replay.submit(Command::CreateAccounts { now: 1, accounts });
        replay
    }

    /// What the account is worth, in millionths of a dollar.
    #[must_use]
    pub fn equity(&self) -> u64 {
        let cash = self.book.account(CASH).map_or(0, Account::credit_balance);
        u64::try_from(cash).unwrap_or(if cash < 0 { 0 } else { u64::MAX })
    }

    /// Fees and slippage so far, in millionths of a dollar.
    #[must_use]
    pub fn fees(&self) -> u128 {
        self.fees
    }

    /// Funding so far: above zero it was received.
    #[must_use]
    pub fn funding(&self) -> i128 {
        self.funding
    }

    /// Losses, funding and fees the account had nothing left to pay with.
    /// They are in no booking: a venue that asks for them is owed this much.
    #[must_use]
    pub fn unpaid(&self) -> u128 {
        self.unpaid
    }

    /// The value of everything traded so far.
    #[must_use]
    pub fn traded(&self) -> u128 {
        self.traded
    }

    /// The book, for whoever wants to look.
    #[must_use]
    pub fn book(&self) -> &Book {
        &self.book
    }

    /// Every command the book was given, to be written to a journal.
    #[must_use]
    pub fn commands(&self) -> &[Command] {
        &self.log
    }

    /// Lives through a day: settles what is held at its prices, pays or
    /// receives funding, and at the close trades to what is wanted.
    ///
    /// What is held of a contract that did not trade that day is given up
    /// at its last price, for the fee: it has ended.
    ///
    /// # Errors
    ///
    /// If the day cannot have happened. The account is then as it was.
    pub fn day(&mut self, day: &Day) -> Result<Closed, DayError> {
        self.check(day)?;
        let before = if self.last == 0 {
            self.terms.purse
        } else {
            self.equity()
        };
        let mut closed = Closed {
            date: day.date,
            before,
            after: before,
            least: i128::from(before),
            ruined: false,
        };
        if self.ruined {
            self.last = day.date;
            return Ok(closed);
        }

        // What the day did, contract by contract, and at its worst.
        let mut moves: Vec<(u16, i128)> = Vec::new();
        let (mut least, mut largest) = (i128::from(before), 0_u128);
        let mut ended = 0_u128;
        let mut held = self.held.clone();
        held.retain(|contract, held| {
            let was = worth(held.units, held.price);
            let Some(p) = day.prices.get(contract) else {
                ended += was.unsigned_abs();
                return false;
            };
            let against = if held.units > 0 { p.low } else { p.high };
            let bad = worth(held.units, against);
            let funding = -(was * i128::from(p.funding)).div_euclid(1_000_000_000);
            least += bad - was + funding.min(0);
            largest += bad.unsigned_abs();
            moves.push((code::SETTLED, worth(held.units, p.close) - was));
            moves.push((code::FUNDING, funding));
            held.price = p.close;
            true
        });
        if largest > WIDEST
            || i128::from(before) + moves.iter().map(|(_, m)| m).sum::<i128>() > MOST
        {
            return Err(DayError::TooMuch);
        }
        self.start(day.date);
        self.held = held;
        closed.least = least;
        let need = i128::try_from(self.margin_of(largest)).unwrap_or(i128::MAX);
        let touched = self.terms.worst && least < need;
        if touched {
            // Closed at that moment, with what was left of it.
            moves = vec![(code::SETTLED, least - i128::from(before))];
            for (contract, h) in &mut self.held {
                let p = &day.prices[contract];
                h.price = if h.units > 0 { p.low } else { p.high };
            }
        }
        // Out with the old margin, in with the day. What was held has to
        // have its margin before anything is traded away.
        let mut left = self.settle(&moves, self.fee_of(ended));
        self.traded += ended;
        let mut lives = !touched && left > 0 && self.reserve();
        if let (Some(wants), true) = (&day.wants, lives) {
            let fee = self.trade(day, wants, left);
            left = self.settle(&[], fee);
            lives = left > 0 && self.reserve();
        }
        if !lives {
            self.close();
            closed.ruined = true;
        }
        closed.after = self.equity();
        Ok(closed)
    }

    /// The first day puts the purse into the account.
    fn start(&mut self, date: u32) {
        let first = self.last == 0;
        self.last = date;
        if first {
            let purse = self.transfer(OUTSIDE, CASH, u128::from(self.terms.purse));
            self.book_all(vec![purse]);
        }
    }

    /// Trades to what is wanted of an account worth so much, at the day's
    /// close, and returns the fee.
    fn trade(&mut self, day: &Day, wants: &BTreeMap<u32, i64>, equity: i128) -> u128 {
        let mut next = BTreeMap::new();
        for (contract, want) in wants.iter().filter(|(_, w)| **w != 0) {
            let price = day.prices[contract].close;
            // Millionths of a coin: dollars by price, towards nothing.
            let units = equity * i128::from(*want) * 1_000 / i128::from(price);
            if units != 0 {
                next.insert(*contract, Held { units, price });
            }
        }
        let mut fee = 0;
        for (contract, p) in &day.prices {
            let units = |all: &BTreeMap<u32, Held>| all.get(contract).map_or(0, |h| h.units);
            let change = units(&next) - units(&self.held);
            let value = worth(change, p.close).unsigned_abs();
            self.traded += value;
            fee += self.fee_of(value);
        }
        self.held = next;
        fee
    }

    fn check(&self, day: &Day) -> Result<(), DayError> {
        if day.date <= self.last {
            return Err(DayError::Backwards);
        }
        for (contract, p) in &day.prices {
            let fine = p.low > 0 && p.low <= p.close && p.close <= p.high && p.high <= DEAREST;
            // A thousandfold in a day is another coin under the same name.
            let same = (self.held.get(contract)).is_none_or(|h| p.high / 1_000 <= h.price);
            if !fine || !same || p.funding.unsigned_abs() > 1_000_000_000 {
                return Err(DayError::Price(*contract));
            }
        }
        for (contract, want) in day.wants.iter().flatten() {
            if want.unsigned_abs() > 100 * MILLION || !day.prices.contains_key(contract) {
                return Err(DayError::Want(*contract));
            }
        }
        Ok(())
    }

    fn fee_of(&self, value: u128) -> u128 {
        (value * u128::from(self.terms.fee)).div_ceil(u128::from(MILLION))
    }

    fn margin_of(&self, value: u128) -> u128 {
        (value * u128::from(self.terms.margin)).div_ceil(u128::from(MILLION))
    }

    /// Gives the margin back and books the day's gains, then its losses, then
    /// the fee, so that a loss a gain pays for is never refused. An account
    /// cannot lose more than it has; what is missing is counted as unpaid.
    /// Returns what is left, below zero if something was missing.
    fn settle(&mut self, moves: &[(u16, i128)], fee: u128) -> i128 {
        let mut chain: Vec<Transfer> = self.free().into_iter().collect();
        let mut left = i128::from(self.equity());
        for (code, gain) in moves.iter().filter(|(_, m)| *m > 0) {
            left += gain;
            self.funding += if *code == code::FUNDING { *gain } else { 0 };
            let t = self.transfer(VENUE, CASH, gain.unsigned_abs());
            chain.push(t.with_code(*code));
        }
        let mut missing = 0;
        let fee = (code::FEE, -i128::try_from(fee).unwrap_or(i128::MAX));
        for (code, loss) in moves.iter().chain([&fee]).filter(|(_, m)| *m < 0) {
            let paid = loss.abs().min(left);
            left -= paid;
            missing += loss.abs() - paid;
            self.funding -= if *code == code::FUNDING { paid } else { 0 };
            let to = if *code == code::FEE { FEES } else { VENUE };
            self.fees += if *code == code::FEE {
                paid.unsigned_abs()
            } else {
                0
            };
            if paid > 0 {
                let t = self.transfer(CASH, to, paid.unsigned_abs());
                chain.push(t.with_code(*code));
            }
        }
        self.unpaid += missing.unsigned_abs();
        self.book_all(chain);
        left - missing
    }

    /// Sells everything at the last price for what the fee leaves, and
    /// trades no more.
    fn close(&mut self) {
        let value = self.value();
        self.settle(&[], self.fee_of(value));
        self.traded += value;
        self.held.clear();
        self.ruined = true;
    }

    /// The value of everything held, long and short added.
    fn value(&self) -> u128 {
        let of = |h: &Held| worth(h.units, h.price).unsigned_abs();
        self.held.values().map(of).sum()
    }

    /// Asks the book to hold the margin. It is the book that says no.
    fn reserve(&mut self) -> bool {
        let need = self.margin_of(self.value());
        if need == 0 {
            return true;
        }
        let t = self
            .transfer(CASH, VENUE, need)
            .pending(0)
            .with_code(code::MARGIN);
        let id = t.id;
        let taken = self.submit(Command::CreateTransfers {
            now: self.book.clock() + 1,
            transfers: vec![t],
        });
        if taken {
            self.margin = Some(id);
        }
        taken
    }

    fn free(&mut self) -> Option<Transfer> {
        let held = self.margin.take()?;
        let flags = TransferFlags {
            void_pending: true,
            ..TransferFlags::default()
        };
        let t = self.transfer(CASH, VENUE, 0).with_code(code::FREED);
        Some(Transfer {
            pending_id: Some(held),
            flags,
            ..t
        })
    }

    fn transfer(&mut self, from: AccountId, to: AccountId, amount: u128) -> Transfer {
        self.ids += 1;
        let ledger = Ledger::currency(Currency::USD);
        Transfer::new(TransferId(self.ids), from, to, amount, ledger, self.last)
    }

    /// Books them as one: all or none.
    ///
    /// # Panics
    ///
    /// If the book refuses. Every chain here is one it has room for, and
    /// going on from a refusal would report money nobody has.
    fn book_all(&mut self, mut transfers: Vec<Transfer>) {
        let Some((_, rest)) = transfers.split_last_mut() else {
            return;
        };
        for t in rest {
            t.flags.linked = true;
        }
        let now = self.book.clock() + 1;
        assert!(
            self.submit(Command::CreateTransfers { now, transfers }),
            "the book refused a day it had room for"
        );
    }

    fn submit(&mut self, command: Command) -> bool {
        let reply = self.book.execute(&command);
        self.log.push(command);
        reply.transfer_errors.is_empty()
    }
}
