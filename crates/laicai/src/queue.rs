//! Who is next at the books. Every agent waits in a line of its own, and the
//! books take one from each in turn, so nobody keeps the others waiting by
//! asking a lot.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use laicai_core::Digest;
use laicai_wire::wait::Wait;

use crate::threads::sync::atomic::{AtomicUsize, Ordering};
use crate::threads::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use crate::threads::thread::{self, Thread};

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

    /// The next one and whose it is, or `None` once `busy` says no. Whoever
    /// makes it say no then calls [`Self::nudge`].
    pub(crate) fn next_while(
        &self,
        busy: impl Fn() -> bool,
        wait: &mut Wait<'_>,
    ) -> Option<(Digest, T)> {
        let look = |(): &mut ()| match self.try_next() {
            Some(next) => Some(Some(next)),
            None => (!busy()).then_some(None),
        };
        wait.until(&mut (), look, |()| {
            let mut lines = self.lock();
            loop {
                let next = self.take(&mut lines);
                if next.is_some() || !busy() {
                    return next;
                }
                lines = self
                    .more
                    .wait(lines)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        })
    }

    /// The next one and whose it is, if one comes within `patience`.
    pub(crate) fn next_within(&self, patience: Duration) -> Option<(Digest, T)> {
        let until = Instant::now() + patience;
        let mut lines = self.lock();
        loop {
            let next = self.take(&mut lines);
            let left = until.saturating_duration_since(Instant::now());
            if next.is_some() || left.is_zero() {
                return next;
            }
            let woken = self.more.wait_timeout(lines, left);
            lines = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Has whoever is in [`Self::next_while`] ask again.
    pub(crate) fn nudge(&self) {
        // Between asking and falling asleep they have the lock.
        drop(self.lock());
        self.more.notify_all();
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

/// What the requests in the server come to at the moment, each agent's and
/// all together, and who waits outside for there to be less. What a request
/// counts for is up to the caller.
#[derive(Debug)]
pub(crate) struct Crowd {
    room: Mutex<Inside>,
    /// The most one agent may have inside.
    each: usize,
    /// The most there may be inside altogether.
    all: usize,
}

#[derive(Debug, Default)]
struct Inside {
    of: BTreeMap<Digest, usize>,
    all: usize,
    outside: VecDeque<Outside>,
    next: u64,
}

#[derive(Debug)]
struct Outside {
    number: u64,
    who: Digest,
    size: usize,
    thread: Thread,
}

/// A place in the [`Crowd`], given up when dropped.
#[derive(Debug)]
pub(crate) struct Place<'a> {
    crowd: &'a Crowd,
    who: Digest,
    size: usize,
}

impl Crowd {
    pub(crate) fn new(each: usize, all: usize) -> Crowd {
        assert!(0 < each && each <= all);
        Crowd {
            room: Mutex::default(),
            each,
            all,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The most a request may count for, so that there is ever room for it.
    fn fits(&self, size: usize) -> usize {
        size.min(self.each)
    }

    /// A place for one more request of `who`, if there is room for it and
    /// nobody is waiting who comes first.
    pub(crate) fn join(&self, who: Digest, size: usize) -> Option<Place<'_>> {
        let size = self.fits(size);
        let mut inside = self.lock();
        let mine = inside.of.get(&who).copied().unwrap_or(0);
        // Whoever waits though their agent has room waits for room at all.
        let first = !inside.outside.iter().any(|other| {
            let theirs = inside.of.get(&other.who).copied().unwrap_or(0);
            other.who == who || theirs + other.size <= self.each
        });
        let room = mine + size <= self.each && inside.all + size <= self.all;
        (first && room).then(|| {
            inside.enter(who, size);
            Place {
                crowd: self,
                who,
                size,
            }
        })
    }

    /// [`Self::join`], waiting for a place if there is none. `None` when
    /// that takes longer than `patience`, or `wanted` says that nobody wants
    /// it any more. That is asked whenever the thread is unparked.
    pub(crate) fn wait(
        &self,
        who: Digest,
        size: usize,
        patience: Duration,
        wanted: impl Fn() -> bool,
    ) -> Option<Place<'_>> {
        let (size, until) = (self.fits(size), Instant::now() + patience);
        let mut inside = self.lock();
        let number = inside.next;
        inside.next += 1;
        inside.outside.push_back(Outside {
            number,
            who,
            size,
            thread: thread::current(),
        });
        self.let_in(&mut inside);
        drop(inside);
        loop {
            // Asked without the lock, which every request takes.
            let goes = !wanted();
            let mut inside = self.lock();
            let Some(at) = inside.outside.iter().position(|o| o.number == number) else {
                return Some(Place {
                    crowd: self,
                    who,
                    size,
                });
            };
            let left = until.saturating_duration_since(Instant::now());
            if goes || left.is_zero() {
                inside.outside.remove(at);
                // Somebody may have been waiting behind this one.
                self.let_in(&mut inside);
                return None;
            }
            drop(inside);
            thread::park_timeout(left);
        }
    }

    /// Lets in whoever there is room for, in the order they came. Nobody is
    /// let in before another of the same agent, nor in the place of one
    /// there is only not enough room for yet.
    fn let_in(&self, inside: &mut Inside) {
        let mut full = BTreeSet::new();
        let mut at = 0;
        while let Some(&Outside { who, size, .. }) = inside.outside.get(at) {
            let mine = inside.of.get(&who).copied().unwrap_or(0);
            if full.contains(&who) || mine + size > self.each {
                full.insert(who);
                at += 1;
                continue;
            }
            if inside.all + size > self.all {
                return;
            }
            let next = inside.outside.remove(at).expect("it was just there");
            inside.enter(who, size);
            next.thread.unpark();
        }
    }
}

impl Inside {
    fn enter(&mut self, who: Digest, size: usize) {
        *self.of.entry(who).or_default() += size;
        self.all += size;
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut inside = self.crowd.lock();
        inside.all -= self.size;
        if let Entry::Occupied(mut mine) = inside.of.entry(self.who) {
            *mine.get_mut() -= self.size;
            if *mine.get() == 0 {
                mine.remove();
            }
        }
        self.crowd.let_in(&mut inside);
    }
}

#[cfg(test)]
mod tests {
    use laicai_wire::wait::Watchers;

    use super::*;
    use crate::threads::in_many_orders;
    use crate::threads::sync::atomic::AtomicBool;

    const A: Digest = Digest([1; 32]);
    const B: Digest = Digest([2; 32]);
    const C: Digest = Digest([3; 32]);

    #[test]
    fn everybody_has_a_turn_and_nobody_overtakes_themselves() {
        in_many_orders(1, || {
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
        });
    }

    #[test]
    fn whoever_waits_is_woken_and_a_closed_queue_is_emptied_first() {
        in_many_orders(3_000, || {
            let queue = Queue::default();
            // Nobody watches, which would go by the clock.
            let all = Watchers::new(1);
            let taken = thread::scope(|scope| {
                let takers = [0, 1].map(|_| {
                    scope.spawn(|| {
                        let mut wait = Wait::new(&all);
                        std::iter::from_fn(|| queue.next(&mut wait)).collect::<Vec<_>>()
                    })
                });
                // One who looks now and then, and does not wait.
                let looks = scope.spawn(|| {
                    let looks = (0..3).filter_map(|_| {
                        thread::yield_now();
                        queue.try_next()
                    });
                    looks.collect::<Vec<_>>()
                });
                let givers = [A, B, C].map(|who| {
                    let queue = &queue;
                    scope.spawn(move || (0..3).for_each(|n| queue.push(who, n)))
                });
                for giver in givers {
                    giver.join().unwrap();
                }
                queue.close();
                let [one, two] = takers.map(|taker| taker.join().unwrap());
                [one, two, looks.join().unwrap()]
            });
            for one in &taken {
                for who in [A, B, C] {
                    let its = one.iter().filter(|(whose, _)| *whose == who);
                    assert!(its.is_sorted(), "nobody overtakes themselves");
                }
            }
            let mut all = taken.concat();
            all.sort_unstable();
            let given = [A, B, C].into_iter();
            let given = given.flat_map(|who| (0..3).map(move |n| (who, n)));
            assert!(all.into_iter().eq(given), "each is taken once");
            assert_eq!(queue.waiting.load(Ordering::Relaxed), 0);
        });
    }

    #[test]
    fn each_that_comes_wakes_somebody_who_sleeps() {
        in_many_orders(2_000, || {
            let queue = Queue::default();
            let all = Watchers::new(1);
            // Nobody closes it, so a taker who is not woken sleeps for good.
            thread::scope(|scope| {
                for _ in 0..2 {
                    scope.spawn(|| assert!(queue.next(&mut Wait::new(&all)).is_some()));
                }
                scope.spawn(|| (0..2).for_each(|n| queue.push(A, n)));
            });
        });
    }

    /// Longer than any test takes. The clock does not decide in these.
    const LONG: Duration = Duration::from_secs(600);

    /// Runs `then` while somebody of `who` waits for `size`, and says
    /// whether they got it.
    fn waits(crowd: &Crowd, who: Digest, size: usize, then: impl FnOnce()) -> bool {
        let before = crowd.lock().outside.len();
        thread::scope(|scope| {
            let patient = scope.spawn(|| crowd.wait(who, size, LONG, || true).is_some());
            while crowd.lock().outside.len() == before {
                thread::yield_now();
            }
            then();
            patient.join().unwrap()
        })
    }

    #[test]
    fn a_place_is_given_back() {
        in_many_orders(500, || {
            let crowd = Crowd::new(2, 100);
            let two = (crowd.join(A, 1), crowd.join(A, 1));
            assert!(two.0.is_some() && two.1.is_some());
            assert!(crowd.join(A, 1).is_none());
            assert!(crowd.join(B, 1).is_some());
            let late = crowd.wait(A, 1, Duration::ZERO, || true);
            assert!(late.is_none(), "nobody left");
            assert!(waits(&crowd, A, 1, || drop(two)));
            // What asks for more than there can be gets all there is.
            assert!(crowd.join(A, 1_000).is_some());
            let inside = crowd.lock();
            assert!(inside.of.is_empty(), "nobody is remembered for nothing");
            assert_eq!((inside.all, inside.outside.len()), (0, 0));
        });
    }

    #[test]
    fn there_is_room_for_so_much_altogether_and_the_large_are_not_overtaken() {
        in_many_orders(500, || {
            let crowd = Crowd::new(6, 10);
            let (six, three) = (crowd.join(A, 6).unwrap(), crowd.join(B, 3).unwrap());
            assert!(crowd.join(C, 2).is_none());
            let large = waits(&crowd, C, 5, || {
                // One of A's waits for A, and holds nobody up. C waits for room.
                assert!(crowd.join(B, 1).is_none(), "C was first");
                drop(three);
                assert!(crowd.join(B, 1).is_none(), "and still is");
                drop(six);
            });
            assert!(large);
            let six = crowd.join(A, 6).unwrap();
            let own = waits(&crowd, A, 1, || {
                assert!(crowd.join(B, 4).is_some());
                drop(six);
            });
            assert!(own);
        });
    }

    #[test]
    fn everybody_in_a_full_crowd_gets_in_and_never_too_many_at_once() {
        in_many_orders(3_000, || {
            let crowd = Crowd::new(2, 3);
            let inside = AtomicUsize::new(0);
            thread::scope(|scope| {
                for (who, size) in [(A, 2), (A, 1), (B, 2), (C, 1)] {
                    let (crowd, inside) = (&crowd, &inside);
                    scope.spawn(move || {
                        let place = crowd.wait(who, size, LONG, || true).unwrap();
                        assert!(inside.fetch_add(size, Ordering::SeqCst) + size <= 3);
                        thread::yield_now();
                        inside.fetch_sub(size, Ordering::SeqCst);
                        drop(place);
                    });
                }
            });
            let left = crowd.lock();
            assert!(left.of.is_empty() && left.outside.is_empty() && left.all == 0);
        });
    }

    #[test]
    fn whoever_gives_up_lets_in_those_behind() {
        in_many_orders(1_000, || {
            let crowd = Crowd::new(3, 3);
            let _one = crowd.join(A, 1).unwrap();
            let wanted = AtomicBool::new(true);
            thread::scope(|scope| {
                let (crowd, wanted) = (&crowd, &wanted);
                let large = scope.spawn(move || {
                    let wanted = || wanted.load(Ordering::SeqCst);
                    crowd.wait(B, 3, LONG, wanted).is_some()
                });
                while crowd.lock().outside.is_empty() {
                    thread::yield_now();
                }
                let small = scope.spawn(|| crowd.wait(C, 1, LONG, || true).is_some());
                wanted.store(false, Ordering::SeqCst);
                large.thread().unpark();
                assert!(!large.join().unwrap());
                assert!(small.join().unwrap());
            });
        });
    }

    #[test]
    fn who_is_no_longer_wanted_stops_waiting_at_once() {
        in_many_orders(1_000, || {
            let crowd = Crowd::new(1, 1);
            let one = crowd.join(A, 1).unwrap();
            let wanted = AtomicBool::new(true);
            thread::scope(|scope| {
                let wanted = &wanted;
                let waiting = scope.spawn(|| {
                    let wanted = || wanted.load(Ordering::SeqCst);
                    crowd.wait(B, 1, LONG, wanted).is_some()
                });
                wanted.store(false, Ordering::SeqCst);
                waiting.thread().unpark();
                assert!(!waiting.join().unwrap());
            });
            assert!(crowd.lock().outside.is_empty());
            drop(one);
        });
    }
}
