//! Between "the agent thinks this should be booked" and "the ledger says so".
//! Only [`check`] makes a [`Checked`], only a `Checked` a [`Reserved`], and
//! only a `Reserved` can be approved.

pub mod chart;
mod event;
mod gate;
pub mod netting;
pub mod paying;

pub use event::Event;
pub use gate::{
    Checked, Config, Denied, Doubt, Finding, NotTried, Proposal, Refused, Reserved, Route, Second,
    Security, Trial, approve, check, release, split, still_open,
};
