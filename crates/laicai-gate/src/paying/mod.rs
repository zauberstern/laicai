//! A payment house: money moves for good the moment it can, and payments wait
//! together when it cannot.
//!
//! [`house`] keeps it in a book, [`release`] says which waiting payments can
//! settle together and proves that no more can, [`day`] adds up a day, and
//! [`clock`] is how it knows the time.

mod ceiling;
pub mod clock;
pub mod day;
pub mod house;
pub mod release;

pub use house::{
    Answer, Broken, Effects, Failed, House, Mark, Name, Needs, Order, Place, Refusal, Standing,
    Sum, Told, Waiting,
};
