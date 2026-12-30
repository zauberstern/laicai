//! The market: people trading one instrument for one currency, settled in
//! a laicai book.
//!
//! Two parts, and only the second knows what money is. A third,
//! [`floor`], runs many instruments at once on a few threads.
//!
//! * [`orders`]: who is waiting to trade, at what price, in what order, and
//!   what an arriving order does to them. Best price first, and at one
//!   price whoever came first. It works a trade out ([`Orders::plan`])
//!   before anything changes, so that the books can be asked first.
//! * [`venue`]: the same orders as the book sees them. An order that is
//!   waiting is one open reservation: a buyer's cash or a seller's units,
//!   held. A trade settles the reservations it meets and moves cash one way
//!   and units the other, in one linked chain that the book takes whole or
//!   not at all.
//!
//! A third part, [`gym`], is a place to train agents: recorded days of
//! other people's orders played through a [`Venue`], with agents trading
//! among them.
//!
//! A fourth, [`lag`], asks of two recorded feeds whether the slower market
//! could have been caught.
//!
//! A fifth, [`replay`], keeps a strategy's account through recorded days, and
//! closes it when the book has no room for its margin.
//!
//! There is no second store. Everything the order book needs is on the
//! reservations themselves, so a book replayed from its journal gives the
//! order book back ([`Venue::rebuild`]), and the two cannot disagree after
//! a crash because only one of them was ever written down.
//!
//! Like the rest of laicai this is a function of what it is given: time is
//! an argument, there is no randomness, and every collection that is walked
//! is ordered.

pub mod floor;
pub mod gym;
pub mod lag;
pub mod orders;
pub mod replay;
pub mod venue;

pub use orders::{ByNumber, Fill, Kind, Numbered, Order, Orders, Plan, Refused, Side, Stop};
pub use venue::{
    Accepted, Ahead, Books, Broken, MAX_FILLS, Market, Opening, Place, Refusal, Trade, Trader,
    Venue, code,
};
