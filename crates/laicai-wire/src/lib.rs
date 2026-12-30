//! # laicai-wire
//!
//! The door agents knock on. An MCP server that serves a client's books to
//! an agent, through eleven tools, under one signed capability: to one agent
//! over stdio, or to many over HTTP.
//!
//! - [`world`]: the reference data and the book a gateway serves from.
//! - [`tools`]: the tool definitions agents see, pinned by digest.
//! - [`gateway`]: one session, and the single road every call takes.
//! - [`hub`]: a session per agent over one gateway, and the other vendors'
//!   servers those agents may reach.
//! - [`door`]: whose token is good, before anything else of theirs is read.
//! - [`reply`]: an answer on its way out, before and after its receipt.
//! - [`guard`]: minimisation, pseudonyms and the sensitive-string scrubber.
//! - [`restart`]: the books and the log, held to each other after a crash.
//! - [`past`]: an earlier statement read back, an earlier answer recomputed.
//! - [`payments`]: a file of payments, and the shapes each one completes.
//! - [`holdings`]: who is behind each entity, what a portfolio leans on, and
//!   exchange rates that contradict each other.
//! - [`pairing`]: a statement's lines matched to a book's, and what is left.
//! - [`rpc`]: JSON-RPC framing, bounded.
//! - [`proxy`]: the same log and scrubber in front of another vendor's server.
//! - [`netting`]: debts cancelled around loops, and the record of who said so.
//! - [`fields`]: files that people write, read without guessing.
//! - [`paying`]: a payment house, and the signed total of what is in it.
//! - [`http`]: the little of HTTP/1.1 that MCP needs, and no more.
//! - [`metrics`]: counters and a latency histogram for whoever is on call.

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
pub mod wait;
pub mod world;

pub use laicai_lens::fund;

pub use gateway::{Filed, Gateway, Keys, Priced, Received, Refusal, Session, Taken, verify_result};
pub use hub::Hub;
pub use metrics::Metrics;
pub use rpc::{Host, Logins, Standing};
pub use world::{
    Annotation, Client, CurrencyHedge, Document, Guideline, History, Instrument, Mark,
    PrivateHolding, Valuation, World,
};
