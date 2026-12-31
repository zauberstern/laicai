//! A thread that keeps one thing at a time, while whoever gave it goes on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use laicai_wire::wait::{Wait, Watchers};

use crate::threads::sync::mpsc::{Receiver, Sender, channel};
use crate::threads::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use crate::threads::{now, since, thread};

/// What the thread is at.
#[derive(Debug)]
struct Desk<M> {
    busy: bool,
    /// What came of the last thing it kept.
    last: Option<M>,
    /// How long that took, and when it was done.
    took: Duration,
    done: Option<Instant>,
}

type Shared<M> = Arc<(Mutex<Desk<M>>, Condvar)>;

/// The other side of the thread. It has at most one thing in hand, so what it
/// keeps is on the disk in the order it was given.
#[derive(Debug)]
pub(super) struct Keeper<F, M> {
    to: Sender<F>,
    desk: Shared<M>,
}

fn lock<M>(desk: &Shared<M>) -> MutexGuard<'_, Desk<M>> {
    desk.0.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<F: Send + 'static, M: Send + 'static> Keeper<F, M> {
    /// Starts the thread. It does `keep` for each thing, and calls `free`
    /// after it when it is no longer busy.
    pub(super) fn start(
        mut keep: impl FnMut(F) -> M + Send + 'static,
        free: impl Fn() + Send + 'static,
        watchers: Arc<Watchers>,
    ) -> std::io::Result<Keeper<F, M>> {
        let (to, from) = channel();
        let desk = Arc::new((
            Mutex::new(Desk {
                busy: false,
                last: None,
                took: Duration::ZERO,
                done: None,
            }),
            Condvar::new(),
        ));
        let shared = Arc::clone(&desk);
        thread::Builder::new().name("disk".into()).spawn(move || {
            let mut wait = Wait::new(&watchers);
            while let Some(next) = received(&from, &mut wait) {
                let began = now();
                let last = keep(next);
                let mut desk = lock(&shared);
                (desk.busy, desk.last) = (false, Some(last));
                (desk.took, desk.done) = (since(began), Some(now()));
                drop(desk);
                shared.1.notify_all();
                free();
            }
        })?;
        Ok(Keeper { to, desk })
    }

    /// Whether it still has something in hand.
    pub(super) fn is_busy(&self) -> bool {
        lock(&self.desk).busy
    }

    /// How long the last thing took.
    pub(super) fn took(&self) -> Duration {
        lock(&self.desk).took
    }

    /// How long ago that was done, if there was anything.
    pub(super) fn idle(&self) -> Option<Duration> {
        lock(&self.desk).done.map(since)
    }

    /// Gives it the next thing.
    ///
    /// # Panics
    ///
    /// If it is still busy, or the thread is gone.
    pub(super) fn hand_over(&mut self, next: F) {
        let busy = std::mem::replace(&mut lock(&self.desk).busy, true);
        assert!(!busy, "one thing at a time");
        assert!(self.to.send(next).is_ok(), "the disk's thread has stopped");
    }

    /// Waits until it has nothing in hand. Returns what came of the last
    /// thing, unless somebody has asked before.
    pub(super) fn rest(&mut self) -> Option<M> {
        let mut desk = lock(&self.desk);
        while desk.busy {
            let woken = self.desk.1.wait(desk);
            desk = woken.unwrap_or_else(PoisonError::into_inner);
        }
        desk.last.take()
    }
}

fn received<F>(from: &Receiver<F>, wait: &mut Wait<'_>) -> Option<F> {
    let look = |(): &mut ()| from.try_recv().ok().map(Some);
    wait.until(&mut (), look, |()| from.recv().ok())
}
