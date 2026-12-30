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

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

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
    /// Says what becomes of the `left` units that did not trade.
    fn finish(&mut self, kind: Kind, left: u64) {
        if self.stop.is_none() && kind != Kind::ImmediateOrCancel {
            self.rests = left;
        }
        self.dropped = left - self.rests;
    }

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

/// Where a waiting order is kept: an index into [`Orders::slab`].
type At = u32;
const NONE: At = At::MAX;

/// A waiting order and its neighbours at the same price.
#[derive(Clone, Copy, Debug)]
struct Node {
    order: Order,
    /// The order ahead of it at this price, which trades before it.
    ahead: At,
    /// The order behind it.
    behind: At,
}

/// The orders waiting at one price: the first to trade and the last.
#[derive(Clone, Copy, Debug)]
struct Level {
    first: At,
    last: At,
}

/// One side's prices. Most orders arrive, leave and trade at the best one,
/// so it is kept by itself, outside the ordered map of the others.
#[derive(Clone, Debug)]
struct Prices {
    /// The best price, if anybody waits.
    best: u64,
    /// Who waits there. Nobody (`first` is `NONE`) only if nobody waits on
    /// this side at all.
    front: Level,
    /// Every other price. For buyers a price is kept as [`Prices::rank`]
    /// turns it round, so that for both sides the lowest key is the next
    /// best.
    others: BTreeMap<u64, Level>,
    side: Side,
}

impl Prices {
    fn new(side: Side) -> Prices {
        Prices {
            best: 0,
            front: Level {
                first: NONE,
                last: NONE,
            },
            others: BTreeMap::new(),
            side,
        }
    }

    /// Lower is better.
    fn rank(&self, price: u64) -> u64 {
        match self.side {
            Side::Buy => !price,
            Side::Sell => price,
        }
    }

    fn is_empty(&self) -> bool {
        self.front.first == NONE
    }

    /// The best price, if `order` comes from the other side and accepts it.
    fn suits(&self, order: &Order) -> bool {
        !self.is_empty() && order.accepts(self.best)
    }

    /// The chain at a price somebody waits at.
    fn at(&mut self, price: u64) -> Option<&mut Level> {
        if price == self.best {
            Some(&mut self.front)
        } else {
            let rank = self.rank(price);
            self.others.get_mut(&rank)
        }
    }

    /// The chain at any price; a new one has nobody in it yet.
    fn open(&mut self, price: u64) -> &mut Level {
        let nobody = Level {
            first: NONE,
            last: NONE,
        };
        let rank = self.rank(price);
        if self.is_empty() || rank < self.rank(self.best) {
            if !self.is_empty() {
                self.others.insert(self.rank(self.best), self.front);
            }
            (self.best, self.front) = (price, nobody);
        }
        if price == self.best {
            &mut self.front
        } else {
            self.others.entry(rank).or_insert(nobody)
        }
    }

    /// Forgets a price nobody waits at any more.
    fn close(&mut self, price: u64) {
        if price != self.best {
            let rank = self.rank(price);
            self.others.remove(&rank);
        } else if let Some((rank, level)) = self.others.pop_first() {
            (self.best, self.front) = (self.rank(rank), level);
        } else {
            self.front.first = NONE;
            self.front.last = NONE;
        }
    }

    /// Every chain, best price first.
    fn chains(&self) -> impl Iterator<Item = &Level> {
        let front = (!self.is_empty()).then_some(&self.front);
        front.into_iter().chain(self.others.values())
    }
}

/// Hashes an order number by multiplying it. The map it serves is only
/// ever looked into, never walked, so its order shows nowhere, and the
/// numbers are given out by whoever keeps the book, not chosen by traders
/// to collide.
#[derive(Default)]
pub struct ByNumber(u64);

impl Hasher for ByNumber {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }

    fn write_u64(&mut self, number: u64) {
        let mixed = (self.0 ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ (mixed >> 32);
    }
}

/// A map from order numbers that is looked into and never walked.
pub type Numbered<T> = HashMap<u64, T, BuildHasherDefault<ByNumber>>;

/// The waiting orders of one market.
///
/// Orders at one price are a chain, first to trade at the front, kept in
/// one slab; the prices of a side are such chains, the best of them at
/// hand and the others in an ordered map. An order is found by its number,
/// taken out of its chain and trimmed in place, each without moving another
/// order.
#[derive(Clone, Debug)]
pub struct Orders {
    slab: Vec<Node>,
    /// Places in the slab that hold no order now.
    free: Vec<At>,
    bids: Prices,
    asks: Prices,
    /// Where each waiting order is.
    places: Numbered<At>,
    /// No order that ever waited here had a higher number. A new order's
    /// is above it, and need not be looked for.
    highest: u64,
}

impl Default for Orders {
    fn default() -> Orders {
        Orders {
            slab: Vec::new(),
            free: Vec::new(),
            bids: Prices::new(Side::Buy),
            asks: Prices::new(Side::Sell),
            places: Numbered::default(),
            highest: 0,
        }
    }
}

/// Two books are the same when the same orders wait in the same sequence.
/// Where in memory they wait is nobody's business.
impl PartialEq for Orders {
    fn eq(&self, other: &Orders) -> bool {
        self.len() == other.len()
            && [Side::Buy, Side::Sell]
                .iter()
                .all(|side| self.waiting(*side).eq(other.waiting(*side)))
    }
}

impl Eq for Orders {}

/// One side's orders, the next to trade first.
struct Waiting<'a, P: Iterator<Item = &'a Level>> {
    slab: &'a [Node],
    prices: P,
    at: At,
}

impl<'a, P: Iterator<Item = &'a Level>> Iterator for Waiting<'a, P> {
    type Item = &'a Order;

    fn next(&mut self) -> Option<&'a Order> {
        if self.at == NONE {
            self.at = self.prices.next()?.first;
        }
        let node = &self.slab[self.at as usize];
        self.at = node.behind;
        Some(&node.order)
    }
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
        let mut plan = Plan::default();
        self.plan_into(order, kind, max_fills, &mut plan)?;
        Ok(plan)
    }

    /// [`Orders::plan`], written over a plan the caller has already: what
    /// was in it is gone and its room is used again. If the order is
    /// refused, what `plan` then holds means nothing.
    pub fn plan_into(
        &self,
        order: &Order,
        kind: Kind,
        max_fills: usize,
        plan: &mut Plan,
    ) -> Result<(), Refused> {
        self.begin(order, plan)?;
        let mut left = order.quantity;
        // Most orders meet nobody, and the best price alone says so. The
        // walk is begun only for the others: setting it up costs more than
        // most orders do.
        if self.facing(order.side).suits(order) {
            left = self.meet(order, kind, max_fills, plan)?;
        }
        plan.finish(kind, left);
        Ok(())
    }

    /// Empties `plan`, and refuses an order that no book could take.
    fn begin(&self, order: &Order, plan: &mut Plan) -> Result<(), Refused> {
        plan.fills.clear();
        (plan.rests, plan.dropped, plan.stop) = (0, 0, None);
        if order.quantity == 0 {
            return Err(Refused::NoQuantity);
        }
        if order.price == 0 {
            return Err(Refused::NoPrice);
        }
        if self.taken(order.number) {
            return Err(Refused::NumberTaken);
        }
        Ok(())
    }

    /// The prices an order of `side` trades with.
    fn facing(&self, side: Side) -> &Prices {
        match side {
            Side::Buy => &self.asks,
            Side::Sell => &self.bids,
        }
    }

    /// Meets the other side's orders for as long as `order` can, writing the
    /// fills into `plan`. Returns how many units are still wanted.
    fn meet(
        &self,
        order: &Order,
        kind: Kind,
        max_fills: usize,
        plan: &mut Plan,
    ) -> Result<u64, Refused> {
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
        Ok(left)
    }

    /// Does what [`Orders::plan`] said `order` would do.
    ///
    /// `plan` must be this book's plan for this order, with nothing done
    /// in between. A step that does not fit the book is left out.
    pub fn apply(&mut self, order: &Order, plan: &Plan) {
        for fill in &plan.fills {
            let left = fill.left();
            if self.fill_first(&fill.maker, left) {
                continue;
            }
            if left == 0 {
                self.cancel(fill.maker.number);
            } else if let Some(maker) = self.waiting_mut(fill.maker.number) {
                maker.quantity = left;
            }
        }
        if plan.rests > 0 && !self.taken(order.number) {
            self.insert(Order {
                quantity: plan.rests,
                ..*order
            });
        }
    }

    /// Plans and applies in one step, for a caller with nobody to ask.
    pub fn take(&mut self, order: &Order, kind: Kind, max_fills: usize) -> Result<Plan, Refused> {
        let mut plan = Plan::default();
        self.take_into(order, kind, max_fills, &mut plan)?;
        Ok(plan)
    }

    /// [`Orders::take`], written over a plan the caller has already, as
    /// [`Orders::plan_into`] does. A refused order changes nothing.
    ///
    /// The same as planning and then applying, in one walk instead of two.
    pub fn take_into(
        &mut self,
        order: &Order,
        kind: Kind,
        max_fills: usize,
        plan: &mut Plan,
    ) -> Result<(), Refused> {
        self.begin(order, plan)?;
        let mut left = order.quantity;
        let facing = match order.side {
            Side::Buy => &mut self.asks,
            Side::Sell => &mut self.bids,
        };
        while left > 0 && facing.suits(order) {
            if kind == Kind::PostOnly {
                // The first it looks at: nothing has traded yet.
                return Err(Refused::WouldTrade);
            }
            let at = facing.front.first;
            let node = &mut self.slab[at as usize];
            let maker = node.order;
            if maker.party == order.party {
                plan.stop = Some(Stop::OwnOrder);
                break;
            }
            if plan.fills.len() == max_fills {
                plan.stop = Some(Stop::TooManyFills);
                break;
            }
            let quantity = left.min(maker.quantity);
            plan.fills.push(Fill { maker, quantity });
            left -= quantity;
            if quantity < maker.quantity {
                node.order.quantity -= quantity;
                break;
            }
            let behind = node.behind;
            if behind == NONE {
                facing.close(maker.price);
            } else {
                facing.front.first = behind;
                self.slab[behind as usize].ahead = NONE;
            }
            self.places.remove(&maker.number);
            self.free.push(at);
        }
        plan.finish(kind, left);
        if plan.rests > 0 {
            self.insert(Order {
                quantity: plan.rests,
                ..*order
            });
        }
        Ok(())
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
        if self.taken(order.number) {
            return Err(Refused::NumberTaken);
        }
        self.insert(order);
        Ok(())
    }

    /// Takes a waiting order out, and returns it.
    pub fn cancel(&mut self, number: u64) -> Option<Order> {
        let at = self.places.remove(&number)?;
        let Node {
            order,
            ahead,
            behind,
        } = self.slab[at as usize];
        let side = match order.side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        if ahead == NONE && behind == NONE {
            side.close(order.price);
        } else {
            if ahead == NONE || behind == NONE {
                // An end of the chain: its price has to hear of it.
                if let Some(level) = side.at(order.price) {
                    if ahead == NONE {
                        level.first = behind;
                    } else {
                        level.last = ahead;
                    }
                }
            }
            if ahead != NONE {
                self.slab[ahead as usize].behind = behind;
            }
            if behind != NONE {
                self.slab[behind as usize].ahead = ahead;
            }
        }
        self.free.push(at);
        Some(order)
    }

    /// A waiting order, by its number.
    #[must_use]
    pub fn get(&self, number: u64) -> Option<&Order> {
        let at = *self.places.get(&number)?;
        Some(&self.slab[at as usize].order)
    }

    /// One side's orders, the next to trade first.
    pub fn waiting(&self, side: Side) -> impl Iterator<Item = &Order> {
        Waiting {
            slab: &self.slab,
            prices: self.facing(side.opposite()).chains(),
            at: NONE,
        }
    }

    /// The order on `side` that would trade next.
    #[must_use]
    pub fn best(&self, side: Side) -> Option<&Order> {
        let first = self.facing(side.opposite()).front.first;
        (first != NONE).then(|| &self.slab[first as usize].order)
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

    /// Puts an order into the chain at its price, behind every order there
    /// with a lower number. A new order has the highest number yet, and is
    /// simply last; only a book being rebuilt out of sequence looks further.
    fn insert(&mut self, order: Order) {
        let node = Node {
            order,
            ahead: NONE,
            behind: NONE,
        };
        let at = if let Some(at) = self.free.pop() {
            self.slab[at as usize] = node;
            at
        } else {
            let at = At::try_from(self.slab.len()).unwrap_or(NONE);
            assert!(at != NONE, "more orders waiting than a book can hold");
            self.slab.push(node);
            at
        };
        self.places.insert(order.number, at);
        self.highest = self.highest.max(order.number);
        let side = match order.side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        let level = side.open(order.price);
        // The order it goes behind.
        let mut ahead = level.last;
        while ahead != NONE && self.slab[ahead as usize].order.number > order.number {
            ahead = self.slab[ahead as usize].ahead;
        }
        let behind = if ahead == NONE {
            level.first
        } else {
            self.slab[ahead as usize].behind
        };
        if ahead == NONE {
            level.first = at;
        } else {
            self.slab[ahead as usize].behind = at;
        }
        if behind == NONE {
            level.last = at;
        } else {
            self.slab[behind as usize].ahead = at;
        }
        let node = &mut self.slab[at as usize];
        node.ahead = ahead;
        node.behind = behind;
    }

    /// Trims or takes out `maker` if it is first at its side's best price,
    /// as every order a plan meets is in its turn: there it is found
    /// without looking up its number or its price.
    fn fill_first(&mut self, maker: &Order, left: u64) -> bool {
        let side = match maker.side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        let at = side.front.first;
        if at == NONE {
            return false;
        }
        let node = &mut self.slab[at as usize];
        if node.order.number != maker.number {
            return false;
        }
        if left > 0 {
            node.order.quantity = left;
            return true;
        }
        let behind = node.behind;
        if behind == NONE {
            side.close(side.best);
        } else {
            side.front.first = behind;
            self.slab[behind as usize].ahead = NONE;
        }
        self.places.remove(&maker.number);
        self.free.push(at);
        true
    }

    /// Whether an order with this number is waiting.
    fn taken(&self, number: u64) -> bool {
        number <= self.highest && self.places.contains_key(&number)
    }

    fn waiting_mut(&mut self, number: u64) -> Option<&mut Order> {
        let at = *self.places.get(&number)?;
        Some(&mut self.slab[at as usize].order)
    }
}
