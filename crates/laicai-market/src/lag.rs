//! Whether a slow market can be caught: a recorded day of two feeds, and
//! orders sent into it that were never sent.
//!
//! One market follows another. When the first moves, the quotes of the
//! second are wrong until somebody withdraws them, and whoever is faster
//! takes them. Whether *you* are faster is not a matter of a median. An
//! order arrives when it arrives, and either the price it was sent for is
//! still there or it is not. This module sends the order at the moment a
//! machine could have known, meets it with the book as it stood when the
//! order would have been matched, and keeps the money in a [`Book`].
//!
//! * [`Tape`] is a day: what the machine heard, on one clock.
//! * [`Rules`] say what counts as a move and what is sent.
//! * [`run`] sends an order for each move and says what became of it.
//! * [`Days`] asks whether the days, taken together, could be luck.
//!
//! **A match is a promise and settlement is a booking.** Some venues match
//! at once and settle on a chain a little later, and a match can still come
//! back. So an order's money is reserved when it is sent, stays reserved
//! while its match waits to settle, and is only then paid. A match that
//! comes back frees it, and no balance has moved.
//!
//! Prices are thousandths of what a winning share pays, sizes hundredths of
//! a share, and money hundred-thousandths of a dollar, which is what a
//! thousandth times a hundredth comes to. A result a share is in
//! hundred-millionths of a dollar, so that nothing in it is rounded.

use core::fmt;

use laicai_book::{Account, Book, Command, Ledger, Transfer, TransferFlags, code as account};
use laicai_core::{AccountId, CellId, Currency, TransferId};

/// A whole share's worth, in thousandths.
pub const WHOLE: u16 = 1_000;

/// Something the machine heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The leading market's best bid and ask, in any unit.
    Lead {
        /// When it arrived.
        at: u64,
        /// The best bid.
        bid: u64,
        /// The best ask.
        ask: u64,
    },
    /// The following market's best bid and ask for its UP share.
    Quote {
        /// When it arrived.
        at: u64,
        /// The quote.
        quote: Quote,
    },
    /// How a round ended: whether UP paid.
    End {
        /// The round.
        round: u64,
        /// Whether UP was worth a dollar, and not nothing.
        up: bool,
    },
}

/// The best prices of the following market at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// When it was so at the venue, on the machine's clock.
    pub was: u64,
    /// Best bid, in thousandths; 0 is nobody.
    pub bid: u16,
    /// Best ask, in thousandths; 1000 is nobody.
    pub ask: u16,
    /// What waits at the bid, in hundredths of a share.
    pub bids: u64,
    /// What waits at the ask.
    pub asks: u64,
}

/// Which way the leading market went, and so which share is bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Up: buy UP at its ask.
    Up,
    /// Down: buy DOWN, whose ask is a dollar less UP's bid.
    Down,
}

impl Quote {
    /// What a share of `way` costs, and how much of it is offered.
    #[must_use]
    pub fn offer(&self, way: Way) -> (u16, u64) {
        match way {
            Way::Up => (self.ask, self.asks),
            Way::Down => (WHOLE.saturating_sub(self.bid), self.bids),
        }
    }

    /// Twice the middle price of a share of `way`.
    fn middle(&self, way: Way) -> u64 {
        let up = u64::from(self.bid) + u64::from(self.ask);
        match way {
            Way::Up => up,
            Way::Down => (2 * u64::from(WHOLE)).saturating_sub(up),
        }
    }
}

/// What counts as a move, and what is sent when there is one. Times are
/// milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The least move, in basis points.
    pub move_bp: u64,
    /// Over how long the move is measured.
    pub over: u64,
    /// How long after one move another is not looked for.
    pub rest: u64,
    /// How long a round lasts; round `n` begins at `n` times this.
    pub round: u64,
    /// How old the last quote heard may be. A feed that went silent is not
    /// a price.
    pub fresh: u64,
    /// The least time left in the round.
    pub left: u64,
    /// The least and the most the wanted share may cost when sent for.
    pub price: (u16, u16),
    /// The most shares an order is for, in hundredths.
    pub most: u64,
    /// The taker's fee in millionths, of price times what is left to a
    /// dollar.
    pub fee: u64,
    /// When, after the match, the middle of the quotes is read.
    pub later: u64,
    /// Of a million matches that would have won, how many come back
    /// unsettled. Whoever takes a match back does it when it loses them
    /// money, so the ones that lose us money all settle.
    pub reverts: u64,
}

impl Default for Rules {
    /// The test in `scripts/lag/PROTOCOL.md`.
    fn default() -> Rules {
        Rules {
            move_bp: 5,
            over: 1_000,
            rest: 5_000,
            round: 300_000,
            fresh: 5_000,
            left: 60_000,
            price: (100, 900),
            most: 10_000,
            fee: 70_000,
            later: 30_000,
            reverts: 0,
        }
    }
}

impl Rules {
    /// The fee for a share at `price`, in hundred-millionths of a dollar.
    /// Exact for a fee of whole hundredths.
    fn fee_each(&self, price: u16) -> u64 {
        let p = u64::from(price.min(WHOLE));
        self.fee * p * (u64::from(WHOLE) - p) / 10_000
    }

    /// What `size` shares at `price` cost with the fee, in
    /// hundred-thousandths of a dollar. The fee is rounded to the nearest,
    /// as the venue rounds it. A lower price never costs more.
    #[must_use]
    pub fn cost(&self, price: u16, size: u64) -> u128 {
        let p = u128::from(price.min(WHOLE));
        let size = u128::from(size);
        let fee = u128::from(self.fee) * p * (u128::from(WHOLE) - p) * size;
        p * size + (fee + 500_000_000) / 1_000_000_000
    }
}

/// What is wrong with a tape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeError {
    /// This line arrived before the last one of its market.
    Backwards(usize),
    /// This line has a price that is none.
    Price(usize),
    /// This line ends a round a second time, and otherwise.
    Ended(usize),
    /// This quote was heard before it was so.
    Early(usize),
}

impl fmt::Display for TapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapeError::Backwards(at) => {
                write!(f, "event {at} arrived before the last one of its market")
            }
            TapeError::Price(at) => write!(f, "event {at} has a price that is none"),
            TapeError::Early(at) => write!(f, "event {at} was heard before it was so"),
            TapeError::Ended(at) => write!(f, "event {at} ends a round again, the other way"),
        }
    }
}

/// A day as one machine heard it.
#[derive(Clone, Debug, Default)]
pub struct Tape {
    /// Arrival, and twice the middle price.
    lead: Vec<(u64, u64)>,
    /// Quotes as they arrived.
    heard: Vec<(u64, Quote)>,
    /// The same by when they were so at the venue.
    was: Vec<Quote>,
    ends: std::collections::BTreeMap<u64, bool>,
}

impl Tape {
    /// Takes a day, each market in the sequence it arrived. The two may be
    /// mixed or one after the other.
    pub fn new(events: impl IntoIterator<Item = Heard>) -> Result<Tape, TapeError> {
        let mut tape = Tape::default();
        let (mut led, mut followed) = (0, 0);
        for (n, event) in events.into_iter().enumerate() {
            match event {
                Heard::Lead { at, bid, ask } => {
                    if at < led {
                        return Err(TapeError::Backwards(n));
                    }
                    if bid == 0 || ask < bid || ask > u64::MAX >> 20 {
                        return Err(TapeError::Price(n));
                    }
                    led = at;
                    tape.lead.push((at, bid + ask));
                }
                Heard::Quote { at, quote } => {
                    if at < followed {
                        return Err(TapeError::Backwards(n));
                    }
                    if quote.bid > WHOLE
                        || quote.ask > WHOLE
                        || quote.bids.max(quote.asks) > 1 << 48
                    {
                        return Err(TapeError::Price(n));
                    }
                    if quote.was > at {
                        return Err(TapeError::Early(n));
                    }
                    followed = at;
                    tape.heard.push((at, quote));
                }
                Heard::End { round, up } => {
                    if *tape.ends.entry(round).or_insert(up) != up {
                        return Err(TapeError::Ended(n));
                    }
                }
            }
        }
        tape.was = tape.heard.iter().map(|(_, q)| *q).collect();
        // Stable: of two in one millisecond the later to arrive is later.
        tape.was.sort_by_key(|q| q.was);
        Ok(tape)
    }

    /// The moves: when each reached the machine and which way it went.
    #[must_use]
    pub fn moves(&self, rules: &Rules) -> Vec<(u64, Way)> {
        let lead = &self.lead;
        let mut found: Vec<(u64, Way)> = Vec::new();
        let mut from = 0;
        for &(at, middle) in lead {
            // The price as it stood `over` ago: the last not after it.
            while lead[from].0 + rules.over < at {
                from += 1;
            }
            let then = if from == 0 || lead[from].0 + rules.over == at {
                from
            } else {
                from - 1
            };
            let (when, before) = lead[then];
            let rested = found.last().is_none_or(|(t, _)| at - t >= rules.rest);
            let far = middle.abs_diff(before) * 10_000 >= rules.move_bp * before;
            // A feed that was silent for seconds says nothing of a move.
            if far && rested && at - when < rules.over + 5_000 {
                found.push((at, if middle > before { Way::Up } else { Way::Down }));
            }
        }
        found
    }

    /// The last quote the machine had heard at `at`, and when it heard it.
    fn known(&self, at: u64) -> Option<&(u64, Quote)> {
        let n = self.heard.partition_point(|(heard, _)| *heard <= at);
        self.heard[..n].last()
    }

    /// The quote that stood at the venue at `at`, whoever had heard of it.
    fn stood(&self, at: u64) -> Option<&Quote> {
        let n = self.was.partition_point(|q| q.was <= at);
        self.was[..n].last()
    }

    /// How long the quotes took to answer each move: until the bid of the
    /// share the move favours had gone a hundredth of a dollar its way, if
    /// it did within `most`.
    #[must_use]
    pub fn answers(&self, rules: &Rules, most: u64) -> Vec<Option<u64>> {
        let mut all = Vec::new();
        for (at, way) in self.moves(rules) {
            let n = self.was.partition_point(|q| q.was <= at);
            let Some(first) = self.was[..n]
                .last()
                .filter(|q| q.was / rules.round == at / rules.round)
            else {
                continue;
            };
            let answer =
                self.was[n..]
                    .iter()
                    .take_while(|q| q.was < at + most)
                    .find(|q| match way {
                        Way::Up => q.bid >= first.bid + 10,
                        Way::Down => q.bid + 10 <= first.bid,
                    });
            all.push(answer.map(|q| q.was - at));
        }
        all
    }
}

/// What became of one order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// When it was sent.
    pub at: u64,
    /// The share it was for.
    pub way: Way,
    /// The most it would pay: the price the machine saw.
    pub limit: u16,
    /// What it paid and for how much, if the price was still there.
    pub got: Option<(u16, u64)>,
    /// Whether the match came back unsettled.
    pub back: bool,
    /// What a share had made by the middle of the quotes later, in
    /// hundred-millionths of a dollar. Zero if nothing was bought.
    pub middle: Option<i64>,
    /// What a share had made when the round ended, in the same.
    pub end: Option<i64>,
}

/// A day's orders and the money in the book after them.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// Every order, in sequence.
    pub sent: Vec<Sent>,
    /// What the account gained or lost, in hundred-thousandths of a dollar.
    pub made: i128,
    /// The book, for whoever wants to look.
    pub book: Book,
}

const CELL: CellId = CellId(1);
const CASH: AccountId = AccountId(1);
const VENUE: AccountId = AccountId(2);
const FEES: AccountId = AccountId(3);
const OUTSIDE: AccountId = AccountId(4);
/// What the account starts with: ten million dollars. A day that loses all
/// of it ends there ([`Broke`]).
const PURSE: u128 = 1_000_000_000_000;

/// The codes this module writes into a book.
pub mod code {
    /// The account that stands for the venue.
    pub const VENUE: u16 = 60;
    /// A reservation: an order that was sent and may be matched.
    pub const SENT: u16 = 61;
    /// A reservation: a match that has not settled yet.
    pub const MATCHED: u16 = 62;
    /// A transfer: what a match cost once it settled, without the fee.
    pub const SETTLED: u16 = 63;
    /// A transfer: the fee of a match that settled.
    pub const FEE: u16 = 64;
    /// A reservation given up: nothing was there, or the match came back.
    pub const RELEASED: u16 = 65;
    /// A transfer: what the shares of a round paid.
    pub const PAID: u16 = 66;
}

/// The account had lost what it began with, and could not pay for the order
/// it would have sent at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broke(pub u64);

impl fmt::Display for Broke {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.0;
        write!(f, "at {at} the ten million dollars it began with were lost")
    }
}

/// A book with one account that trades, and the venue across from it.
struct Desk {
    book: Book,
    ids: u128,
    day: u32,
}

impl Desk {
    fn open(day: u32) -> Desk {
        let ledger = Ledger::currency(Currency::USD);
        let new = |id, code| Account::new(id, CELL, ledger, code);
        let accounts = vec![
            new(CASH, account::CASH).non_negative(),
            new(VENUE, code::VENUE),
            new(FEES, account::FEES),
            new(OUTSIDE, account::EXTERNAL),
        ];
        let mut book = Book::new();
        book.execute(&Command::CreateAccounts { now: 1, accounts });
        let mut desk = Desk { book, ids: 0, day };
        let purse = desk.transfer(OUTSIDE, CASH, PURSE);
        desk.book_all(vec![purse]);
        desk
    }

    fn transfer(&mut self, from: AccountId, to: AccountId, amount: u128) -> Transfer {
        self.ids += 1;
        let ledger = Ledger::currency(Currency::USD);
        Transfer::new(TransferId(self.ids), from, to, amount, ledger, self.day)
    }

    /// Books them as one: all or none.
    ///
    /// # Panics
    ///
    /// If the book refuses. Every chain here is one the book has room for,
    /// and going on from a refusal would report money nobody has.
    fn book_all(&mut self, mut transfers: Vec<Transfer>) {
        if let Some((_, rest)) = transfers.split_last_mut() {
            for t in rest {
                t.flags.linked = true;
            }
        }
        let now = self.book.clock() + 1;
        let reply = self
            .book
            .execute(&Command::CreateTransfers { now, transfers });
        assert!(
            reply.transfer_errors.is_empty(),
            "the book refused: {reply:?}"
        );
    }

    /// Holds the most an order can cost.
    fn send(&mut self, most: u128) -> TransferId {
        let t = self
            .transfer(CASH, VENUE, most)
            .pending(0)
            .with_code(code::SENT);
        let id = t.id;
        self.book_all(vec![t]);
        id
    }

    /// Ends a reservation without paying.
    fn release(&mut self, held: TransferId) -> Transfer {
        let flags = TransferFlags {
            void_pending: true,
            ..TransferFlags::default()
        };
        let t = self.transfer(CASH, VENUE, 0).with_code(code::RELEASED);
        Transfer {
            pending_id: Some(held),
            flags,
            ..t
        }
    }

    /// Holds what the match costs in place of the most it could have.
    fn matched(&mut self, sent: TransferId, cost: u128) -> TransferId {
        let free = self.release(sent);
        let held = self
            .transfer(CASH, VENUE, cost)
            .pending(0)
            .with_code(code::MATCHED);
        let id = held.id;
        self.book_all(vec![free, held]);
        id
    }

    /// Pays for a match that settled, the fee of it to where fees go.
    fn settle(&mut self, matched: TransferId, fee: u128) {
        let flags = TransferFlags {
            post_pending: true,
            ..TransferFlags::default()
        };
        let t = self.transfer(CASH, VENUE, 0).with_code(code::SETTLED);
        let mut chain = vec![Transfer {
            pending_id: Some(matched),
            flags,
            ..t
        }];
        if fee > 0 {
            chain.push(self.transfer(VENUE, FEES, fee).with_code(code::FEE));
        }
        self.book_all(chain);
    }

    fn made(&self) -> i128 {
        let cash = self.book.account(CASH).map_or(0, Account::credit_balance);
        cash - PURSE.cast_signed()
    }
}

/// Sends an order for each move of the day, matched `after` milliseconds
/// after the move reached the machine, and `shift` milliseconds later than
/// it should have been: with a shift it is the same trade without the
/// reason for it, and what it makes is what luck makes.
///
/// `day` is the date of the bookings, `yyyymmdd`. What an order is sent for
/// depends on nothing that arrived after it was sent. `owed` carries the
/// matches that are due to come back from one day to the next, so that a
/// few in a million are still some over many days; begin with zero.
///
/// # Errors
///
/// If the account can no longer pay for an order.
pub fn run(
    tape: &Tape,
    rules: &Rules,
    after: u64,
    shift: u64,
    day: u32,
    owed: &mut u64,
) -> Result<Outcome, Broke> {
    let mut desk = Desk::open(day);
    let mut sent = Vec::new();
    for (moved, way) in tape.moves(rules) {
        let at = moved + shift;
        let round = at / rules.round;
        let Some((_, seen)) = (tape.known(at))
            .filter(|(heard, q)| q.was / rules.round == round && at - heard <= rules.fresh)
        else {
            continue;
        };
        // For what was shown, and no more.
        let (limit, shown) = seen.offer(way);
        let most = shown.min(rules.most);
        let left = (round + 1) * rules.round - at;
        if left < rules.left || limit < rules.price.0 || limit > rules.price.1 || most == 0 {
            continue;
        }
        let reserve = rules.cost(limit, most);
        if desk.made() + PURSE.cast_signed() < reserve.cast_signed() {
            return Err(Broke(at));
        }
        let held = desk.send(reserve);
        let then = |t: u64| tape.stood(t).filter(|q| q.was / rules.round == round);
        let got = then(at + after).and_then(|q| {
            let (price, size) = q.offer(way);
            let there = price > 0 && price <= limit && size > 0;
            there.then_some((price, size.min(most)))
        });
        let won = tape.ends.get(&round).map(|up| *up == (way == Way::Up));
        let mut order = Sent {
            at,
            way,
            limit,
            got,
            back: false,
            middle: Some(0),
            end: Some(0),
        };
        if let Some((price, size)) = got {
            let paid = u64::from(price) * 100_000 + rules.fee_each(price);
            let less = |worth: u64| i64::try_from(worth).ok()?.checked_sub_unsigned(paid);
            order.middle = then(at + rules.later).and_then(|q| less(q.middle(way) * 50_000));
            order.end = won.and_then(|won| less(if won { 100_000_000 } else { 0 }));
            let cost = rules.cost(price, size);
            let matched = desk.matched(held, cost);
            if won == Some(true) {
                *owed += rules.reverts;
                order.back = *owed >= 1_000_000;
                *owed -= if order.back { 1_000_000 } else { 0 };
            }
            // A round nobody saw the end of is given back too: it is
            // neither won nor lost, and says so in `end`.
            if order.back || won.is_none() {
                let free = desk.release(matched);
                desk.book_all(vec![free]);
            } else {
                let fee = cost - u128::from(price) * u128::from(size);
                desk.settle(matched, fee);
                if won == Some(true) {
                    let worth = u128::from(WHOLE) * u128::from(size);
                    let pays = desk.transfer(VENUE, CASH, worth).with_code(code::PAID);
                    desk.book_all(vec![pays]);
                }
            }
            if order.back {
                (order.middle, order.end) = (Some(0), Some(0));
            }
        } else {
            let free = desk.release(held);
            desk.book_all(vec![free]);
        }
        sent.push(order);
    }
    Ok(Outcome {
        sent,
        made: desk.made(),
        book: desk.book,
    })
}

/// Days of a result, each a sum and how many orders it is of.
///
/// Orders of one day share its weather, so the day is the unit: a thousand
/// orders on three days are three observations and not a thousand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Days(Vec<(i128, u64)>);

/// How many ways of flipping days are drawn when there are too many to try.
const DRAWS: u64 = 100_000;

impl Days {
    /// Adds a day.
    pub fn add(&mut self, results: impl IntoIterator<Item = i64>) {
        let (sum, n) = results
            .into_iter()
            .fold((0, 0), |(sum, n), r| (sum + i128::from(r), n + 1));
        if n > 0 {
            self.0.push((sum, n));
        }
    }

    /// How many days, and how many of them were above zero.
    #[must_use]
    pub fn days(&self) -> (usize, usize) {
        (
            self.0.len(),
            self.0.iter().filter(|(sum, _)| *sum > 0).count(),
        )
    }

    /// The sum of all, and how many orders it is of.
    #[must_use]
    pub fn total(&self) -> (i128, u64) {
        self.0
            .iter()
            .fold((0, 0), |(s, n), (sum, of)| (s + sum, n + of))
    }

    /// How often days as good as these come of luck: if a day were as
    /// likely to have gone the other way, the share of all such ways whose
    /// total is no less than this one, as so many of so many. Every way is
    /// tried up to sixteen days. Beyond that a hundred thousand are drawn,
    /// always the same ones, and the way it did go is counted among them.
    #[must_use]
    pub fn luck(&self) -> (u64, u64) {
        let sums: Vec<i128> = self.0.iter().map(|(sum, _)| *sum).collect();
        let total: i128 = sums.iter().sum();
        let as_good = |kept: &mut dyn FnMut(usize) -> bool| {
            let turn = |(day, sum): (usize, &i128)| if kept(day) { *sum } else { -sum };
            sums.iter().enumerate().map(turn).sum::<i128>() >= total
        };
        if sums.len() <= 16 {
            let all = 1_u64 << sums.len();
            let found = (0..all).filter(|way| as_good(&mut |day| way >> day & 1 == 1));
            return (count(found), all);
        }
        let mut state = 0x6c61_6963_6169_u64;
        let mut next = || {
            // SplitMix64: a step of a counter, stirred.
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) >> 63 == 1
        };
        let found = (0..DRAWS).filter(|_| as_good(&mut |_| next()));
        (count(found) + 1, DRAWS + 1)
    }
}

fn count<T>(all: impl Iterator<Item = T>) -> u64 {
    all.fold(0, |n, _| n + 1)
}
