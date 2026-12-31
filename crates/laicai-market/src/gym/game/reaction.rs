//! A market that answers. The recorded orders are moved to where they would
//! have been put if the price had gone where the agents' trades push it:
//! by the square root of what the agents have bought, less what they have
//! sold, part of which is forgotten again.

use super::{Game, GameError, Kind, Side, Trader, index, waiting};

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
}

/// How far the market has been pushed.
#[derive(Clone, Debug)]
pub(super) struct Pushed {
    by: Reacts,
    /// What the agents have bought, less sold, that has not been felt yet.
    pub(super) new: i64,
    /// What stays and what fades of the rest, in 65,536ths.
    stays: i128,
    fades: i128,
    /// Until when it has faded.
    until: u64,
    /// By how much the recorded orders are moved.
    moved: i64,
    /// By slot.
    meant: Vec<Option<Meant>>,
}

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
            new: 0,
            stays: 0,
            fades: 0,
            until: now,
            moved: 0,
            meant: vec![None; slots],
        }
    }

    /// How many ticks the price is to be moved by `now`.
    fn ticks(&mut self, now: u64) -> i64 {
        if self.by.fades > 0 {
            let time = now.saturating_sub(self.until);
            self.fades = faded(self.fades, time, self.by.fades);
        }
        self.until = now;
        let new = i128::from(std::mem::take(&mut self.new)) << 14;
        self.stays += new;
        self.fades += 3 * new;
        let push = self.stays + self.fades;
        let halves = (((push.unsigned_abs() * 100) >> 14) / u128::from(self.by.for_ten)).isqrt();
        let ticks = i64::try_from(halves.div_ceil(2)).unwrap_or(i64::MAX);
        if push < 0 { -ticks } else { ticks }
    }
}

impl Game {
    /// Where a recorded order for `price` is put now.
    pub(super) fn moved(&self, price: u32) -> i64 {
        let by = self.pushed.as_ref().map_or(0, |p| p.moved);
        i64::from(price).saturating_add(by)
    }

    /// Puts a recorded order where it belongs, or holds it back while that
    /// is a price there is none of.
    pub(super) fn put(
        &mut self,
        slot: u32,
        side: Side,
        price: u32,
        quantity: u64,
    ) -> Result<(), GameError> {
        let to = u64::try_from(self.moved(price)).ok();
        let to = to.filter(|p| (1..u64::from(self.cap)).contains(p));
        self.slots[index(slot)] = 0;
        if let Some(pushed) = &mut self.pushed {
            let held = if to.is_some() { 0 } else { quantity };
            pushed.meant[index(slot)] = Some(Meant { side, price, held });
        }
        let Some(to) = to else {
            return Ok(());
        };
        // One order meets only so many others. If agents have put more in
        // its way, the rest of it comes in behind.
        let mut left = quantity;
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

    /// Has the market answer what the agents have traded since it last did.
    /// If the price is to be elsewhere, every recorded order goes there, in
    /// the sequence they came.
    pub(super) fn react(&mut self, now: u64) -> Result<(), GameError> {
        let tick = i64::from(self.tick);
        let Some(pushed) = &mut self.pushed else {
            return Ok(());
        };
        let to = pushed.ticks(now).saturating_mul(tick);
        if to == std::mem::replace(&mut pushed.moved, to) {
            return Ok(());
        }
        let meant: Vec<(u32, Option<Meant>)> = (0..).zip(pushed.meant.iter().copied()).collect();
        let mut there = Vec::new();
        for (slot, meant) in meant {
            let Some(Meant { side, price, held }) = meant else {
                continue;
            };
            let number = std::mem::take(&mut self.slots[index(slot)]);
            if self.venue.orders().get(number).is_some() {
                let order = self.cancel(Trader(waiting(side)), number)?;
                there.push((number, slot, side, price, order.quantity));
            } else if held > 0 {
                there.push((u64::MAX, slot, side, price, held));
            }
        }
        there.sort_unstable();
        for (_, slot, side, price, quantity) in there {
            self.put(slot, side, price, quantity)?;
        }
        Ok(())
    }

    /// A recorded order is gone, wherever it was.
    pub(super) fn forget(&mut self, slot: u32) {
        if let Some(pushed) = &mut self.pushed {
            pushed.meant[index(slot)] = None;
        }
    }
}
