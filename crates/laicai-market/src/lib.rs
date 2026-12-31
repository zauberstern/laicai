//! The market: people trading one instrument for one currency, settled in a
//! laicai book.
//!
//! [`orders`] knows who is waiting and works out what an arriving order would
//! do. [`venue`] settles it: a waiting order is an open reservation, a trade
//! one linked chain that the book takes whole or not at all. Everything the
//! order book needs is on the reservations, so a replayed journal gives it
//! back ([`Venue::rebuild`]), and the two cannot disagree after a crash.
//!
//! Around these, [`floor`] runs many instruments on a few threads,
//! [`tandem`] one instrument on two, [`gym`]
//! trains agents on recorded days, [`lag`] asks whether a slower market could
//! have been caught, and [`replay`] keeps a strategy's account through
//! recorded days.

pub mod floor;
pub mod gym;
pub mod lag;
pub mod orders;
pub mod replay;
pub mod tandem;
mod threads;
pub mod venue;

pub use orders::{ByNumber, Fill, Kind, Numbered, Order, Orders, Plan, Refused, Side, Stop};
pub use venue::{
    Accepted, Ahead, Books, Broken, MAX_FILLS, Market, Opening, Place, Refusal, Trade, Trader,
    Venue, code,
};
