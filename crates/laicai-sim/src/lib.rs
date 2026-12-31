//! The whole of laicai, run as a function of a seed.
//!
//! [`mod@run`] drives an agent, a human, a clock and a disk over the office
//! of [`fixture`], with a payment `house` beside it and a [`vendor`]'s server
//! for the proxy, and checks the invariants after every tick. All chance
//! comes from [`rng`], or off a tape that says beforehand what is chosen. [`attacks`] mounts the threat model.

pub mod attacks;
mod camera;
pub mod fixture;
mod house;
pub mod rng;
pub mod run;
pub mod vendor;

pub use run::{Outcome, run, run_tape};
