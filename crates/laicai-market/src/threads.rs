//! Where this crate's threads, locks and channels come from.
//!
//! In the program that is the standard library. In the unit tests of this
//! crate it is Shuttle, which runs the threads one at a time and draws from a
//! seed whose turn it is. So a test sees many orders of events, the same ones
//! every time, and one that fails can be run again.

#[cfg(test)]
pub(crate) use shuttle::{sync, thread};
#[cfg(not(test))]
pub(crate) use std::{sync, thread};

/// Runs `test` with its threads in `orders` different orders. Each is as
/// likely as any other (Zhao, Wolff, Mathur and Roychoudhury, *Selectively
/// Uniform Concurrency Testing*, ASPLOS 2025). A deadlock is a failure too.
///
/// `SHUTTLE_RANDOM_SEED` draws others.
#[cfg(test)]
pub(crate) fn in_many_orders(orders: usize, test: impl Fn() + Send + Sync + 'static) {
    let scheduler = shuttle::scheduler::UrwRandomScheduler::new_from_seed(63, orders);
    shuttle::Runner::new(scheduler, shuttle::Config::default()).run(test);
}
