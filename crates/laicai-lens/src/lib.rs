//! The lens: what a portfolio is *really* made of, through every fund,
//! exactly, in integers.
//!
//! Holdings: [`graph`] flattens every instrument to its issuers (`ring`
//! solves funds that hold each other), [`view`] keeps the result current,
//! [`mod@slice`] regroups it by country, sector or currency, [`mandate`]
//! checks guidelines, [`lean`] says what goes through each fund, and
//! [`estate`] follows who owns whom.
//!
//! Worth: [`prices`], [`rates`], [`returns`], [`chain`] (daily values, kept
//! and brought forward) and [`private`] (holdings without a price).
//!
//! Payments: [`flow`] sends the most for the least cost and proves it;
//! [`trace`], [`pair`] and [`fund`] ask it who can have paid whom, which line
//! is which, and what pays which bill. [`shapes`], [`pattern`] and [`groups`]
//! find figures in who pays whom.
//!
//! Markets: [`cuts`] says who gives up what when an account cannot pay, and
//! [`odds`] finds prices of bets that contradict each other.
//!
//! [`names`] says whether two names are the same, close, or different.

pub mod chain;
pub mod cuts;
pub mod estate;
pub mod flow;
pub mod fund;
pub mod graph;
pub mod groups;
pub mod lean;
pub mod mandate;
pub mod names;
pub mod odds;
pub mod pair;
pub mod pattern;
pub mod prices;
pub mod private;
pub mod rates;
pub mod returns;
mod ring;
pub mod shapes;
pub mod slice;
pub mod trace;
pub mod view;

pub use graph::{Graph, GraphError, Node, Sparse};
pub use view::{ChangeSet, CostModel, Exposures, FullReason, Holdings, Refresh, Strategy};
