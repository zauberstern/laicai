//! A market that answers. The recorded orders are moved to where they would
//! have been put if the price had gone where the agents' trades push it:
//! by the square root of what the agents have bought, less what they have
//! sold, part of which is forgotten again.

use std::collections::BTreeMap;

use super::whole;
use super::{
    Accepted, FIRST, Game, GameError, Kind, Order, Refusal, Side, Trader, at, index, waiting,
};
use crate::orders::Stop;
use crate::venue::Trade;

/// How the recorded orders answer what agents trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reacts {
    /// How much agents buy to move the price by ten ticks. A hundredth of it
    /// moves the price one tick, four hundredths two, and what is between goes
    /// to the nearest tick.
    pub for_ten: u32,
    /// In how many milliseconds half of what is forgotten is. Three quarters
    /// of a purchase are forgotten in the end, so that half of its move
    /// stays. With zero nothing is.
    pub fades: u32,
}

/// What a recorded order said, before it was moved.
#[derive(Clone, Copy, Debug)]
struct Meant {
    side: Side,
    price: u32,
    /// What is left of it, while it is at a price there is none of.
    held: u64,
    /// How many orders had come before it. A slot is used again.
    came: u64,
}

/// How far the market has been pushed.
#[derive(Clone, Debug)]
pub(super) struct Pushed {
    by: Reacts,
    /// What stays and what fades of what the agents have bought, less sold,
    /// in [`UNIT`]ths.
    stays: i128,
    fades: i128,
    /// Until when it has faded.
    until: u64,
    /// By how much the recorded orders are moved.
    moved: i64,
    /// The agents' best bid and offer, if a recorded order stopped short of
    /// one of them.
    short: Option<[Option<i64>; 2]>,
    /// By slot.
    meant: Vec<Option<Meant>>,
    /// When each agent's order that waits came, by its number.
    agents: BTreeMap<u64, u64>,
    /// How many orders have come to wait.
    came: u64,
}

/// An order that waits, taken out to be put back.
enum Whose {
    Slot(u32, Meant),
    Agent(usize, Order),
}

/// One bought, as [`Pushed`] counts it. A quarter of it stays.
const UNIT: i128 = 1 << 16;

/// What is left of `size` after `time`, if it halves in each `half`.
fn faded(size: i128, time: u64, half: u32) -> i128 {
    let half = u64::from(half);
    let whole = u32::try_from(time / half).unwrap_or(u32::MAX);
    let mut left = size.unsigned_abs().checked_shr(whole).unwrap_or(0);
    // The rest of the time in binary: a half, a quarter, ... of a halving,
    // for each a root of the one before. Fixed point, 32 bits.
    let (mut part, mut root) = (
        (u128::from(time % half) << 32) / u128::from(half),
        1_u128 << 31,
    );
    for _ in 0..32 {
        root = (root << 32).isqrt();
        part <<= 1;
        if part >> 32 & 1 == 1 {
            left = (left * root) >> 32;
        }
    }
    let left = i128::try_from(left).unwrap_or(i128::MAX);
    if size < 0 { -left } else { left }
}

impl Pushed {
    pub(super) fn new(by: Reacts, slots: usize, now: u64) -> Pushed {
        Pushed {
            by,
            stays: 0,
            fades: 0,
            until: now,
            moved: 0,
            short: None,
            meant: vec![None; slots],
            agents: BTreeMap::new(),
            came: 0,
        }
    }

    /// One more order comes to wait.
    fn comes(&mut self) -> u64 {
        self.came += 1;
        self.came
    }

    /// Forgets what is to be forgotten by `now`.
    fn fade(&mut self, now: u64) {
        if self.by.fades > 0 {
            let time = now.saturating_sub(self.until);
            self.fades = faded(self.fades, time, self.by.fades);
        }
        self.until = now;
    }

    /// An agent came and bought so much of what was offered, or sold.
    pub(super) fn taken(&mut self, net: i64) {
        self.stays += i128::from(net) * (UNIT / 4);
        self.fades += i128::from(net) * (UNIT / 4 * 3);
    }

    /// An agent that waited bought so much, or sold. Whoever came to it was
    /// the one in a hurry, so this moves the price back and never away.
    pub(super) fn given(&mut self, net: i64) {
        let push = (self.stays + self.fades) / UNIT;
        let push = i64::try_from(push).unwrap_or(if push < 0 { i64::MIN } else { i64::MAX });
        self.taken(match net {
            1.. => net.min(push.saturating_neg().max(0)),
            _ => net.max(push.saturating_neg().min(0)),
        });
    }

    /// How many ticks the price is to be moved if `more` were bought.
    fn ticks(&self, more: i64) -> i64 {
        let push = self.stays + self.fades + i128::from(more) * UNIT;
        let tenths = push.unsigned_abs() * 400 / UNIT.unsigned_abs();
        let halves = (tenths / u128::from(self.by.for_ten)).isqrt();
        let ticks = i64::try_from(halves.div_ceil(2)).unwrap_or(i64::MAX);
        if push < 0 { -ticks } else { ticks }
    }

    /// Where the next one bought, or sold, takes the price, and how many of
    /// `left` take it no further.
    fn next(&self, side: Side, left: u64) -> (i64, u64) {
        let after = |n: u64| {
            let n = i64::try_from(n).unwrap_or(i64::MAX);
            self.ticks(if side == Side::Buy { n } else { -n })
        };
        let to = after(1);
        let (mut some, mut more) = (1, left.saturating_add(1));
        while more - some > 1 {
            let half = some + (more - some) / 2;
            if after(half) == to {
                some = half;
            } else {
                more = half;
            }
        }
        (to, some)
    }
}

impl Game {
    /// Has a trade that `came` for push the price. What agents trade with
    /// each other leaves them together where they were, and moves nothing.
    pub(super) fn push(&mut self, trade: &Trade, came: Trader) {
        let Some(pushed) = &mut self.pushed else {
            return;
        };
        let size = whole(trade.quantity);
        let net = match (trade.buyer.0 >= FIRST, trade.seller.0 >= FIRST) {
            (true, false) => size,
            (false, true) => -size,
            _ => return,
        };
        if came.0 >= FIRST {
            pushed.taken(net);
        } else {
            pushed.given(net);
        }
    }

    /// Where a recorded order for `price` is put now.
    pub(super) fn moved(&self, price: u32) -> i64 {
        let by = self.pushed.as_ref().map_or(0, |p| p.moved);
        i64::from(price).saturating_add(by)
    }

    /// Whether anybody can bid or offer that.
    fn is_price(&self, price: i64) -> bool {
        (1..i64::from(self.cap)).contains(&price)
    }

    /// Puts a recorded order that comes where it belongs.
    pub(super) fn put(
        &mut self,
        slot: u32,
        side: Side,
        price: u32,
        quantity: u64,
    ) -> Result<(), GameError> {
        let came = self.pushed.as_mut().map_or(0, Pushed::comes);
        let held = quantity;
        let to = self.moved(price);
        self.lay(
            slot,
            Meant {
                side,
                price,
                held,
                came,
            },
            to,
        )
    }

    /// Puts a recorded order at a price, or holds it back while that is one
    /// there is none of.
    fn lay(&mut self, slot: u32, mut meant: Meant, to: i64) -> Result<(), GameError> {
        let (side, mut left) = (meant.side, meant.held);
        let to = u64::try_from(to).ok().filter(|_| self.is_price(to));
        self.slots[index(slot)] = 0;
        if let Some(pushed) = &mut self.pushed {
            if to.is_some() {
                meant.held = 0;
            }
            pushed.meant[index(slot)] = Some(meant);
        }
        let Some(to) = to else {
            return Ok(());
        };
        // One order meets only so many others. If agents have put more in
        // its way, the rest of it comes in behind.
        while left > 0 {
            let done = self.send(Trader(waiting(side)), side, to, left, Kind::Limit);
            let done = done.map_err(GameError::Market)?;
            if done.resting > 0 {
                self.slots[index(slot)] = done.number;
            }
            left = done.stop.map_or(0, |_| done.dropped);
        }
        Ok(())
    }

    /// Time passes for what is forgotten. The price follows with the next
    /// [`follow`](Game::follow).
    pub(super) fn fade(&mut self, now: u64) {
        if let Some(pushed) = &mut self.pushed {
            pushed.fade(now);
        }
    }

    /// Has the price go where the agents' trades have pushed it by now.
    pub(super) fn follow(&mut self) -> Result<(), GameError> {
        let to = self.pushed.as_ref().map_or(0, |p| p.ticks(0));
        self.shift(to)
    }

    /// The best bid and the best offer of any agent.
    fn quoted(&self) -> [Option<i64>; 2] {
        let prices = |side| {
            let numbers = self.agents.iter().flat_map(move |a| &a.waits[at(side)]);
            let there = numbers.filter_map(|n| self.venue.orders().get(*n));
            there.map(|o| whole(o.price))
        };
        [prices(Side::Buy).max(), prices(Side::Sell).min()]
    }

    /// Moves every recorded order so many ticks from where it was recorded.
    /// Agents' orders stay. Where both are at a price, whoever came first is
    /// still first.
    fn shift(&mut self, ticks: i64) -> Result<(), GameError> {
        let tick = i64::from(self.tick);
        let Some(pushed) = &mut self.pushed else {
            return Ok(());
        };
        let to = ticks.saturating_mul(tick);
        let same = to == std::mem::replace(&mut pushed.moved, to);
        let short = pushed.short.take();
        if same {
            // Who stopped short goes on if the agent is no longer in the way.
            if short.is_none_or(|was| was == self.quoted()) {
                if let Some(pushed) = &mut self.pushed {
                    pushed.short = short;
                }
                return Ok(());
            }
        }
        // Nobody comes to trade with an agent because the price moved:
        // whoever would stops a tick short.
        let [bid, offer] = self.quoted();
        let Some(pushed) = &self.pushed else {
            return Ok(());
        };
        let meant: Vec<(u32, Option<Meant>)> = (0..).zip(pushed.meant.iter().copied()).collect();
        let mut there = Vec::new();
        for (slot, meant) in meant {
            let Some(mut meant) = meant else {
                continue;
            };
            let number = std::mem::take(&mut self.slots[index(slot)]);
            if self.venue.orders().get(number).is_some() {
                meant.held = self.cancel(Trader(waiting(meant.side)), number)?.quantity;
            }
            if meant.held > 0 {
                there.push((meant.came, Whose::Slot(slot, meant)));
            }
        }
        for who in 0..self.agents.len() {
            for side in [Side::Buy, Side::Sell] {
                for number in std::mem::take(&mut self.agents[who].waits[at(side)]) {
                    if self.venue.orders().get(number).is_some() {
                        let order = self.cancel(self.agents[who].trader, number)?;
                        let came = self.pushed.as_mut().and_then(|p| p.agents.remove(&number));
                        there.push((came.unwrap_or(u64::MAX), Whose::Agent(who, order)));
                    }
                }
            }
        }
        if let Some(pushed) = &mut self.pushed {
            pushed.agents.clear();
        }
        there.sort_unstable_by_key(|(came, _)| *came);
        for (came, whose) in there {
            match whose {
                Whose::Slot(slot, meant) => {
                    let far = self.moved(meant.price);
                    // Whoever is held back is so with or without the agent.
                    let to = match meant.side {
                        _ if !self.is_price(far) => far,
                        Side::Buy => offer.filter(|o| far >= *o).map_or(far, |o| o - tick),
                        Side::Sell => bid.filter(|b| far <= *b).map_or(far, |b| b + tick),
                    };
                    if let Some(pushed) = self.pushed.as_mut().filter(|_| to != far) {
                        pushed.short = Some([bid, offer]);
                    }
                    self.lay(slot, meant, to)?;
                }
                Whose::Agent(who, o) => {
                    let trader = self.agents[who].trader;
                    let done = self.send(trader, o.side, o.price, o.quantity, Kind::Limit);
                    let done = done.map_err(GameError::Market)?;
                    self.waits_on(who, o.side, &done, Some(came));
                }
            }
        }
        Ok(())
    }

    /// Notes an agent's order that waits now, and when it came if not now.
    fn waits_on(&mut self, who: usize, side: Side, done: &Accepted, came: Option<u64>) {
        if done.resting == 0 {
            return;
        }
        self.agents[who].waits[at(side)].push(done.number);
        if let Some(pushed) = &mut self.pushed {
            let came = came.unwrap_or_else(|| pushed.comes());
            pushed.agents.insert(done.number, came);
        }
    }

    /// Sends an agent's order. If the market reacts it does so while the
    /// order trades: each part of it finds the price where that part
    /// takes it. So nobody can push the price and still trade at the one
    /// before.
    pub(super) fn trade(
        &mut self,
        who: usize,
        side: Side,
        price: u64,
        quantity: u64,
        kind: Kind,
    ) -> Result<Result<Accepted, Refusal>, GameError> {
        let trader = self.agents[who].trader;
        let (mut left, mut crossed) = (quantity, false);
        while let Some(pushed) = &self.pushed {
            let best = self.venue.orders().best(side.opposite());
            if !best.is_some_and(|o| match side {
                Side::Buy => o.price <= price,
                Side::Sell => o.price >= price,
            }) {
                break;
            }
            crossed = true;
            let mut part = left;
            // An agent is met where it is, and all at once.
            if let Some(met) = best.filter(|o| o.party >= FIRST) {
                part = part.min(met.quantity);
            } else {
                let to;
                (to, part) = pushed.next(side, left);
                self.shift(to)?;
            }
            let done = match self.send(trader, side, price, part, Kind::ImmediateOrCancel) {
                Ok(done) => done,
                Err(refusal) => {
                    self.follow()?;
                    return Ok(Err(refusal));
                }
            };
            left -= done.trades.iter().map(|t| t.quantity).sum::<u64>();
            // It has all it wanted, or its own order is in the way.
            if left == 0 || done.stop == Some(Stop::OwnOrder) {
                self.follow()?;
                let dropped = left;
                return Ok(Ok(Accepted { dropped, ..done }));
            }
        }
        // What is left waits where the next of it would have brought the
        // price, and then the price goes back to where the trades have it.
        // One that only waits moves nothing: another of the agent's quotes
        // may have been made for the price as it is.
        let done = self.send(trader, side, price, left, kind);
        if let Ok(done) = &done {
            self.waits_on(who, side, done, None);
        }
        if crossed {
            self.follow()?;
        }
        Ok(done)
    }

    /// A recorded order is gone, wherever it was.
    pub(super) fn forget(&mut self, slot: u32) {
        if let Some(pushed) = &mut self.pushed {
            pushed.meant[index(slot)] = None;
        }
    }
}
