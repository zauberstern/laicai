//! What a game is played by, and what an agent may do in it.

use core::fmt;

use laicai_book::Violation;

use super::Quote;
use super::reaction::Reacts;
use super::sight::fields;
use crate::venue::{Broken, Refusal};

/// How many numbers an agent's move is; see [`Move::read`].
pub const ACTION: usize = 5;

/// How long a step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// This many milliseconds of the recorded day.
    Millis(u32),
    /// This many recorded acts.
    Acts(u32),
}

/// What a trade costs, in millionths of size times price, rounded up; with
/// `curved`, as prediction markets do it, also times what is left of the cap
/// above the price, over the cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fee {
    /// For the order that arrived.
    pub taker: u32,
    /// For the order that was waiting.
    pub maker: u32,
    /// Whether the fee falls towards both ends of the price.
    pub curved: bool,
}

impl Fee {
    pub(super) fn on(&self, rate: u32, price: u64, quantity: u64, cap: u32) -> u128 {
        let paid = u128::from(price) * u128::from(quantity) * u128::from(rate);
        if self.curved {
            let left = u128::from(u64::from(cap).saturating_sub(price));
            (paid * left).div_ceil(1_000_000 * u128::from(cap))
        } else {
            paid.div_ceil(1_000_000)
        }
    }
}

/// What does not change from game to game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// How many agents share one market.
    pub agents: u32,
    /// How long a step is.
    pub pace: Pace,
    /// How many steps a game has.
    pub steps: u32,
    /// How many prices of each side an agent sees.
    pub depth: u32,
    /// How far an agent may be from nothing and from its goal, in size
    /// units.
    pub hold: u32,
    /// What trading costs an agent. The recorded orders pay nothing.
    pub fee: Fee,
    /// How the recorded orders answer what agents trade. Without it they do
    /// not.
    pub reacts: Option<Reacts>,
}

/// Where a game begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// Which market of the day.
    pub listing: usize,
    /// When, in milliseconds after the market's first act.
    pub at: u32,
    /// Who goes first when several agents move at once.
    pub seed: u64,
    /// How much each agent is to have bought by the end; below zero, sold.
    pub goals: Vec<i64>,
}

/// An agent's move for one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Move {
    pub(super) bid: Quote,
    pub(super) ask: Quote,
    /// Whether an order may trade on arriving. If not, a price that would
    /// is moved back to one that waits.
    pub(super) takes: bool,
}

impl Move {
    /// Reads a move from its five numbers: how many ticks better than the
    /// best bid to bid, how much, how many ticks better than the best offer
    /// to offer, how much, and whether it may trade on arriving (0 or 1).
    #[must_use]
    pub fn read(words: &[i64]) -> Option<Move> {
        let &[bid, bids, ask, asks, takes] = words else {
            return None;
        };
        let good = bids >= 0 && asks >= 0 && (0..=1).contains(&takes);
        good.then_some(Move {
            bid: Quote {
                better: bid,
                quantity: bids,
            },
            ask: Quote {
                better: ask,
                quantity: asks,
            },
            takes: takes == 1,
        })
    }
}

/// Why there is no game, or no more of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameError {
    /// The rules allow for no agents, no steps, steps of no length, or
    /// more of something than there is room for.
    Rules,
    /// The start names a market the day does not have, a time outside it,
    /// or not one goal for each agent.
    Start,
    /// The game has had all its steps.
    Over,
    /// Not one move for each agent, or a move no agent can make.
    Move,
    /// The market refused one of the recorded orders or a withdrawal,
    /// which it has no reason to. This is a defect.
    Market(Refusal),
    /// The book refused a fee or the opening of the game. This is a defect.
    Book,
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GameError::Rules => f.write_str("no game has these rules"),
            GameError::Start => f.write_str("no game can start there"),
            GameError::Over => f.write_str("the game is over; start another"),
            GameError::Move => f.write_str("not one move of five numbers for each agent"),
            GameError::Market(refusal) => {
                write!(f, "the market refused what it should not have: {refusal}")
            }
            GameError::Book => f.write_str("the book refused what it should not have"),
        }
    }
}

/// What is wrong with a game's books.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsound {
    /// The book does not add up.
    Book(Violation),
    /// The market and its book disagree.
    Market(Broken),
    /// The agents owe fees that nobody is owed, or the other way round.
    Fees,
}

/// The largest number of each thing that rules may ask for.
const MOST_AGENTS: u32 = 1_000;

const MOST_DEPTH: u32 = 100;

const MOST_STEPS: u32 = 1_000_000;

impl Rules {
    /// Whether there can be a game with these rules.
    #[must_use]
    pub const fn sound(&self) -> bool {
        let pace = match self.pace {
            Pace::Millis(n) | Pace::Acts(n) => n,
        };
        let answers = match self.reacts {
            Some(by) => by.for_ten > 0,
            None => true,
        };
        answers
            && self.agents > 0
            && self.agents <= MOST_AGENTS
            && pace > 0
            && self.steps > 0
            && self.steps <= MOST_STEPS
            && self.depth > 0
            && self.depth <= MOST_DEPTH
            && self.fee.taker <= 1_000_000
            && self.fee.maker <= 1_000_000
    }

    /// How many numbers one agent sees.
    #[must_use]
    pub fn sees(&self) -> usize {
        fields(self.depth).len()
    }
}
