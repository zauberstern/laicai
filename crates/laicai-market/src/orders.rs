//! The order book: who is waiting to trade, and what an arriving order does
//! to them.
//!
//! Nothing here knows about money, accounts or time. An order is a number,
//! a party, a side, a price and a quantity, all integers. The number says
//! who came first: of two orders at one price, the lower number trades
//! first.
//!
//! Trading is two steps. [`Orders::plan`] reads the book and says what the
//! order would do; [`Orders::apply`] does it. In between, the caller can
//! put the plan to whoever keeps the money, and drop it if they say no.

use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Which way an order trades.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// Gives cash, takes units.
    Buy,
    /// Gives units, takes cash.
    Sell,
}

impl Side {
    /// The side it trades with.
    #[must_use]
    pub const fn opposite(self) -> Side {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }
}

/// What happens to the part of an order that does not trade at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// It waits in the book.
    Limit,
    /// It is dropped.
    ImmediateOrCancel,
    /// The whole order waits, and is refused if any of it would trade.
    PostOnly,
}

/// An order, arriving or waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Order {
    /// Its place in the queue: lower came first. One order, one number.
    pub number: u64,
    /// Whose it is.
    pub party: u64,
    /// Buying or selling.
    pub side: Side,
    /// The worst price it accepts, per unit: the most a buyer pays, the
    /// least a seller takes.
    pub price: u64,
    /// How many units are still wanted.
    pub quantity: u64,
}

impl Order {
    /// Whether this order accepts a counterparty's price.
    fn accepts(&self, price: u64) -> bool {
        match self.side {
            Side::Buy => price <= self.price,
            Side::Sell => price >= self.price,
        }
    }
}

/// One waiting order met by an arriving one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fill {
    /// The waiting order, as it stood before. The trade is at its price.
    pub maker: Order,
    /// How many units trade.
    pub quantity: u64,
}

impl Fill {
    /// What the waiting order still wants afterwards.
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.maker.quantity.saturating_sub(self.quantity)
    }
}

/// Why an order stopped trading with part of it unfilled and a willing
/// counterparty still in the book.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// The next order in line was the party's own. Nobody trades with
    /// themselves; the newer order gives way.
    OwnOrder,
    /// It had met as many orders as one order may.
    TooManyFills,
}

/// What an arriving order would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The waiting orders it meets, in the order it meets them.
    pub fills: Vec<Fill>,
    /// How many units then wait in the book.
    pub rests: u64,
    /// How many units are given up.
    pub dropped: u64,
    /// Why it stopped early, if it did. A stopped order never waits: what
    /// is left of it would lie across the book.
    pub stop: Option<Stop>,
}

impl Plan {
    /// How many units trade.
    #[must_use]
    pub fn traded(&self) -> u64 {
        self.fills.iter().map(|f| f.quantity).sum()
    }
}

/// Why an order was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refused {
    /// It asks for no units.
    NoQuantity,
    /// It names no price.
    NoPrice,
    /// An order with this number is waiting already.
    NumberTaken,
    /// It was to wait whole, and some of it would trade.
    WouldTrade,
}

/// The waiting orders of one market.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Orders {
    /// Highest price first, then lowest number.
    bids: BTreeMap<(Reverse<u64>, u64), Order>,
    /// Lowest price first, then lowest number.
    asks: BTreeMap<(u64, u64), Order>,
    /// Where each waiting order is.
    places: BTreeMap<u64, (Side, u64)>,
}

impl Orders {
    /// An empty book.
    #[must_use]
    pub fn new() -> Orders {
        Orders::default()
    }

    /// What `order` would do if it arrived now. Changes nothing.
    ///
    /// It meets the other side best price first and, at one price, lowest
    /// number first, for as long as the price suits both and it still wants
    /// units. It meets at most `max_fills` orders.
    pub fn plan(&self, order: &Order, kind: Kind, max_fills: usize) -> Result<Plan, Refused> {
        if order.quantity == 0 {
            return Err(Refused::NoQuantity);
        }
        if order.price == 0 {
            return Err(Refused::NoPrice);
        }
        if self.places.contains_key(&order.number) {
            return Err(Refused::NumberTaken);
        }
        let mut plan = Plan::default();
        let mut left = order.quantity;
        for maker in self.waiting(order.side.opposite()) {
            if left == 0 || !order.accepts(maker.price) {
                break;
            }
            if kind == Kind::PostOnly {
                return Err(Refused::WouldTrade);
            }
            if maker.party == order.party {
                plan.stop = Some(Stop::OwnOrder);
                break;
            }
            if plan.fills.len() == max_fills {
                plan.stop = Some(Stop::TooManyFills);
                break;
            }
            let quantity = left.min(maker.quantity);
            plan.fills.push(Fill {
                maker: *maker,
                quantity,
            });
            left -= quantity;
        }
        if plan.stop.is_none() && kind != Kind::ImmediateOrCancel {
            plan.rests = left;
        }
        plan.dropped = left - plan.rests;
        Ok(plan)
    }

    /// Does what [`Orders::plan`] said `order` would do.
    ///
    /// `plan` must be this book's plan for this order, with nothing done
    /// in between. A step that does not fit the book is left out.
    pub fn apply(&mut self, order: &Order, plan: &Plan) {
        for fill in &plan.fills {
            let left = fill.left();
            if left == 0 {
                self.cancel(fill.maker.number);
            } else if let Some(maker) = self.waiting_mut(fill.maker.number) {
                maker.quantity = left;
            }
        }
        if plan.rests > 0 {
            self.insert(Order {
                quantity: plan.rests,
                ..*order
            });
        }
    }

    /// Plans and applies in one step, for a caller with nobody to ask.
    pub fn take(&mut self, order: &Order, kind: Kind, max_fills: usize) -> Result<Plan, Refused> {
        let plan = self.plan(order, kind, max_fills)?;
        self.apply(order, &plan);
        Ok(plan)
    }

    /// Puts a waiting order back as it was, without trading it: how a book
    /// is rebuilt from a record of what was waiting.
    pub fn rest(&mut self, order: Order) -> Result<(), Refused> {
        if order.quantity == 0 {
            return Err(Refused::NoQuantity);
        }
        if order.price == 0 {
            return Err(Refused::NoPrice);
        }
        if self.places.contains_key(&order.number) {
            return Err(Refused::NumberTaken);
        }
        self.insert(order);
        Ok(())
    }

    /// Takes a waiting order out, and returns it.
    pub fn cancel(&mut self, number: u64) -> Option<Order> {
        let (side, price) = self.places.remove(&number)?;
        match side {
            Side::Buy => self.bids.remove(&(Reverse(price), number)),
            Side::Sell => self.asks.remove(&(price, number)),
        }
    }

    /// A waiting order, by its number.
    #[must_use]
    pub fn get(&self, number: u64) -> Option<&Order> {
        let (side, price) = *self.places.get(&number)?;
        match side {
            Side::Buy => self.bids.get(&(Reverse(price), number)),
            Side::Sell => self.asks.get(&(price, number)),
        }
    }

    /// One side's orders, the next to trade first.
    pub fn waiting(&self, side: Side) -> impl Iterator<Item = &Order> {
        let bids = (side == Side::Buy).then(|| self.bids.values());
        let asks = (side == Side::Sell).then(|| self.asks.values());
        bids.into_iter().flatten().chain(asks.into_iter().flatten())
    }

    /// The order on `side` that would trade next.
    #[must_use]
    pub fn best(&self, side: Side) -> Option<&Order> {
        self.waiting(side).next()
    }

    /// Whether a buyer is waiting at a price a waiting seller accepts. A
    /// book this module has traded is never crossed; one put together with
    /// [`Orders::rest`] can be, and should be looked at.
    #[must_use]
    pub fn crossed(&self) -> bool {
        match (self.best(Side::Buy), self.best(Side::Sell)) {
            (Some(bid), Some(ask)) => bid.price >= ask.price,
            _ => false,
        }
    }

    /// How many orders are waiting.
    #[must_use]
    pub fn len(&self) -> usize {
        self.places.len()
    }

    /// Whether nobody is waiting.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    fn insert(&mut self, order: Order) {
        self.places.insert(order.number, (order.side, order.price));
        match order.side {
            Side::Buy => self
                .bids
                .insert((Reverse(order.price), order.number), order),
            Side::Sell => self.asks.insert((order.price, order.number), order),
        };
    }

    fn waiting_mut(&mut self, number: u64) -> Option<&mut Order> {
        let (side, price) = *self.places.get(&number)?;
        match side {
            Side::Buy => self.bids.get_mut(&(Reverse(price), number)),
            Side::Sell => self.asks.get_mut(&(price, number)),
        }
    }
}
