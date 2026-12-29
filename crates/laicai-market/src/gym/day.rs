//! A recorded day: the orders of each market, in sequence.
//!
//! In memory and in its file a day is the same: a table of markets and one
//! run of sixteen-byte acts. The file ends in a digest of all of it, and a
//! day is named by that digest: two people who trained on the same digest
//! trained on the same orders.

use core::fmt;
use std::sync::OnceLock;

use laicai_core::Digest;
use laicai_core::digest::Domain;

use super::game::PLENTY;
use crate::orders::{Kind, Order, Orders, Side};

const MAGIC: &[u8; 16] = b"laicai gym day 1";
const LISTING: usize = 48;
const ACT: usize = 16;
/// How far apart, at the least, the points are from which a game can start without
/// playing the market from its beginning.
const APART: u32 = 60_000;

/// Who the recorded orders belong to. They are three parties and not one,
/// because nobody trades with themselves: those who wait to buy, those who
/// wait to sell, and those who take.
pub const BUYERS: u64 = 1;
/// See [`BUYERS`].
pub const SELLERS: u64 = 2;
/// See [`BUYERS`].
pub const TAKERS: u64 = 3;

/// Something that happened in a recorded market.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// An order came to wait. `slot` is its name until it is gone.
    Rest {
        /// Its name.
        slot: u32,
        /// Buying or selling.
        side: Side,
        /// Its price, in the day's price units.
        price: u32,
        /// How much, in the day's size units.
        quantity: u32,
    },
    /// An order came, traded with what it met, and left.
    Take {
        /// Buying or selling.
        side: Side,
        /// The worst price it accepted.
        price: u32,
        /// How much.
        quantity: u32,
    },
    /// The order named `slot` is not there any more: cancelled, or traded
    /// away by the takes before this.
    Gone {
        /// Its name.
        slot: u32,
    },
    /// A price was heard from outside the market, another venue's say, in
    /// whatever units the source has. It moves no order.
    Heard {
        /// The price.
        price: u32,
    },
}

/// The outside price, as far as a market has heard it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    /// The last price heard, or zero.
    pub last: u32,
    /// The last one heard before the market opened; if none was, the first
    /// after.
    pub open: u32,
}

impl Heard {
    pub(super) const fn hear(&mut self, at: u32, opens: u32, price: u32) {
        if at < opens || self.open == 0 {
            self.open = price;
        }
        self.last = price;
    }
}

/// An act and when it happened, in milliseconds after its market's first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// When.
    pub at: u32,
    /// What.
    pub act: Act,
}

/// One market of a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// What the source calls it, as a number.
    pub name: u64,
    /// When its first act happened, in milliseconds since 1970.
    pub base: u64,
    /// When it opened, in milliseconds after `base`.
    pub opens: u32,
    /// When it closed, in milliseconds after `base`.
    pub closes: u32,
    /// How many names its orders use: every slot is below this.
    pub slots: u32,
    /// What happened, earliest first.
    pub acts: Vec<Moved>,
}

/// A recorded day.
#[derive(Debug)]
pub struct Day {
    cap: u32,
    tick: u32,
    listings: Vec<Listing>,
    digest: Digest,
    points: Vec<OnceLock<Vec<Tape>>>,
}

/// Why bytes are not a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayError {
    /// They do not begin as a day does, or are not as long as they say.
    NotADay,
    /// Their digest is not the digest they end with.
    Damaged,
    /// The market at this place in the table is not one: it has more
    /// slots than acts, or its acts go back in time, name a price or a slot
    /// there cannot be, ask for nothing, or for more than there is.
    Listing(usize),
}

impl fmt::Display for DayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DayError::NotADay => f.write_str("not a recorded day, or cut short"),
            DayError::Damaged => f.write_str("the day's digest does not fit its contents"),
            DayError::Listing(at) => write!(f, "market {at} of the day does not make sense"),
        }
    }
}

impl Moved {
    fn write(self, out: &mut Vec<u8>) {
        let (kind, slot, price, quantity) = match self.act {
            Act::Rest {
                slot,
                side,
                price,
                quantity,
            } => (u32::from(side == Side::Sell), slot, price, quantity),
            Act::Take {
                side,
                price,
                quantity,
            } => (2 + u32::from(side == Side::Sell), 0, price, quantity),
            Act::Gone { slot } => (4, slot, 0, 0),
            Act::Heard { price } => (5, 0, price, 0),
        };
        for word in [self.at, kind << 29 | slot, price, quantity] {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }

    fn read(bytes: &[u8; ACT]) -> Option<Moved> {
        let word = |i: usize| Some(u32::from_le_bytes(*bytes.get(4 * i..)?.first_chunk()?));
        let (at, head, price, quantity) = (word(0)?, word(1)?, word(2)?, word(3)?);
        let slot = head & (u32::MAX >> 3);
        let side = if head >> 29 & 1 == 0 {
            Side::Buy
        } else {
            Side::Sell
        };
        let act = match head >> 29 {
            0 | 1 => Act::Rest {
                slot,
                side,
                price,
                quantity,
            },
            2 | 3 if slot == 0 => Act::Take {
                side,
                price,
                quantity,
            },
            4 if price == 0 && quantity == 0 => Act::Gone { slot },
            5 if slot == 0 && quantity == 0 => Act::Heard { price },
            _ => return None,
        };
        Some(Moved { at, act })
    }
}

impl Listing {
    /// Whether every act is one there can be, in a market whose prices lie
    /// between zero and `cap`.
    fn sound(&self, cap: u32) -> bool {
        let act = |act: &Act| match *act {
            Act::Rest {
                slot,
                price,
                quantity,
                ..
            } => slot < self.slots && (1..cap).contains(&price) && quantity > 0,
            Act::Take {
                price, quantity, ..
            } => (1..cap).contains(&price) && quantity > 0,
            Act::Gone { slot } => slot < self.slots,
            Act::Heard { price } => price > 0,
        };
        let worth = |act: &Act| match *act {
            Act::Rest { quantity, .. } | Act::Take { quantity, .. } => {
                u128::from(quantity) * u128::from(cap)
            }
            Act::Gone { .. } | Act::Heard { .. } => 0,
        };
        self.opens <= self.closes
            && self.slots <= u32::MAX >> 3
            && index(self.slots) <= self.acts.len()
            && self.acts.is_sorted_by_key(|m| m.at)
            && self.acts.iter().all(|m| act(&m.act))
            // Nobody recorded runs out of money or of units in a game.
            && self.acts.iter().map(|m| worth(&m.act)).sum::<u128>() < PLENTY
    }
}

impl Day {
    /// A day of these markets, whose prices are multiples of `tick` for an
    /// agent and lie between zero and `cap`, both left out.
    pub fn new(cap: u32, tick: u32, listings: Vec<Listing>) -> Result<Day, DayError> {
        if tick == 0 || cap <= tick {
            return Err(DayError::NotADay);
        }
        if let Some(at) = listings.iter().position(|l| !l.sound(cap)) {
            return Err(DayError::Listing(at));
        }
        let mut day = Day {
            cap,
            tick,
            points: listings.iter().map(|_| OnceLock::new()).collect(),
            listings,
            digest: Digest::default(),
        };
        day.digest = Domain::GymDay.hash(&day.body());
        Ok(day)
    }

    /// The price nothing trades at or above.
    #[must_use]
    pub const fn cap(&self) -> u32 {
        self.cap
    }

    /// The step between an agent's prices.
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }

    /// The markets.
    #[must_use]
    pub fn listings(&self) -> &[Listing] {
        &self.listings
    }

    /// The day's name: a digest of everything in it.
    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    fn body(&self) -> Vec<u8> {
        let acts: usize = self.listings.iter().map(|l| l.acts.len()).sum();
        let mut out = Vec::with_capacity(28 + LISTING * self.listings.len() + ACT * acts + 32);
        out.extend_from_slice(MAGIC);
        let markets = u32::try_from(self.listings.len()).unwrap_or(u32::MAX);
        for word in [self.cap, self.tick, markets] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        for l in &self.listings {
            let acts = u64::try_from(l.acts.len()).unwrap_or(u64::MAX);
            for word in [
                l.name,
                l.base,
                u64::from(l.opens),
                u64::from(l.closes),
                u64::from(l.slots),
                acts,
            ] {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        for moved in self.listings.iter().flat_map(|l| &l.acts) {
            moved.write(&mut out);
        }
        out
    }

    /// The day as its file holds it.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.body();
        out.extend_from_slice(&self.digest.0);
        out
    }

    /// Reads a day's file.
    pub fn from_bytes(bytes: &[u8]) -> Result<Day, DayError> {
        let not = DayError::NotADay;
        let (body, end) = bytes.split_last_chunk::<32>().ok_or(not)?;
        let mut rest = body.strip_prefix(MAGIC).ok_or(not)?;
        let mut small = || {
            let (word, left) = rest.split_first_chunk().ok_or(not)?;
            rest = left;
            Ok(u32::from_le_bytes(*word))
        };
        let (cap, tick, markets) = (small()?, small()?, small()?);
        let markets = usize::try_from(markets).map_err(|_| not)?;
        let table = markets.checked_mul(LISTING).ok_or(not)?;
        let (table, mut acts) = rest.split_at_checked(table).ok_or(not)?;
        if Domain::GymDay.hash(body).0 != *end {
            return Err(DayError::Damaged);
        }
        let mut listings = Vec::with_capacity(markets);
        for (at, row) in table.as_chunks::<LISTING>().0.iter().enumerate() {
            let wrong = DayError::Listing(at);
            let word = |i: usize| {
                let word = row.get(8 * i..).and_then(|r| r.first_chunk());
                word.map(|w| u64::from_le_bytes(*w)).ok_or(wrong)
            };
            let less = |i: usize| word(i).and_then(|w| u32::try_from(w).map_err(|_| wrong));
            let count = usize::try_from(word(5)?).map_err(|_| wrong)?;
            let (own, left) = count
                .checked_mul(ACT)
                .and_then(|n| acts.split_at_checked(n))
                .ok_or(wrong)?;
            acts = left;
            let own: Option<Vec<Moved>> = own.as_chunks().0.iter().map(Moved::read).collect();
            listings.push(Listing {
                name: word(0)?,
                base: word(1)?,
                opens: less(2)?,
                closes: less(3)?,
                slots: less(4)?,
                acts: own.ok_or(wrong)?,
            });
        }
        if !acts.is_empty() {
            return Err(not);
        }
        // The digest covers the same bytes `new` would hash again.
        Day::new(cap, tick, listings)
    }

    /// The market `listing` as its own orders left it at `at` milliseconds
    /// after its first act: everything before that moment, and nothing at
    /// it or after.
    #[must_use]
    pub fn tape(&self, listing: usize, at: u32) -> Option<Tape> {
        let l = self.listings.get(listing)?;
        let points = self.points.get(listing)?.get_or_init(|| {
            let mut tape = Tape::new(l);
            let mut points = Vec::new();
            let mut at = l.opens;
            while at < l.closes {
                tape.play(l, at);
                // A point is as large as the market has slots. With at
                // least as many acts between two of them, all the points
                // together are no larger than the acts.
                let before = points.last().map_or(0, |p: &Tape| p.played + p.slots.len());
                if points.is_empty() || tape.played >= before.max(1) {
                    points.push(tape.clone());
                }
                let Some(next) = at.checked_add(APART) else {
                    break;
                };
                at = next;
            }
            points
        });
        let near = points.partition_point(|p| p.until <= at).checked_sub(1);
        let mut tape = near.map_or_else(|| Tape::new(l), |i| points[i].clone());
        tape.play(l, at);
        Some(tape)
    }
}

/// A market with only its recorded orders in it, and no money.
#[derive(Clone, Debug)]
pub struct Tape {
    /// Who waits.
    pub orders: Orders,
    /// The number of the order each slot names, or zero.
    pub slots: Vec<u64>,
    /// How many acts have been played.
    pub played: usize,
    /// The outside price so far.
    pub heard: Heard,
    until: u32,
    number: u64,
}

impl Tape {
    fn new(listing: &Listing) -> Tape {
        Tape {
            orders: Orders::new(),
            slots: vec![0; usize::try_from(listing.slots).unwrap_or(0)],
            played: 0,
            heard: Heard::default(),
            until: 0,
            number: 0,
        }
    }

    /// Plays every act before `at`.
    fn play(&mut self, listing: &Listing, at: u32) {
        for moved in &listing.acts[self.played..] {
            if moved.at >= at {
                break;
            }
            self.number += 1;
            self.played += 1;
            if let Act::Heard { price } = moved.act {
                self.heard.hear(moved.at, listing.opens, price);
            }
            self.act(&moved.act);
        }
        self.until = self.until.max(at);
    }

    fn act(&mut self, act: &Act) {
        match *act {
            Act::Gone { slot } => {
                let number = std::mem::take(&mut self.slots[index(slot)]);
                self.orders.cancel(number);
            }
            Act::Rest {
                slot,
                side,
                price,
                quantity,
            } => {
                let order = order(self.number, waiting(side), side, price, quantity);
                let done = self.orders.take(&order, Kind::Limit, usize::MAX);
                if done.is_ok_and(|plan| plan.rests > 0) {
                    self.slots[index(slot)] = self.number;
                }
            }
            Act::Take {
                side,
                price,
                quantity,
            } => {
                let order = order(self.number, TAKERS, side, price, quantity);
                // Cannot be refused: a day has no order for nothing.
                let _ = self
                    .orders
                    .take(&order, Kind::ImmediateOrCancel, usize::MAX);
            }
            Act::Heard { .. } => {}
        }
    }
}

/// Who waits on `side` of a recorded market.
pub(crate) const fn waiting(side: Side) -> u64 {
    match side {
        Side::Buy => BUYERS,
        Side::Sell => SELLERS,
    }
}

pub(crate) fn index(slot: u32) -> usize {
    usize::try_from(slot).unwrap_or(usize::MAX)
}

fn order(number: u64, party: u64, side: Side, price: u32, quantity: u32) -> Order {
    Order {
        number,
        party,
        side,
        price: u64::from(price),
        quantity: u64::from(quantity),
    }
}
