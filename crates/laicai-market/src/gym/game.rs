//! One game: agents trading among the recorded orders of one market.
//!
//! It opens a book with whoever was waiting at its start. Step by step the
//! agents say what they want waiting, the recorded orders play on, and each
//! agent is told what it can see. At the end their orders are withdrawn, and
//! whatever they hold beyond their goal is traded away at the prices there
//! are.
//!
//! Money is price units times size units: with thousandths of a dollar and
//! hundredths of a share, hundred-thousandths of a dollar.

use core::convert::Infallible;
use core::ops::RangeInclusive;
use std::collections::VecDeque;

use laicai_book::{Account, Book, Command, Reply, Transfer, code as account};
use laicai_core::{AccountId, CellId, Currency, Digest, InstrumentId, TransferId};

use super::day::{Act, BUYERS, Day, Heard, Listing, SELLERS, TAKERS, index, waiting};
use super::roll;
use crate::orders::{Kind, Order, Side};
use crate::venue::{Accepted, Market, Opening, Place, Refusal, Trader, Venue};

mod reaction;
mod rules;
mod sight;

use reaction::Pushed;
pub use reaction::Reacts;
pub use rules::{ACTION, Fee, GameError, Move, Pace, Rules, Start, Unsound};
pub use sight::fields;

/// The first agent's number as a trader. The recorded orders have lower
/// ones.
const FIRST: u64 = 10;
/// What everybody brings: more than a day of any market moves. How far an
/// agent may go is for [`Rules::hold`], not for its purse, which would change
/// with what it has made.
pub(super) const PLENTY: u128 = 1 << 80;
/// The number under which the game itself writes fees. No trader has it.
const CLERK: u128 = (u64::MAX >> 1) as u128;
/// Where fees are owed, by agent, and where they are owed to. The market's
/// own accounts use the kinds 1 to 6.
const OWED: u128 = 7 << 96;
const EARNED: AccountId = AccountId(8 << 96);
/// A transfer: what an agent's trades of one step cost in fees.
const FEE: u16 = 5;
/// Each game is on a day of its own, and the book wants a date.
const DATE: u32 = 20_260_101;
const MARKET: Market = Market {
    cell: CellId(1),
    currency: Currency::USD,
    instrument: InstrumentId(1),
};

/// What an agent wants to have waiting on one side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Quote {
    /// Ticks better than the best price of its own side, anybody's but the
    /// agent's. Below zero, behind it.
    better: i64,
    /// How much. Zero is nothing.
    quantity: i64,
}

/// One agent in a game.
#[derive(Clone, Debug)]
struct Agent {
    trader: Trader,
    goal: i64,
    /// The numbers of its waiting orders on each side, oldest first. All
    /// of a side are at one price.
    waits: [Vec<u64>; 2],
    /// Fees of this step, not yet in the book.
    owes: u128,
    bought: u64,
    sold: u64,
    refused: i64,
}

/// A game being played.
#[derive(Clone, Debug)]
pub struct Game {
    rules: Rules,
    start: Start,
    cap: u32,
    tick: u32,
    book: Book,
    venue: Venue,
    /// The number the market gave to each slot's order, or zero.
    slots: Vec<u64>,
    played: usize,
    agents: Vec<Agent>,
    step: u32,
    keys: u64,
    dice: u64,
    /// Twice the middle price at the start.
    first: i64,
    last: u64,
    flow: [u64; 2],
    closed: bool,
    heard: Heard,
    /// When each outside price of the last second was heard, and the one
    /// before those.
    lately: VecDeque<(u32, u32)>,
    /// How far the agents have pushed the market, if it reacts.
    pushed: Option<Pushed>,
}

/// How long ago `heard_second` is, in milliseconds.
const SECOND: u32 = 1000;

/// The prices an agent can name: from one tick to the last one below the cap.
fn tick_range(cap: u32, tick: u32) -> RangeInclusive<u64> {
    let (cap, tick) = (u64::from(cap), u64::from(tick));
    tick..=(cap - 1) / tick * tick
}

/// The outside prices among the first `played` acts that a game starting
/// at `start` still needs: those of its last second, and the one before.
fn lately(listing: &Listing, played: usize, start: u32) -> VecDeque<(u32, u32)> {
    let then = start.saturating_sub(SECOND);
    let mut found = VecDeque::new();
    for moved in listing.acts.iter().take(played).rev() {
        if let Act::Heard { price } = moved.act {
            found.push_front((moved.at, price));
            if moved.at <= then {
                break;
            }
        }
    }
    found
}

const fn at(side: Side) -> usize {
    match side {
        Side::Buy => 0,
        Side::Sell => 1,
    }
}

fn whole(n: impl TryInto<i64>) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}

fn sure<T>(answer: Result<T, Infallible>) -> T {
    match answer {
        Ok(answer) => answer,
        Err(never) => match never {},
    }
}

impl Game {
    /// Opens a game: a new book, everybody who was waiting at the start,
    /// and the agents with nothing waiting.
    pub fn new(day: &Day, rules: Rules, start: Start) -> Result<Game, GameError> {
        if !rules.sound() {
            return Err(GameError::Rules);
        }
        let listing = day.listings().get(start.listing).ok_or(GameError::Start)?;
        let far = i64::from(u32::MAX);
        let goals = u32::try_from(start.goals.len()).ok() == Some(rules.agents)
            && start.goals.iter().all(|g| (-far..=far).contains(g));
        if !goals || start.at > listing.closes {
            return Err(GameError::Start);
        }
        let tape = day.tape(start.listing, start.at).ok_or(GameError::Start)?;

        let mut openings: Vec<Opening> = [BUYERS, SELLERS, TAKERS]
            .map(|party| Opening {
                trader: Trader(party),
                cash: PLENTY,
                units: PLENTY,
            })
            .into();
        let mut agents = Vec::with_capacity(start.goals.len());
        for (trader, goal) in (FIRST..).map(Trader).zip(&start.goals) {
            openings.push(Opening {
                trader,
                cash: PLENTY,
                units: PLENTY,
            });
            agents.push(Agent {
                trader,
                goal: *goal,
                waits: [Vec::new(), Vec::new()],
                owes: 0,
                bought: 0,
                sold: 0,
                refused: 0,
            });
        }
        let mut book = Book::new();
        for command in MARKET.open(0, DATE, &openings) {
            if book.execute(&command) != Reply::default() {
                return Err(GameError::Book);
            }
        }
        let owing = |id| Account::new(id, MARKET.cell, MARKET.ledger(Side::Buy), account::EXTERNAL);
        let mut accounts = vec![owing(EARNED)];
        accounts.extend(agents.iter().map(|a| owing(owed(a.trader))));
        let now = book.clock();
        if book.execute(&Command::CreateAccounts { now, accounts }) != Reply::default() {
            return Err(GameError::Book);
        }

        let mut game = Game {
            rules,
            cap: day.cap(),
            tick: day.tick(),
            book,
            venue: Venue::new(MARKET),
            slots: vec![0; tape.slots.len()],
            played: tape.played,
            agents,
            step: 0,
            keys: 0,
            dice: start.seed,
            first: 0,
            last: 0,
            flow: [0; 2],
            closed: false,
            heard: tape.heard,
            lately: if tape.heard.last == 0 {
                VecDeque::new()
            } else {
                lately(listing, tape.played, start.at)
            },
            pushed: rules
                .reacts
                .map(|by| Pushed::new(by, tape.slots.len(), start.at.into())),
            start,
        };
        // Everybody who was waiting, oldest first, so that each has the
        // place in the queue it had.
        let mut there: Vec<(u64, usize)> = tape.slots.iter().copied().zip(0..).collect();
        there.sort_unstable();
        for (number, slot) in there {
            let Some(order) = tape.orders.get(number) else {
                continue;
            };
            let slot = u32::try_from(slot).map_err(|_| GameError::Start)?;
            let price = u32::try_from(order.price).map_err(|_| GameError::Start)?;
            game.put(slot, order.side, price, order.quantity)?;
        }
        game.first = game.middle();
        Ok(game)
    }

    /// The rules it is played by.
    #[must_use]
    pub const fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Where it began.
    #[must_use]
    pub const fn start(&self) -> &Start {
        &self.start
    }

    /// Whether it has had its last step.
    #[must_use]
    pub const fn over(&self) -> bool {
        self.closed
    }

    /// The book everything is settled in.
    #[must_use]
    pub const fn book(&self) -> &Book {
        &self.book
    }

    /// The market.
    #[must_use]
    pub const fn venue(&self) -> &Venue {
        &self.venue
    }

    /// A digest of the book: two games that end with the same one had the
    /// same trades, to the last unit.
    #[must_use]
    pub fn digest(&self) -> Digest {
        self.book.digest()
    }

    /// Whether the book adds up, the market agrees with it, and the fees
    /// owed are the fees earned.
    pub fn check(&self) -> Result<(), Unsound> {
        self.book.check().map_err(Unsound::Book)?;
        self.venue.check(&self.book).map_err(Unsound::Market)?;
        let owed: i128 = self.agents.iter().map(|a| self.paid(a)).sum();
        if owed != self.holds(EARNED) {
            return Err(Unsound::Fees);
        }
        Ok(())
    }

    /// Plays one step. `moves` has [`ACTION`] numbers for each agent.
    pub fn step(&mut self, day: &Day, moves: &[i64]) -> Result<(), GameError> {
        if self.closed {
            return Err(GameError::Over);
        }
        let read: Option<Vec<Move>> = moves.chunks(ACTION).map(Move::read).collect();
        let moves = read
            .filter(|m| m.len() == self.agents.len())
            .ok_or(GameError::Move)?;
        let listing = day
            .listings()
            .get(self.start.listing)
            .ok_or(GameError::Start)?;

        self.flow = [0; 2];
        for agent in &mut self.agents {
            (agent.bought, agent.sold) = (0, 0);
        }
        for who in self.sequence() {
            self.settle(who, &moves[who])?;
        }
        self.react(self.now(listing))?;

        self.step += 1;
        let until = match self.rules.pace {
            Pace::Millis(_) => self.now(listing),
            Pace::Acts(_) => u64::MAX,
        };
        let most = match self.rules.pace {
            Pace::Millis(_) => usize::MAX,
            Pace::Acts(n) => index(n),
        };
        for moved in listing.acts.iter().skip(self.played).take(most) {
            if u64::from(moved.at) >= until {
                break;
            }
            if let Act::Heard { price } = moved.act {
                self.heard.hear(moved.at, listing.opens, price);
                self.lately.push_back((moved.at, price));
                let then = moved.at.saturating_sub(SECOND);
                while self.lately.get(1).is_some_and(|(at, _)| *at <= then) {
                    self.lately.pop_front();
                }
            }
            self.act(&moved.act)?;
            self.played += 1;
        }

        if self.step == self.rules.steps {
            for who in 0..self.agents.len() {
                self.withdraw(who, Side::Buy, 0)?;
                self.withdraw(who, Side::Sell, 0)?;
            }
            for who in self.sequence() {
                self.close(who);
            }
            self.closed = true;
        }
        self.charge()
    }

    /// The time it is in the recording, after the steps so far.
    fn now(&self, listing: &Listing) -> u64 {
        match self.rules.pace {
            Pace::Millis(n) => u64::from(self.start.at) + u64::from(n) * u64::from(self.step),
            Pace::Acts(_) => {
                let last = self.played.checked_sub(1);
                let last = last.and_then(|n| listing.acts.get(n));
                last.map_or(self.start.at, |m| m.at.max(self.start.at))
                    .into()
            }
        }
    }

    /// The agents in the sequence they move this time.
    fn sequence(&mut self) -> Vec<usize> {
        let mut who: Vec<usize> = (0..self.agents.len()).collect();
        for i in (1..who.len()).rev() {
            let below = u64::try_from(i).unwrap_or(0) + 1;
            let j = usize::try_from(roll(&mut self.dice) % below).unwrap_or(0);
            who.swap(i, j);
        }
        who
    }

    /// Sends one order to the market and notes who traded.
    fn send(
        &mut self,
        trader: Trader,
        side: Side,
        price: u64,
        quantity: u64,
        kind: Kind,
    ) -> Result<Accepted, Refusal> {
        self.keys += 1;
        let place = Place {
            trader,
            key: self.keys,
            side,
            price,
            quantity,
            kind,
        };
        let done = sure(self.venue.place(&mut self.book, 0, DATE, &place))?;
        for trade in &done.trades {
            self.last = trade.price;
            self.flow[at(side)] += trade.quantity;
            for (party, bought) in [(trade.buyer, true), (trade.seller, false)] {
                let Some(agent) = agent(&mut self.agents, party) else {
                    continue;
                };
                let rate = if party == trader {
                    self.rules.fee.taker
                } else {
                    self.rules.fee.maker
                };
                let fee = &self.rules.fee;
                agent.owes += fee.on(rate, trade.price, trade.quantity, self.cap);
                let mut net = whole(trade.quantity);
                if bought {
                    agent.bought += trade.quantity;
                } else {
                    agent.sold += trade.quantity;
                    net = -net;
                }
                if let Some(pushed) = &mut self.pushed {
                    pushed.new += net;
                }
            }
        }
        Ok(done)
    }

    /// Plays one recorded act.
    fn act(&mut self, act: &Act) -> Result<(), GameError> {
        let wrong = GameError::Market;
        match *act {
            Act::Rest {
                slot,
                side,
                price,
                quantity,
            } => self.put(slot, side, price, quantity.into())?,
            Act::Take {
                side,
                price,
                quantity,
            } => {
                let last = i64::from(self.cap) - 1;
                let price = self.moved(price).clamp(1, last).unsigned_abs();
                let mut left = u64::from(quantity);
                let kind = Kind::ImmediateOrCancel;
                // One order meets only so many others. The recorded one may
                // have met more.
                while left > 0 {
                    let done = self.send(Trader(TAKERS), side, price, left, kind);
                    let done = done.map_err(wrong)?;
                    left = done.stop.map_or(0, |_| done.dropped);
                }
            }
            Act::Gone { slot } => {
                self.forget(slot);
                let number = std::mem::take(&mut self.slots[index(slot)]);
                if let Some(order) = self.venue.orders().get(number) {
                    let trader = Trader(order.party);
                    self.cancel(trader, number)?;
                }
            }
            Act::Heard { .. } => {}
        }
        Ok(())
    }

    fn cancel(&mut self, trader: Trader, number: u64) -> Result<Order, GameError> {
        sure(self.venue.cancel(&mut self.book, 0, DATE, trader, number)).map_err(GameError::Market)
    }

    /// Makes an agent's waiting orders what its move asks for. An order
    /// that is where it should be already keeps its place in the queue.
    fn settle(&mut self, who: usize, wants: &Move) -> Result<(), GameError> {
        // Both sides give way before either comes in, so that an agent
        // which moves up does not meet the order it is moving.
        let mut comes = [None; 2];
        let mut quotes = [(Side::Buy, wants.bid), (Side::Sell, wants.ask)].map(|(side, quote)| {
            let quantity = quote.quantity.min(self.room(who, side)).max(0);
            let quantity = u64::try_from(quantity).ok().filter(|q| *q > 0);
            let price = self.price(who, side, quote.better, wants.takes);
            (side, price.zip(quantity))
        });
        // An agent whose own two orders would meet has asked for more of a
        // narrow spread than there is: both give way alike until they fit.
        if let ([(_, Some((bid, _))), (_, Some((ask, _)))], false) = (&mut quotes, wants.takes) {
            let tick = u64::from(self.tick);
            let back = (*bid + tick).saturating_sub(*ask).div_ceil(2 * tick) * tick;
            (*bid, *ask) = (bid.saturating_sub(back), *ask + back);
        }
        for (side, quote) in quotes {
            // Given way to a price there is none of: nothing is quoted.
            let on = tick_range(self.cap, self.tick);
            let Some((price, quantity)) = quote.filter(|(p, _)| on.contains(p)) else {
                self.withdraw(who, side, 0)?;
                continue;
            };
            let [there, _, _] = self.waits(&self.agents[who], side);
            let stays = u64::try_from(there).ok() == Some(price);
            // Too much, or at another price: the newest go, down to what
            // is wanted, and what then is missing comes in at the back.
            let left = self.withdraw(who, side, if stays { quantity } else { 0 })?;
            if quantity > left {
                comes[at(side)] = Some((price, quantity - left));
            }
        }
        for side in [Side::Buy, Side::Sell] {
            let Some((price, quantity)) = comes[at(side)] else {
                continue;
            };
            let trader = self.agents[who].trader;
            match self.send(trader, side, price, quantity, Kind::Limit) {
                Ok(done) if done.resting > 0 => {
                    self.agents[who].waits[at(side)].push(done.number);
                }
                Ok(_) => {}
                Err(_) => self.agents[who].refused += 1,
            }
        }
        Ok(())
    }

    /// Cancels an agent's newest orders on `side` until no more than
    /// `most` waits, and says how much still does.
    fn withdraw(&mut self, who: usize, side: Side, most: u64) -> Result<u64, GameError> {
        let mut waits = std::mem::take(&mut self.agents[who].waits[at(side)]);
        let left = |game: &Game, number: &u64| {
            let order = game.venue.orders().get(*number);
            order.map_or(0, |o| o.quantity)
        };
        waits.retain(|n| left(self, n) > 0);
        let mut total: u64 = waits.iter().map(|n| left(self, n)).sum();
        while total > most {
            let Some(number) = waits.pop() else { break };
            total -= self.cancel(self.agents[who].trader, number)?.quantity;
        }
        self.agents[who].waits[at(side)] = waits;
        Ok(total)
    }

    /// The price an agent's quote names, if there is anything to name it
    /// by: the best price of its side, or if nobody else is there, one
    /// tick from the best of the other.
    fn price(&self, who: usize, side: Side, better: i64, takes: bool) -> Option<u64> {
        let own = self.agents[who].trader.0;
        let best = |s: Side| {
            let mut others = self.venue.orders().waiting(s).filter(|o| o.party != own);
            others.next().map(|o| whole(o.price))
        };
        let (cap, tick) = (i64::from(self.cap), i64::from(self.tick));
        // Towards the other side.
        let on = match side {
            Side::Buy => tick,
            Side::Sell => -tick,
        };
        let across = best(side.opposite());
        // Prices of the recorded orders need not be on the agents' ticks;
        // an agent's own are, rounded away from the other side.
        let base = best(side).or(across.map(|a| a - on))?;
        let base = match side {
            Side::Buy => base.div_euclid(tick) * tick,
            Side::Sell => -(-base).div_euclid(tick) * tick,
        };
        let top = (cap - 1).div_euclid(tick) * tick;
        let mut price = base
            .saturating_add(better.saturating_mul(on))
            .clamp(tick, top);
        if let (false, Some(across)) = (takes, across) {
            price = match side {
                Side::Buy => price.min((across - 1).div_euclid(tick) * tick),
                Side::Sell => price.max((across.div_euclid(tick) + 1) * tick),
            };
        }
        // Held back to a price there is none of: nothing is quoted.
        let price = u64::try_from(price).ok()?;
        tick_range(self.cap, self.tick)
            .contains(&price)
            .then_some(price)
    }

    /// How much more an agent may buy, or sell, before it is as far from
    /// nothing and from its goal as the rules let it be.
    fn room(&self, who: usize, side: Side) -> i64 {
        let agent = &self.agents[who];
        let (hold, position) = (i64::from(self.rules.hold), self.position(agent));
        match side {
            Side::Buy => agent.goal.max(0) + hold - position,
            Side::Sell => position + hold - agent.goal.min(0),
        }
    }

    /// Trades an agent from where it is to its goal, at whatever prices
    /// there are. If the other side runs out, it stays where it is.
    fn close(&mut self, who: usize) {
        let agent = &self.agents[who];
        let (trader, off) = (agent.trader, agent.goal - self.position(agent));
        let side = if off > 0 { Side::Buy } else { Side::Sell };
        let price = match side {
            Side::Buy => u64::from(self.cap) - 1,
            Side::Sell => 1,
        };
        let mut left = off.unsigned_abs();
        while left > 0 {
            match self.send(trader, side, price, left, Kind::ImmediateOrCancel) {
                Ok(done) if !done.trades.is_empty() => left = done.dropped,
                Ok(_) => break,
                Err(_) => {
                    self.agents[who].refused += 1;
                    break;
                }
            }
        }
    }

    /// Writes the step's fees into the book.
    fn charge(&mut self) -> Result<(), GameError> {
        let mut transfers = Vec::new();
        for agent in &mut self.agents {
            let owes = std::mem::take(&mut agent.owes);
            if owes > 0 {
                self.keys += 1;
                let id = TransferId(CLERK << 64 | u128::from(self.keys));
                let ledger = MARKET.ledger(Side::Buy);
                let t = Transfer::new(id, owed(agent.trader), EARNED, owes, ledger, DATE);
                transfers.push(t.with_code(FEE));
            }
        }
        if transfers.is_empty() {
            return Ok(());
        }
        let now = self.book.clock();
        let done = self
            .book
            .execute(&Command::CreateTransfers { now, transfers });
        if done == Reply::default() {
            Ok(())
        } else {
            Err(GameError::Book)
        }
    }
}

/// The account in which an agent owes its fees. It may go below nothing,
/// so a fee is never what stops a trade.
const fn owed(trader: Trader) -> AccountId {
    AccountId(OWED | trader.0 as u128)
}

fn agent(agents: &mut [Agent], trader: Trader) -> Option<&mut Agent> {
    let at = trader.0.checked_sub(FIRST)?;
    agents.get_mut(usize::try_from(at).ok()?)
}
