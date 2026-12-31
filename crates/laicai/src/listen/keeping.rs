//! A thread that keeps one thing at a time, while whoever gave it goes on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use laicai_wire::wait::{Wait, Watchers};

use crate::threads::sync::mpsc::{Receiver, Sender, channel};
use crate::threads::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use crate::threads::{now, since, thread};

/// What the thread is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// It keeps the thing it was given.
    Keeping,
    /// The thing is kept, and it tells those who wait for that.
    Telling,
    Nothing,
}

#[derive(Debug)]
struct Desk<M> {
    at: At,
    /// What came of the last thing it kept.
    last: Option<M>,
    /// How long it took to keep that, and when all was done.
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
    /// Starts the thread. For each thing it does `keep`, then `tell` with what
    /// that leaves to tell, and calls `free` when it is no longer busy.
    pub(super) fn start<T>(
        mut keep: impl FnMut(F) -> (M, T) + Send + 'static,
        mut tell: impl FnMut(T) + Send + 'static,
        free: impl Fn() + Send + 'static,
        watchers: Arc<Watchers>,
    ) -> std::io::Result<Keeper<F, M>> {
        let (to, from) = channel();
        let desk = Arc::new((
            Mutex::new(Desk {
                at: At::Nothing,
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
                let (last, news) = keep(next);
                let took = since(began);
                lock(&shared).at = At::Telling;
                tell(news);
                let mut desk = lock(&shared);
                (desk.at, desk.last) = (At::Nothing, Some(last));
                (desk.took, desk.done) = (took, Some(now()));
                drop(desk);
                shared.1.notify_all();
                free();
            }
        })?;
        Ok(Keeper { to, desk })
    }

    /// What it is at.
    pub(super) fn at(&self) -> At {
        lock(&self.desk).at
    }

    /// Whether it still has something in hand.
    pub(super) fn is_busy(&self) -> bool {
        self.at() != At::Nothing
    }

    /// How long it took to keep the last thing.
    pub(super) fn took(&self) -> Duration {
        lock(&self.desk).took
    }

    /// How long ago it was done with that, if there was anything.
    pub(super) fn idle(&self) -> Option<Duration> {
        lock(&self.desk).done.map(since)
    }

    /// Gives it the next thing.
    ///
    /// # Panics
    ///
    /// If it is still busy, or the thread is gone.
    pub(super) fn hand_over(&mut self, next: F) {
        let at = std::mem::replace(&mut lock(&self.desk).at, At::Keeping);
        assert_eq!(at, At::Nothing, "one thing at a time");
        assert!(self.to.send(next).is_ok(), "the disk's thread has stopped");
    }

    /// Waits until it has nothing in hand. Returns what came of the last
    /// thing, unless somebody has asked before.
    pub(super) fn rest(&mut self) -> Option<M> {
        let mut desk = lock(&self.desk);
        while desk.at != At::Nothing {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::in_many_orders;

    #[test]
    fn it_says_when_a_thing_is_kept_and_when_everybody_is_told() {
        in_many_orders(300, || {
            let ((go_on, may), (told, news)) = (channel(), channel());
            let tell = move |n: u8| {
                told.send(n).unwrap();
                may.recv().unwrap();
            };
            let watchers = Arc::new(Watchers::new(1));
            let mut keeper = Keeper::start(|n: u8| (n, n + 1), tell, || (), watchers).unwrap();
            assert_eq!((keeper.at(), keeper.idle()), (At::Nothing, None));
            keeper.hand_over(1);
            assert!(keeper.is_busy());
            assert_eq!(news.recv(), Ok(2));
            assert_eq!(keeper.at(), At::Telling);
            go_on.send(()).unwrap();
            assert_eq!(keeper.rest(), Some(1));
            assert_eq!(keeper.at(), At::Nothing);
            assert!(keeper.idle().is_some());
        });
    }
}
