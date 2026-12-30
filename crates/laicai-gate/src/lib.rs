//! # laicai-gate
//!
//! Between "the agent thinks this dividend should be booked" and "the ledger
//! says so" stands this crate. It turns a proposal into transfers, checks
//! them against the accounting invariants and the book as it stands, and
//! either refuses with every reason at once or reserves the booking for a
//! human to post. The types make the order unskippable: only [`check`] makes
//! a [`Checked`], only a `Checked` makes a [`Reserved`], and only a
//! `Reserved` can be approved.

pub mod chart;
mod event;
mod gate;
pub mod netting;
pub mod paying;

pub use event::Event;
pub use gate::{
    Checked, Config, Denied, Doubt, Finding, Proposal, Refused, Reserved, Route, Second, Security,
    approve, check, release, split, still_open,
};
