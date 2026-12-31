//! A training ground: agents that trade among the orders of a recorded day,
//! in a real book.
//!
//! [`rebuild`] makes a [`day`] of what a venue publishes, [`measure`] says how
//! well it guesses, a [`game`] plays
//! one market of it, and a [`hall`] many at once. Agents' orders go through
//! the same [`Venue`](crate::Venue) as the recorded ones, so they have a
//! place in the queue and settle in the book.
//!
//! The recorded orders do not react to the agents unless
//! [`Rules::reacts`] says how. That is the largest thing a result from here
//! leaves out.

pub mod day;
pub mod game;
pub mod hall;
pub mod measure;
pub mod rebuild;

pub use day::{Act, Day, DayError, Heard, Listing, Moved};
pub use game::{ACTION, Fee, Game, GameError, Move, Pace, Reacts, Rules, Start, fields};
pub use hall::Hall;

/// The next number of a dice (splitmix64).
fn roll(dice: &mut u64) -> u64 {
    *dice = dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *dice;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
