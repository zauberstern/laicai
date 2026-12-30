//! What agents see, and what they are scored by.

use laicai_core::AccountId;

use super::rules::Pace;
use super::{Agent, Game, MARKET, PLENTY, SECOND, at, owed, whole};
use crate::gym::day::{Day, index};
use crate::orders::Side;

/// The names of what an agent sees, in order. Sizes and prices are in the
/// day's units, and a price of zero is no price.
#[must_use]
pub fn fields(depth: u32) -> Vec<String> {
    let mut names: Vec<String> = [
        // Steps left in the game, zero when it is over.
        "left",
        // Milliseconds until the market closes.
        "closes_in",
        // Twice the middle price; with one side empty, twice the edge of
        // that side is used in place of its best price.
        "middle",
        // Bought less sold, and what that should come to.
        "position",
        "goal",
        // Cash gained since the start, fees taken off; and the fees.
        "cash",
        "fees",
        // Twice what the agent is worth now: cash, what it holds beyond
        // its goal at the middle price, its goal at the first middle price.
        "worth",
        // The agent's orders: price, what is left of them, and how much
        // waits ahead of the first of them at that price.
        "bid_price",
        "bid_left",
        "bid_ahead",
        "ask_price",
        "ask_left",
        "ask_ahead",
        // In the last step: what the agent bought and sold, what everybody
        // who arrived bought and sold, and the last price anybody traded at.
        "bought",
        "sold",
        "all_bought",
        "all_sold",
        "last",
        // How many of the agent's orders the market has refused so far.
        "refused",
    ]
    .map(String::from)
    .into();
    for side in ["bid", "ask"] {
        for level in 0..depth {
            names.push(format!("{side}{level}_price"));
            names.push(format!("{side}{level}_size"));
        }
    }
    // A price from outside the market, if the day has one: the last heard,
    // what it was a second ago, and what it was when the market opened.
    names.extend(["heard", "heard_second", "heard_open"].map(String::from));
    names
}

impl Game {
    /// Writes what each agent sees, one after another, in the sequence of
    /// [`fields`].
    pub fn see(&self, day: &Day, out: &mut Vec<i64>) {
        let depth = index(self.rules.depth);
        let mut levels: [Vec<(u64, u64)>; 2] = [Vec::new(), Vec::new()];
        for side in [Side::Buy, Side::Sell] {
            let seen = &mut levels[at(side)];
            for order in self.venue.orders().waiting(side) {
                let full = seen.len() == depth;
                match seen.last_mut() {
                    Some((price, size)) if *price == order.price => *size += order.quantity,
                    _ if full => break,
                    _ => seen.push((order.price, order.quantity)),
                }
            }
        }
        let listing = day.listings().get(self.start.listing);
        let now = match self.rules.pace {
            Pace::Millis(n) => u64::from(self.start.at) + u64::from(n) * u64::from(self.step),
            Pace::Acts(_) => listing
                .and_then(|l| l.acts.get(self.played.checked_sub(1)?))
                .map_or(self.start.at, |m| m.at.max(self.start.at))
                .into(),
        };
        let closes = listing.map_or(0, |l| u64::from(l.closes));
        let middle = self.middle();
        let then = now.saturating_sub(u64::from(SECOND));
        let before = self
            .lately
            .iter()
            .rev()
            .find(|(at, _)| u64::from(*at) <= then);
        let heard = [
            self.heard.last,
            before.map_or(0, |(_, price)| *price),
            self.heard.open,
        ];
        for agent in &self.agents {
            let (bid, ask) = (self.waits(agent, Side::Buy), self.waits(agent, Side::Sell));
            let position = self.position(agent);
            let cash = self.cash(agent);
            out.extend([
                i64::from(if self.closed {
                    0
                } else {
                    self.rules.steps - self.step
                }),
                whole(closes) - whole(now),
                middle,
                position,
                agent.goal,
                whole(cash),
                whole(self.paid(agent)),
                whole(self.worth(agent, middle)),
            ]);
            out.extend(bid.into_iter().chain(ask));
            out.extend(
                [
                    agent.bought,
                    agent.sold,
                    self.flow[at(Side::Buy)],
                    self.flow[at(Side::Sell)],
                    self.last,
                ]
                .map(whole),
            );
            out.push(agent.refused);
            for seen in &levels {
                for level in 0..depth {
                    let (price, size) = seen.get(level).copied().unwrap_or_default();
                    out.extend([whole(price), whole(size)]);
                }
            }
            out.extend(heard.map(i64::from));
        }
    }

    /// Twice what each agent has made: when the game is over, in cash.
    #[must_use]
    pub fn scores(&self) -> Vec<i64> {
        let middle = self.middle();
        let score = |a| whole(self.worth(a, middle));
        self.agents.iter().map(score).collect()
    }

    /// Twice the middle price.
    pub(super) fn middle(&self) -> i64 {
        let best = |side| self.venue.orders().best(side).map(|o| whole(o.price));
        best(Side::Buy).unwrap_or(0) + best(Side::Sell).unwrap_or(i64::from(self.cap))
    }

    /// What is in an account, less what has gone out of it.
    pub(super) fn holds(&self, id: AccountId) -> i128 {
        let side = |n: u128| i128::try_from(n).unwrap_or(i128::MAX);
        self.book
            .account(id)
            .map_or(0, |a| side(a.credits_posted) - side(a.debits_posted))
    }

    /// What an agent has more of than at the start, in the account it buys
    /// from (cash) or sells from (units).
    fn gained(&self, side: Side, agent: &Agent) -> i128 {
        let had = i128::try_from(PLENTY).unwrap_or(i128::MAX);
        self.holds(MARKET.account(side, agent.trader)) - had
    }

    /// The fees an agent has paid.
    pub(super) fn paid(&self, agent: &Agent) -> i128 {
        -self.holds(owed(agent.trader))
    }

    /// The cash an agent has gained, its fees taken off.
    pub(super) fn cash(&self, agent: &Agent) -> i128 {
        self.gained(Side::Buy, agent) - self.paid(agent)
    }

    /// What an agent has bought, less what it has sold.
    pub(super) fn position(&self, agent: &Agent) -> i64 {
        whole(self.gained(Side::Sell, agent))
    }

    /// Twice what an agent is worth. During the game what it holds beyond its
    /// goal counts at the middle price; afterwards too much is worth nothing,
    /// and too little costs the most there is, with the fee.
    fn worth(&self, agent: &Agent, middle: i64) -> i128 {
        let off = i128::from(self.position(agent) - agent.goal);
        let each = match (self.closed, off < 0) {
            (false, _) => middle,
            (true, true) => 2 * i64::from(self.cap),
            (true, false) => 0,
        };
        let lacks = if self.closed { off.min(0) } else { 0 };
        let lacks = u64::try_from(-lacks).unwrap_or(u64::MAX);
        let fee = &self.rules.fee;
        let fee = fee.on(fee.taker, self.cap.into(), lacks, self.cap);
        2 * (self.cash(agent) - i128::try_from(fee).unwrap_or(i128::MAX))
            + off * i128::from(each)
            + i128::from(agent.goal) * i128::from(self.first)
    }

    /// An agent's orders on one side: their price, what is left of them,
    /// and how much waits ahead of the first at that price.
    pub(super) fn waits(&self, agent: &Agent, side: Side) -> [i64; 3] {
        let orders = self.venue.orders();
        let mine = |n: &u64| orders.get(*n);
        let mut own = agent.waits[at(side)].iter().filter_map(mine).peekable();
        let Some(first) = own.peek().copied() else {
            return [0; 3];
        };
        let left: u64 = own.map(|o| o.quantity).sum();
        let ahead: u64 = orders
            .waiting(side)
            .skip_while(|o| o.price != first.price)
            .take_while(|o| o.number != first.number)
            .map(|o| o.quantity)
            .sum();
        [first.price, left, ahead].map(whole)
    }
}
