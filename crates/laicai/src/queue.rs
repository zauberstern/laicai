//! Who is next at the books.
//!
//! Everybody waits in a line of their own, and the books take one from each
//! line in turn. An agent with a thousand questions is a thousand deep in
//! its own line, and the next agent's only question is second to be asked.
//! In one line for all it would be last, and an agent would only have to ask
//! a lot to keep the others waiting.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laicai_core::Digest;
use laicai_wire::wait::Wait;

/// The lines, one for each that anybody stands in.
#[derive(Debug)]
pub(crate) struct Queue<T> {
    lines: Mutex<Lines<T>>,
    /// How many wait altogether, to look at without the lock.
    waiting: AtomicUsize,
    more: Condvar,
}

#[derive(Debug)]
struct Lines<T> {
    of: BTreeMap<Digest, VecDeque<T>>,
    /// Whose line is next. Each line that is not empty is here once.
    turns: VecDeque<Digest>,
    closed: bool,
}

impl<T> Default for Queue<T> {
    fn default() -> Queue<T> {
        Queue {
            lines: Mutex::new(Lines {
                of: BTreeMap::new(),
                turns: VecDeque::new(),
                closed: false,
            }),
            waiting: AtomicUsize::new(0),
            more: Condvar::new(),
        }
    }
}

impl<T> Queue<T> {
    fn lock(&self) -> MutexGuard<'_, Lines<T>> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts `next` at the end of the line of `who`.
    pub(crate) fn push(&self, who: Digest, next: T) {
        let mut lines = self.lock();
        let Lines { of, turns, .. } = &mut *lines;
        let line = of.entry(who).or_default();
        if line.is_empty() {
            turns.push_back(who);
        }
        line.push_back(next);
        self.waiting.fetch_add(1, Ordering::Relaxed);
        drop(lines);
        self.more.notify_one();
    }

    /// The next one and whose it is, if anybody waits.
    pub(crate) fn try_next(&self) -> Option<(Digest, T)> {
        if self.waiting.load(Ordering::Relaxed) == 0 {
            return None;
        }
        self.take(&mut self.lock())
    }

    /// The next one and whose it is, as soon as there is one; `None` when
    /// the queue is closed and empty.
    pub(crate) fn next(&self, wait: &mut Wait<'_>) -> Option<(Digest, T)> {
        wait.until(
            &mut (),
            |()| self.try_next().map(Some),
            |()| {
                let mut lines = self.lock();
                loop {
                    if let Some(next) = self.take(&mut lines) {
                        return Some(next);
                    }
                    if lines.closed {
                        return None;
                    }
                    lines = self
                        .more
                        .wait(lines)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            },
        )
    }

    /// Whoever waits is still served, and then nobody.
    #[cfg(test)]
    pub(crate) fn close(&self) {
        self.lock().closed = true;
        self.more.notify_all();
    }

    fn take(&self, lines: &mut Lines<T>) -> Option<(Digest, T)> {
        let who = lines.turns.pop_front()?;
        let line = lines.of.get_mut(&who)?;
        let next = line.pop_front()?;
        if line.is_empty() {
            lines.of.remove(&who);
        } else {
            lines.turns.push_back(who);
        }
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        Some((who, next))
    }
}

/// How many requests each agent has in the server at the moment.
#[derive(Debug, Default)]
pub(crate) struct Crowd {
    of: Mutex<BTreeMap<Digest, Mine>>,
}

#[derive(Debug, Default)]
struct Mine {
    inside: usize,
    /// Who waits for a place. The last one out forgets the agent.
    outside: usize,
    left: Arc<Condvar>,
}

/// A place in the [`Crowd`], given up when dropped.
#[derive(Debug)]
pub(crate) struct Place<'a> {
    crowd: &'a Crowd,
    who: Digest,
}

impl Crowd {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<Digest, Mine>> {
        self.of.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for one more request of `who`, if they have fewer than `most`.
    pub(crate) fn join(&self, who: Digest, most: usize) -> Option<Place<'_>> {
        let mut of = self.lock();
        let mine = of.entry(who).or_default();
        // Whoever has waited goes first, or nearly: they are being woken.
        (mine.inside < most).then(|| {
            mine.inside += 1;
            Place { crowd: self, who }
        })
    }

    /// [`Self::join`], waiting for a place if there is none.
    pub(crate) fn wait(&self, who: Digest, most: usize, patience: Duration) -> Option<Place<'_>> {
        let mut of = self.lock();
        let mine = of.entry(who).or_default();
        mine.outside += 1;
        let left = Arc::clone(&mine.left);
        let full = |of: &mut BTreeMap<Digest, Mine>| of.entry(who).or_default().inside >= most;
        let (mut of, _) = left
            .wait_timeout_while(of, patience, full)
            .unwrap_or_else(PoisonError::into_inner);
        let mine = of.entry(who).or_default();
        mine.outside -= 1;
        let place = (mine.inside < most).then(|| {
            mine.inside += 1;
            Place { crowd: self, who }
        });
        Crowd::forget(&mut of, who);
        place
    }

    fn forget(of: &mut BTreeMap<Digest, Mine>, who: Digest) {
        if (of.get(&who)).is_some_and(|mine| mine.inside == 0 && mine.outside == 0) {
            of.remove(&who);
        }
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut of = self.crowd.lock();
        if let Some(mine) = of.get_mut(&self.who) {
            mine.inside -= 1;
            if mine.outside > 0 {
                mine.left.notify_one();
            }
        }
        Crowd::forget(&mut of, self.who);
    }
}

#[cfg(test)]
mod tests {
    use laicai_wire::wait::Watchers;

    use super::*;

    const A: Digest = Digest([1; 32]);
    const B: Digest = Digest([2; 32]);
    const C: Digest = Digest([3; 32]);

    #[test]
    fn everybody_has_a_turn_and_nobody_overtakes_themselves() {
        let queue = Queue::default();
        for n in 0..4 {
            queue.push(A, n);
        }
        assert_eq!(queue.try_next(), Some((A, 0)));
        queue.push(B, 10);
        queue.push(B, 11);
        queue.push(C, 20);
        let rest: Vec<_> = std::iter::from_fn(|| queue.try_next()).collect();
        let expected = [(A, 1), (B, 10), (C, 20), (A, 2), (B, 11), (A, 3)];
        assert_eq!(rest, expected);
        assert!(queue.lock().of.is_empty() && queue.lock().turns.is_empty());
    }

    #[test]
    fn whoever_waits_is_woken_and_a_closed_queue_is_emptied_first() {
        let queue = Queue::default();
        let all = Watchers::new(1);
        std::thread::scope(|scope| {
            let taken = scope.spawn(|| {
                let mut wait = Wait::new(&all);
                let mut taken = 0;
                while queue.next(&mut wait).is_some() {
                    taken += 1;
                }
                taken
            });
            for who in [A, B, C] {
                let queue = &queue;
                scope.spawn(move || (0..500).for_each(|n| queue.push(who, n)));
            }
            while queue.waiting.load(Ordering::Relaxed) > 0 {
                std::thread::yield_now();
            }
            queue.push(A, 1);
            // The three may not be done; they are before the scope is.
            std::thread::sleep(Duration::from_millis(50));
            queue.close();
            assert_eq!(taken.join().unwrap(), 1501);
        });
    }

    #[test]
    fn a_place_is_given_back() {
        let crowd = Crowd::default();
        let two = (crowd.join(A, 2), crowd.join(A, 2));
        assert!(two.0.is_some() && two.1.is_some());
        assert!(crowd.join(A, 2).is_none());
        assert!(crowd.join(B, 2).is_some());
        let brief = Duration::from_millis(20);
        assert!(crowd.wait(A, 2, brief).is_none(), "nobody left");
        std::thread::scope(|scope| {
            let patient = scope.spawn(|| crowd.wait(A, 2, Duration::from_secs(60)).is_some());
            while crowd.lock()[&A].outside == 0 {
                std::thread::yield_now();
            }
            drop(two);
            assert!(patient.join().unwrap());
        });
        assert!(crowd.join(A, 1).is_some());
        assert!(crowd.lock().is_empty(), "nobody is remembered for nothing");
    }
}
