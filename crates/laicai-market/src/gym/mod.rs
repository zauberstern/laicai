//! A training ground: agents that trade among the orders of a recorded day,
//! in a real book.
//!
//! [`rebuild`] makes a [`day`] of what a venue publishes, a [`game`] plays
//! one market of it, and a [`hall`] many at once. Agents' orders go through
//! the same [`Venue`](crate::Venue) as the recorded ones, so they have a
//! place in the queue and settle in the book.
//!
//! The recorded orders do not react to the agents. That is the largest thing
//! a result from here leaves out.

pub mod day;
pub mod game;
pub mod hall;
pub mod rebuild;

pub use day::{Act, Day, DayError, Heard, Listing, Moved};
pub use game::{ACTION, Fee, Game, GameError, Move, Pace, Rules, Start, fields};
pub use hall::Hall;
