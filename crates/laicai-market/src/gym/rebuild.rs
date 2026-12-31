//! A recorded day out of what a venue publishes: how much waits at each
//! price, and which trades there were. This makes orders that would have
//! looked the same from outside:
//!
//! - more at a price is a new order for the difference;
//! - a trade is an order from the other side that takes it;
//! - less at a price without a trade is a cancel: of an order of exactly that
//!   size if there is one, and one cut in part goes to the back;
//! - an order across a new one's price was gone already, and is cancelled.
//!
//! Which order was cancelled is a [`Guess`], and it decides how long an agent
//! waits. [`measure`](super::measure) holds each against orders whose places
//! are known.

use core::fmt;
use std::collections::BTreeMap;

use super::day::{Act, Day, DayError, Listing, Moved};
use super::roll;
use crate::orders::Side;

const MAGIC: &[u8; 16] = b"laicai gym rows1";

/// What one row of a source says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    /// This much waits at this price, on this side; or on the side that
    /// has the price already, if the source did not say.
    Waits(Option<Side>),
    /// Somebody on this side came and traded this much, at this price.
    Traded(Side),
    /// This price was heard from outside the market.
    Heard,
}

/// One row of a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// When, in milliseconds since 1970.
    pub at: u64,
    /// What it says.
    pub says: Says,
    /// The price.
    pub price: u32,
    /// How much.
    pub quantity: u32,
}

/// One market's rows, in the sequence they came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// What the source calls the market, as a number.
    pub name: u64,
    /// When it opened, in milliseconds since 1970.
    pub opens: u64,
    /// When it closed.
    pub closes: u64,
    /// Its rows.
    pub rows: Vec<Row>,
}

/// Which order is taken to have gone, where a source says only that less
/// waits at a price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guess {
    /// The newest of exactly that size, or else the newest ones. An agent
    /// hardly ever trades here where it would not have, and often waits
    /// where it would have traded.
    Newest,
    /// One of exactly that size, by lot with this seed: the longer an order
    /// has waited, the less likely it is the one. If there is none, the
    /// newest, and what is then still missing is looked for again. About as many of an agent's orders trade as would have.
    Drawn(u64),
}

/// How much of a source fitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fitted {
    /// Rows read.
    pub rows: u64,
    /// Orders that came to wait.
    pub rests: u64,
    /// Orders that came and traded.
    pub takes: u64,
    /// Orders that went without trading.
    pub cancels: u64,
    /// How much the source says was traded.
    pub traded: u64,
    /// How much of that found nobody waiting.
    pub unmet: u64,
    /// How much of it met an order at a better price than the source's,
    /// because the source had not yet said that order was gone.
    pub better: u64,
    /// Rows of a price on no known side, which were left out.
    pub unplaced: u64,
    /// Orders cancelled because a newer one's price lay across them.
    pub across: u64,
    /// Prices heard from outside the market.
    pub heard: u64,
}

/// Why rows do not make a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowsError {
    /// Not a file of rows, or cut short.
    NotRows,
    /// The row at this place says something no row can.
    Row(usize),
    /// The rows of the market at this place go back in time, or it closes
    /// before it opens, or it lasts longer than a day's clock can count.
    Market(usize),
    /// The day they make is not one.
    Day(DayError),
}

impl fmt::Display for RowsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RowsError::NotRows => f.write_str("not a file of that kind, or cut short"),
            RowsError::Row(at) => write!(f, "row {at} says something no row can"),
            RowsError::Market(at) => write!(f, "the times of market {at} do not make sense"),
            RowsError::Day(e) => write!(f, "{e}"),
        }
    }
}

/// Reads a file of rows, little-endian: sixteen bytes of name, how many
/// markets, for each its name, opening and closing, and then rows of
/// twenty-four bytes: when, which market, price, quantity, and what it says
/// (0 a bid waits, 1 an offer waits, 2 one of them, 3 a buyer traded, 4 a
/// seller traded, 5 a price from outside the market, without a quantity).
pub fn read(bytes: &[u8]) -> Result<Vec<Source>, RowsError> {
    let not = RowsError::NotRows;
    let rest = bytes.strip_prefix(MAGIC).ok_or(not)?;
    let (markets, rest) = rest.split_first_chunk().ok_or(not)?;
    let markets = usize::try_from(u32::from_le_bytes(*markets)).map_err(|_| not)?;
    let table = markets.checked_mul(24).ok_or(not)?;
    let (table, rows) = rest.split_at_checked(table).ok_or(not)?;
    let big = |b: &[u8], at: usize| {
        let word = b.get(at..).and_then(|b| b.first_chunk());
        word.map(|w| u64::from_le_bytes(*w)).ok_or(not)
    };
    let small = |b: &[u8], at: usize| {
        let word = b.get(at..).and_then(|b| b.first_chunk());
        word.map(|w| u32::from_le_bytes(*w)).ok_or(not)
    };
    let mut sources = Vec::with_capacity(markets);
    for row in table.as_chunks::<24>().0 {
        sources.push(Source {
            name: big(row, 0)?,
            opens: big(row, 8)?,
            closes: big(row, 16)?,
            rows: Vec::new(),
        });
    }
    if rows.len() % 24 != 0 {
        return Err(not);
    }
    for (at, row) in rows.as_chunks::<24>().0.iter().enumerate() {
        let wrong = RowsError::Row(at);
        let market = usize::try_from(small(row, 8)?).map_err(|_| wrong)?;
        let says = match small(row, 20)? {
            0 => Says::Waits(Some(Side::Buy)),
            1 => Says::Waits(Some(Side::Sell)),
            2 => Says::Waits(None),
            3 => Says::Traded(Side::Buy),
            4 => Says::Traded(Side::Sell),
            5 => Says::Heard,
            _ => return Err(wrong),
        };
        sources.get_mut(market).ok_or(wrong)?.rows.push(Row {
            at: big(row, 0)?,
            says,
            price: small(row, 12)?,
            quantity: small(row, 16)?,
        });
    }
    Ok(sources)
}

/// Makes a day of what `sources` say, and says how well they fitted.
/// Prices outside zero to `cap` are left out as unplaced.
pub fn rebuild(
    cap: u32,
    tick: u32,
    sources: &[Source],
    guess: Guess,
) -> Result<(Day, Fitted), RowsError> {
    let mut fitted = Fitted::default();
    let mut listings = Vec::with_capacity(sources.len());
    for (at, source) in sources.iter().enumerate() {
        let wrong = RowsError::Market(at);
        let base = source.rows.first().map_or(source.opens, |r| r.at);
        let base = base.min(source.opens);
        let since = |at: u64| {
            let after = at.checked_sub(base);
            after.and_then(|n| u32::try_from(n).ok()).ok_or(wrong)
        };
        let mut market = Rebuilt::new(guess);
        for row in &source.rows {
            market.at = since(row.at)?;
            market.row(row, cap, &mut fitted);
        }
        if !market.acts.is_sorted_by_key(|m| m.at) || source.opens > source.closes {
            return Err(wrong);
        }
        listings.push(Listing {
            name: source.name,
            base,
            opens: since(source.opens)?,
            closes: since(source.closes)?,
            slots: market.slots,
            acts: market.acts,
        });
    }
    let day = Day::new(cap, tick, listings).map_err(RowsError::Day)?;
    Ok((day, fitted))
}

/// An order waiting in a market being put back together.
pub(super) struct Waits {
    slot: u32,
    pub(super) quantity: u32,
    /// Which act brought it.
    pub(super) came: usize,
}

/// The orders waiting at one price, oldest first.
type Queue = Vec<Waits>;

/// A market being put back together.
pub(super) struct Rebuilt {
    guess: Guess,
    pub(super) at: u32,
    bids: BTreeMap<u32, Queue>,
    asks: BTreeMap<u32, Queue>,
    slots: u32,
    free: Vec<u32>,
    pub(super) acts: Vec<Moved>,
}

impl Rebuilt {
    pub(super) fn new(guess: Guess) -> Rebuilt {
        Rebuilt {
            guess,
            at: 0,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            slots: 0,
            free: Vec::new(),
            acts: Vec::new(),
        }
    }

    pub(super) fn row(&mut self, row: &Row, cap: u32, fitted: &mut Fitted) {
        fitted.rows += 1;
        if row.says == Says::Heard && row.price > 0 {
            fitted.heard += 1;
            self.push(Act::Heard { price: row.price });
            return;
        }
        if row.price == 0 || row.price >= cap {
            fitted.unplaced += 1;
            return;
        }
        match row.says {
            Says::Traded(side) => {
                fitted.traded += u64::from(row.quantity);
                let (met, better) = self.take(side, row.price, row.quantity);
                fitted.better += u64::from(better);
                fitted.takes += u64::from(met > 0);
                fitted.unmet += u64::from(row.quantity - met);
            }
            Says::Heard => fitted.unplaced += 1,
            Says::Waits(side) => {
                let has = |s: Side| self.side(s).contains_key(&row.price);
                let side = side
                    .or_else(|| has(Side::Buy).then_some(Side::Buy))
                    .or_else(|| has(Side::Sell).then_some(Side::Sell));
                let Some(side) = side else {
                    fitted.unplaced += 1;
                    return;
                };
                // A price that has changed sides: whoever waited on the
                // old one has gone.
                if self.side(side.opposite()).contains_key(&row.price) {
                    self.set(side.opposite(), row.price, 0, fitted);
                }
                self.set(side, row.price, row.quantity, fitted);
            }
        }
    }

    pub(super) fn side(&self, side: Side) -> &BTreeMap<u32, Queue> {
        match side {
            Side::Buy => &self.bids,
            Side::Sell => &self.asks,
        }
    }

    fn side_mut(&mut self, side: Side) -> &mut BTreeMap<u32, Queue> {
        match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        }
    }

    fn push(&mut self, act: Act) {
        self.acts.push(Moved { at: self.at, act });
    }

    fn gone(&mut self, slot: u32) {
        self.free.push(slot);
        self.push(Act::Gone { slot });
    }

    /// The best price on `side` that an order from the other side at
    /// `price` would meet.
    fn meets(&self, side: Side, price: u32) -> Option<u32> {
        match side {
            Side::Buy => self.bids.range(price..).next_back().map(|(p, _)| *p),
            Side::Sell => self.asks.range(..=price).next().map(|(p, _)| *p),
        }
    }

    /// Trades up to `quantity` with whoever waits across from `side`, and
    /// says how much there was, and how much of it at a better price.
    fn take(&mut self, side: Side, price: u32, quantity: u32) -> (u32, u32) {
        let (other, mut left, mut better) = (side.opposite(), quantity, 0);
        let mut emptied = Vec::new();
        while left > 0 {
            let Some(best) = self.meets(other, price) else {
                break;
            };
            let Some(queue) = self.side_mut(other).get_mut(&best) else {
                break;
            };
            let (mut done, before) = (0, left);
            for order in queue.iter_mut() {
                let traded = left.min(order.quantity);
                (left, order.quantity) = (left - traded, order.quantity - traded);
                if order.quantity > 0 {
                    break;
                }
                emptied.push(order.slot);
                done += 1;
            }
            queue.drain(..done);
            better += if best == price { 0 } else { before - left };
            if queue.is_empty() {
                self.side_mut(other).remove(&best);
            }
        }
        let met = quantity - left;
        if met > 0 {
            self.push(Act::Take {
                side,
                price,
                quantity: met,
            });
        }
        // In a game an agent may have been met first, and one of these
        // still be there. The record says it had gone by now, so it goes.
        for slot in emptied {
            self.gone(slot);
        }
        (met, better)
    }

    /// Makes what waits at `price` on `side` come to `target`.
    fn set(&mut self, side: Side, price: u32, target: u32, fitted: &mut Fitted) {
        let queue = self.side(side).get(&price);
        let now: u32 = queue.map_or(0, |q| {
            q.iter().map(|o| o.quantity).fold(0, u32::saturating_add)
        });
        if target > now {
            while let Some(across) = self.meets(side.opposite(), price) {
                let orders = self.side_mut(side.opposite()).remove(&across);
                for order in orders.unwrap_or_default() {
                    (fitted.across, fitted.cancels) = (fitted.across + 1, fitted.cancels + 1);
                    self.gone(order.slot);
                }
            }
            self.rest(side, price, target - now, fitted);
        } else if target < now {
            let mut less = now - target;
            let mut queue = self.side_mut(side).remove(&price).unwrap_or_default();
            let mut again = 0;
            while less > 0 && !queue.is_empty() {
                let order = queue.remove(self.went(&queue, less, less == now - target));
                self.gone(order.slot);
                fitted.cancels += 1;
                again = order.quantity.saturating_sub(less);
                less = less.saturating_sub(order.quantity);
            }
            if !queue.is_empty() {
                self.side_mut(side).insert(price, queue);
            }
            if again > 0 {
                self.rest(side, price, again, fitted);
            }
        }
    }

    /// Which of the orders in `queue` went, of which there is at least one,
    /// if `less` waits there than before. `first` says whether none has been
    /// found yet.
    fn went(&mut self, queue: &[Waits], less: u32, first: bool) -> usize {
        let newest = queue.len() - 1;
        let same = queue.iter().rposition(|o| o.quantity == less);
        let Guess::Drawn(dice) = &mut self.guess else {
            return same.filter(|_| first).unwrap_or(newest);
        };
        // An order twice as old, a tenth of a second added to both, is a
        // quarter as likely. Measured, not derived: docs/benchmarks/gym.md.
        let (now, acts) = (self.at, &self.acts);
        let lots = |order: &Waits| {
            let came = acts.get(order.came).map_or(now, |m| m.at);
            let age = u64::from(now.saturating_sub(came)) + 100;
            if order.quantity == less {
                ((1 << 62) / age.saturating_mul(age)).max(1)
            } else {
                0
            }
        };
        let all: u128 = queue.iter().map(|o| u128::from(lots(o))).sum();
        if all == 0 {
            return newest;
        }
        let [high, low] = [roll(dice), roll(dice)].map(u128::from);
        let mut drawn = (high << 64 | low) % all;
        let found = queue.iter().position(|order| {
            let lots = u128::from(lots(order));
            let here = drawn < lots;
            drawn = drawn.saturating_sub(lots);
            here
        });
        found.unwrap_or(newest)
    }

    fn rest(&mut self, side: Side, price: u32, quantity: u32, fitted: &mut Fitted) {
        let slot = self.free.pop().unwrap_or_else(|| {
            self.slots += 1;
            self.slots - 1
        });
        fitted.rests += 1;
        let came = self.acts.len();
        let queue = self.side_mut(side).entry(price).or_default();
        queue.push(Waits {
            slot,
            quantity,
            came,
        });
        self.push(Act::Rest {
            slot,
            side,
            price,
            quantity,
        });
    }
}
