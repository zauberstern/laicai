//! An MCP server that serves a client's books to agents under signed
//! capabilities: to one over stdio, or to many over HTTP.
//!
//! - The road of a call: [`http`], [`door`] (whose token is good), [`hub`] (a
//!   session per agent), [`rpc`], [`gateway`], [`guard`] and [`reply`].
//! - What agents see and what it is about: [`tools`] and [`world`].
//! - Over time: [`restart`] holds books and log to each other after a crash,
//!   [`past`] reads an earlier statement or answer back.
//! - Before others' servers: [`proxy`].
//! - For the office itself: [`holdings`], [`payments`], [`pairing`],
//!   [`netting`] and [`paying`].
//! - For whoever runs it: [`fields`] reads files that people write,
//!   [`metrics`] counts.

pub mod bank;
pub mod door;
pub mod fields;
pub mod filings;
pub mod gateway;
pub mod guard;
pub mod holder;
pub mod holdings;
pub mod http;
pub mod hub;
pub mod iban;
pub mod metrics;
pub mod netting;
pub mod office;
pub mod pairing;
pub mod past;
pub mod paying;
pub mod payments;
pub mod prices;
pub mod proxy;
pub mod quorum;
pub mod reply;
pub mod restart;
pub mod rpc;
pub mod securities;
pub mod tools;
pub mod trail;
pub mod wait;
pub mod world;

pub use laicai_lens::{cuts, fund, odds};

pub use gateway::{
    Filed, Gateway, Keys, NotResumed, Priced, Received, Refusal, Session, Taken, verify_result,
};
pub use hub::Hub;
pub use metrics::Metrics;
pub use rpc::{Host, Logins, Standing};
pub use world::{
    Annotation, Client, CurrencyHedge, Document, Guideline, History, Instrument, Mark,
    PrivateHolding, Valuation, World,
};
