//! Waiting for the next thing without going to sleep over it.
//!
//! A thread with nothing to do sleeps, and waking it costs more than most of
//! what it is woken for: the kernel has to be entered on both sides, and a
//! core that has gone idle takes its time to come back. An agent that sends
//! its next request as soon as it has the last answer pays that again and
//! again, for a pause of a few microseconds.
//!
//! So a thread that waits first watches for a moment, and sleeps only if
//! nothing came (Bos, *Rust Atomics and Locks*, ch. 9). That is worth a core
//! only while things do come close together, so it is done by whoever saw the
//! last wait end soon, by a few threads at a time, and not at all where there
//! are few cores. Between two looks the core is offered to anybody who has
//! work. What is waited for, and what is done with it, stays the same.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How long to watch, and the longest wait that counts as short.
const MOMENT: Duration = Duration::from_micros(200);
/// Cores below which nobody watches: they are needed for the work.
const FEW: usize = 4;
/// Threads that watch at a time, however many cores there are.
const MOST: usize = 8;

/// The threads of one server that are watching.
#[derive(Debug)]
pub struct Watchers {
    most: usize,
    now: AtomicUsize,
}

impl Watchers {
    /// For a machine with `cores` cores, of which up to half may be watching.
    #[must_use]
    pub const fn new(cores: usize) -> Watchers {
        let half = cores / 2;
        Watchers {
            most: match cores {
                0..FEW => 0,
                _ if half < MOST => half,
                _ => MOST,
            },
            now: AtomicUsize::new(0),
        }
    }

    /// For the machine this runs on.
    #[must_use]
    pub fn here() -> Watchers {
        Watchers::new(std::thread::available_parallelism().map_or(1, usize::from))
    }

    fn join(&self) -> Option<Watching<'_>> {
        let watching = Watching(self);
        // One too many leaves again at once.
        (self.now.fetch_add(1, Ordering::Relaxed) < self.most).then_some(watching)
    }
}

/// A place among the watchers, given up when dropped.
struct Watching<'a>(&'a Watchers);

impl Drop for Watching<'_> {
    fn drop(&mut self) {
        self.0.now.fetch_sub(1, Ordering::Relaxed);
    }
}

/// One thread's waits for one kind of thing.
#[derive(Debug)]
pub struct Wait<'a> {
    among: &'a Watchers,
    was_short: bool,
}

impl<'a> Wait<'a> {
    /// Begins by sleeping, until a wait turns out to have been short.
    pub const fn new(among: &'a Watchers) -> Wait<'a> {
        Wait {
            among,
            was_short: false,
        }
    }

    /// Begins by watching: what is waited for is on its way.
    pub const fn soon(among: &'a Watchers) -> Wait<'a> {
        Wait {
            among,
            was_short: true,
        }
    }

    /// Waits. `look` says at once whether what is waited for has come, and
    /// `sleep` returns when it has. `on` is both of their state.
    pub fn until<S, T>(
        &mut self,
        on: &mut S,
        mut look: impl FnMut(&mut S) -> Option<T>,
        sleep: impl FnOnce(&mut S) -> T,
    ) -> T {
        let began = Instant::now();
        let watching = self.was_short.then(|| self.among.join()).flatten();
        if watching.is_some() {
            while began.elapsed() < MOMENT {
                if let Some(found) = look(on) {
                    return found;
                }
                std::thread::yield_now();
            }
        }
        drop(watching);
        let found = sleep(on);
        self.was_short = began.elapsed() < MOMENT;
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_watches_on_a_small_machine_and_never_more_than_a_few() {
        for (cores, most) in [(0, 0), (1, 0), (3, 0), (4, 2), (12, 6), (128, 8)] {
            let all = Watchers::new(cores);
            let watching: Vec<_> = std::iter::from_fn(|| all.join()).collect();
            assert_eq!(watching.len(), most, "{cores} cores");
            drop(watching);
            assert_eq!(all.now.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn a_thread_watches_after_a_short_wait_and_sleeps_after_a_long_one() {
        let all = Watchers::new(4);
        let mut wait = Wait::new(&all);
        assert_eq!(
            wait.until(&mut (), |()| Some("seen"), |()| "woken"),
            "woken"
        );
        wait = Wait::soon(&all);
        assert_eq!(wait.until(&mut (), |()| Some("seen"), |()| "woken"), "seen");
        // Nothing comes while it watches, so it sleeps, and does so at once
        // the next time.
        assert_eq!(wait.until(&mut (), |()| None, |()| "woken"), "woken");
        assert_eq!(
            wait.until(&mut (), |()| Some("seen"), |()| "woken"),
            "woken"
        );
        assert_eq!(all.now.load(Ordering::Relaxed), 0);
    }
}
