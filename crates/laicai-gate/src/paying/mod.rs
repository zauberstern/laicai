//! A payment house: money that moves for good the moment it can, and
//! payments that wait together when it cannot.
//!
//! [`house`] keeps a house in a book. [`release`] says which of the payments
//! that wait can settle together, and proves that no more can. [`day`] adds
//! up what a day came to, and [`clock`] is how the house knows the time.

pub mod clock;
pub mod day;
pub mod house;
pub mod release;

pub use house::{
    Answer, Broken, Effects, Failed, House, Mark, Name, Needs, Order, Place, Refusal, Standing,
    Sum, Told, Waiting,
};
