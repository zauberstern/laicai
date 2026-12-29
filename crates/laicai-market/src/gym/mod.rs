//! A training ground: agents that trade among the orders of a recorded
//! day, in a real book.
//!
//! * [`day`]: a recorded day. Markets, and in each the orders that came,
//!   traded and went, in the sequence they did.
//! * [`rebuild`]: how such a day is made from what a venue publishes: how
//!   much waits at each price, and which trades there were.
//! * [`game`]: one agent, or several, in one market of a day. The recorded
//!   orders and the agents' go through the same [`Venue`](crate::Venue),
//!   so an agent's order has a place in the queue, a trade settles in the
//!   book, and what an agent has made is what its accounts say.
//! * [`hall`]: many games at once, on several threads.
//!
//! The recorded orders do not react to the agents. They are what people
//! did when the agents were not there, and that is the largest thing a
//! result from here leaves out.
//!
//! Everything is an integer and a function of what it is given: a game is
//! its day, its rules, its start and what its agents did.

pub mod day;
pub mod game;
pub mod hall;
pub mod rebuild;

pub use day::{Act, Day, DayError, Heard, Listing, Moved};
pub use game::{ACTION, Fee, Game, GameError, Move, Pace, Rules, Start, fields};
pub use hall::Hall;
