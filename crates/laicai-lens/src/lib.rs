//! The lens: what a portfolio is *really* made of.
//!
//! Direct holdings say "12% in a global equity fund". The lens says "2.1% in
//! Apple, of which 0.4% through that fund, 1.2% held directly and 0.5%
//! through a bond fund". It does so exactly, in integers, and keeps the
//! answer current as trades post and funds rebalance without recomputing
//! the world each time.
//!
//! * [`graph`] validates the holdings graph, flattens every instrument to
//!   its issuer leaves, and brings that forward when a fund is corrected.
//!   Funds may hold each other: `ring` solves for them, exactly.
//! * [`batch`] is the vector kernel: the same holding of many portfolios
//!   side by side, in a loop the compiler turns into NEON or AVX2.
//! * [`many`] computes many portfolios at once across cores, with the same
//!   bytes out whatever the number of workers.
//! * [`view`] maintains per-cell exposures incrementally and plans each
//!   refresh by cost.
//! * [`mod@slice`] regroups issuer exposure by country, sector or currency,
//!   net of hedges, without losing the part nobody classified.
//! * [`chain`] keeps each client's daily values and the return linked
//!   from them, and brings both forward by what a change touches.
//! * [`estate`] consolidates across entities that own shares of each other.
//! * [`flow`] sends the most there is through a network for the least cost,
//!   and proves both; [`trace`], [`pair`] and [`fund`] are asked of it.
//! * [`fund`] says which account pays which bill, on which day, for the
//!   least money moved, or which bills cannot all be paid and by how much.
//! * [`groups`] finds the accounts that keep each other busy, and those
//!   whose absence would leave others with nothing between them.
//! * [`lean`] says how much of a portfolio goes through each fund.
//! * [`mandate`] checks investment guidelines, before a trade and after.
//! * [`names`] says whether two names are the same, close, or different.
//! * [`pair`] matches the lines of a statement to those of a book, and
//!   says which matches could not have been any other.
//! * [`pattern`] watches payments for shapes the office described itself.
//! * [`prices`] keeps what each security cost on each day a price was
//!   given, and never lets a later price stand in for an earlier day.
//! * [`private`] finds the internal rate of return of a holding that has
//!   no price, as two bounds the true rate lies between.
//! * [`rates`] finds the exchange rates that contradict each other.
//! * [`returns`] measures performance, time-weighted and money-weighted,
//!   with its rounding error bounded, and accounts for restatements.
//! * [`shapes`] keeps the payments of a sliding window and says which
//!   loops, spreads and gatherings the next one completes.
//! * [`trace`] bounds how much of what an account received can have come
//!   from others, and how much must have.

pub mod batch;
pub mod chain;
pub mod estate;
pub mod flow;
pub mod fund;
pub mod graph;
pub mod groups;
pub mod lean;
pub mod mandate;
pub mod many;
pub mod names;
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

pub use graph::{Graph, GraphError, Node, Reaches, Semiring, Sparse};
pub use view::{ChangeSet, CostModel, Exposures, FullReason, Holdings, Refresh, Strategy};
