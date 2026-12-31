//! Where this crate's threads, locks and channels come from.
//!
//! In the program that is the standard library. In the unit tests of this
//! crate it is Shuttle, which runs the threads one at a time and draws from a
//! seed whose turn it is. So a test sees many orders of events, the same ones
//! every time, and one that fails can be run again. What time it is, and who
//! has waited long enough, is drawn there too.

use std::time::{Duration, Instant};

use sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[cfg(test)]
pub(crate) use shuttle::{sync, thread};
#[cfg(not(test))]
pub(crate) use std::{sync, thread};

/// What time it is, for whoever decides something by it.
#[cfg(not(test))]
pub(crate) fn now() -> Instant {
    Instant::now()
}

/// In a test, up to half a millisecond after it was last asked. Shuttle runs
/// all threads of a test on one, so this clock is the test's own.
#[cfg(test)]
pub(crate) fn now() -> Instant {
    use shuttle::rand::Rng as _;
    std::thread_local! {
        static CLOCK: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
    }
    let step = shuttle::rand::thread_rng().gen_range(0..500);
    let now = CLOCK.get() + Duration::from_micros(step);
    CLOCK.set(now);
    now
}

/// How long ago that was.
pub(crate) fn since(then: Instant) -> Duration {
    now().saturating_duration_since(then)
}

/// Waits to be woken, but no longer than `most`.
#[cfg(not(test))]
pub(crate) fn wait_within<'a, T>(
    _: &'a Mutex<T>,
    woken: &Condvar,
    held: MutexGuard<'a, T>,
    most: Duration,
) -> MutexGuard<'a, T> {
    let held = woken.wait_timeout(held, most);
    held.unwrap_or_else(PoisonError::into_inner).0
}

/// Shuttle never lets the time run out. So whoever waits like this is woken
/// each time it is their turn, and looks how late it is.
#[cfg(test)]
pub(crate) fn wait_within<'a, T>(
    lock: &'a Mutex<T>,
    _: &Condvar,
    held: MutexGuard<'a, T>,
    _: Duration,
) -> MutexGuard<'a, T> {
    drop(held);
    thread::yield_now();
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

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
