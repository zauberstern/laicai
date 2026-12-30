//! # laicai-sim
//!
//! The whole of laicai, run as a deterministic function of a seed.
//!
//! - [`attacks`]: every attack in the threat model, mounted.
//! - [`fixture`]: a fictional family office with two clients.
//! - `house`: a payment house beside the office, with forged orders and
//!   crashes of its own.
//! - [`rng`]: the one source of randomness.
//! - [`mod@run`]: the agent, the human, the clock and the disk, and the
//!   invariants checked after every tick.
//! - [`vendor`]: somebody else's MCP server, for the proxy to stand before.
//!
//! `laicai sim --seeds 1000` runs a thousand seeds; a failing seed prints
//! itself, and `laicai sim --seed <n>` replays it exactly.

pub mod attacks;
mod camera;
pub mod fixture;
mod house;
pub mod rng;
pub mod run;
pub mod vendor;

pub use run::{Outcome, run};
