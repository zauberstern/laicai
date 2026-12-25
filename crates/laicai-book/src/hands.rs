//! Threads that are there before there is something for them to do.
//!
//! Starting one takes about as long as reading a hundred kilobytes, and an
//! early answer has two short pieces of work for them, one after the other.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

type Job = Box<dyn FnOnce() + Send>;

/// The caller's own thread and some more, which end when this is dropped.
pub(crate) struct Hands {
    others: Vec<Sender<Job>>,
}

/// What is being shared out.
struct Work<T, F> {
    left: Mutex<std::iter::Enumerate<std::vec::IntoIter<T>>>,
    f: F,
}

impl<T, F> Work<T, F> {
    fn each<S: Default, U>(&self, mut done: impl FnMut((usize, U)))
    where
        F: Fn(&mut S, T) -> U,
    {
        let next = || {
            self.left
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
        };
        let mut own = S::default();
        while let Some((n, item)) = next() {
            done((n, (self.f)(&mut own, item)));
        }
    }
}

impl Hands {
    /// As many as `count`, the caller's own included. The first of the others
    /// starts the rest, so that the caller need not wait for that.
    pub(crate) fn new(count: usize) -> Hands {
        let (others, mut jobs): (_, Vec<_>) = (1..count).map(|_| channel()).unzip();
        if let Some(first) = jobs.pop() {
            std::thread::spawn(move || {
                for other in jobs {
                    std::thread::spawn(move || work(&other));
                }
                work(&first);
            });
        }
        Hands { others }
    }

    /// Does `f` to each, with something of a thread's own that it uses for
    /// one after the other, and returns what came out in order.
    pub(crate) fn share<S, T, U, F>(&self, items: Vec<T>, f: F) -> Vec<U>
    where
        S: Default,
        T: Send + 'static,
        U: Send + 'static,
        F: Fn(&mut S, T) -> U + Send + Sync + 'static,
    {
        let count = items.len();
        let (tell, told) = channel();
        let work = Arc::new(Work {
            left: Mutex::new(items.into_iter().enumerate()),
            f,
        });
        for other in self.others.iter().rev().take(count.saturating_sub(1)) {
            let (work, tell) = (work.clone(), tell.clone());
            // Nobody listens any more if it comes too late to find any left.
            let job = move || work.each(|done| drop(tell.send(done)));
            // One that is gone leaves its share to the others.
            let _ = other.send(Box::new(job));
        }
        let mut all = Vec::with_capacity(count);
        work.each(|done| all.push(done));
        drop(tell);
        while all.len() < count {
            all.push(
                told.recv()
                    .expect("a thread stops only if the work is wrong"),
            );
        }
        all.sort_unstable_by_key(|(n, _)| *n);
        all.into_iter().map(|(_, done)| done).collect()
    }
}

fn work(jobs: &Receiver<Job>) {
    for job in jobs {
        job();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shared_out_comes_back_once_and_in_order() {
        for count in 1..5 {
            let hands = Hands::new(count);
            for items in [0, 1, 3, 1_000] {
                let square = |own: &mut Vec<u64>, n: u64| {
                    own.push(n);
                    (n * n, own.is_sorted())
                };
                let all = hands.share((0..items).collect(), square);
                assert!(all.into_iter().eq((0..items).map(|n| (n * n, true))));
            }
        }
    }
}
