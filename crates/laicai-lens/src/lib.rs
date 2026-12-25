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
//! * [`mandate`] checks investment guidelines, before a trade and after.
//! * [`prices`] keeps what each security cost on each day a price was
//!   given, and never lets a later price stand in for an earlier day.
//! * [`private`] finds the internal rate of return of a holding that has
//!   no price, as two bounds the true rate lies between.
//! * [`returns`] measures performance, time-weighted and money-weighted,
//!   with its rounding error bounded, and accounts for restatements.
//! * [`shapes`] keeps the payments of a sliding window and says which
//!   loops, spreads and gatherings the next one completes.

pub mod batch;
pub mod chain;
pub mod estate;
pub mod graph;
pub mod mandate;
pub mod many;
pub mod prices;
pub mod private;
pub mod returns;
mod ring;
pub mod shapes;
pub mod slice;
pub mod view;

pub use graph::{Graph, GraphError, Node, Reaches, Semiring, Sparse};
pub use view::{ChangeSet, CostModel, Exposures, FullReason, Holdings, Refresh, Strategy};
