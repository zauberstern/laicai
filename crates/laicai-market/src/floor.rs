//! Many instruments, a few threads. A desk is one instrument, its venue and
//! its book, and desks share nothing.
//!
//! Orders are taken a [`round`] at a time and sorted by desk. The desk with
//! the most to do goes to the first free thread, then the next: Graham's
//! longest-first rule (1969), at most 4/3 of the shortest time there could
//! be. A desk does its round in one go, with everything still in the cache.
//! Which thread did what leaves no trace.
//!
//! A desk with more than a thread's share of the round would hold up the
//! rest. With [`piles`] it has two threads ([`crate::tandem`]) where that
//! should end the round sooner.

use std::cmp::Reverse;

use crate::threads::sync::{Mutex, PoisonError};
use crate::threads::thread;

/// How many orders to take in one round when more than that are waiting.
/// A longer round is faster, up to the whole day, and the first order in it
/// waits longer to be answered.
pub const ROUND: usize = 1 << 16;

/// How many asks a desk must have for a second thread to be worth starting.
const LONG: usize = 1 << 11;

/// All that one desk is asked in a round.
#[derive(Debug)]
pub struct Pile<'a, A> {
    asks: &'a [A],
    /// Which of them are this desk's.
    places: &'a [usize],
    /// Whether a second thread is free for this desk.
    pub second: bool,
}

impl<'a, A> Pile<'a, A> {
    /// The desk's asks, in their sequence.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a A> + use<'a, A> {
        let asks = self.asks;
        self.places.iter().map(|at| &asks[*at])
    }
}

/// Gives each of `asks` to the desk that `desk_of` names, and returns what
/// `work` said to each, in the sequence of `asks`. One desk's asks are worked
/// in sequence. At most `threads` threads work, this one among them.
///
/// # Panics
///
/// If `desk_of` names a desk that is not there, before any work is done, or
/// if `work` panics.
pub fn round<D, A, R>(
    desks: &mut [D],
    asks: &[A],
    threads: usize,
    desk_of: impl Fn(&A) -> usize,
    work: impl Fn(&mut D, &A) -> R + Sync,
) -> Vec<R>
where
    D: Send,
    A: Sync,
    R: Send,
{
    round_then(desks, asks, threads, desk_of, work, |_, _| {})
}

/// A [`round`] in which a desk that is done goes to `close` with its answers
/// before anybody is told, so that it can put all on the disk at once and
/// take back what did not get there.
///
/// # Panics
///
/// As [`round`], or if `close` panics.
pub fn round_then<D, A, R>(
    desks: &mut [D],
    asks: &[A],
    threads: usize,
    desk_of: impl Fn(&A) -> usize,
    work: impl Fn(&mut D, &A) -> R + Sync,
    close: impl Fn(&mut D, &mut [R]) + Sync,
) -> Vec<R>
where
    D: Send,
    A: Sync,
    R: Send,
{
    deal(desks, asks, threads, usize::MAX, desk_of, |desk, pile| {
        let mut said = pile.iter().map(|ask| work(desk, ask)).collect::<Vec<_>>();
        close(desk, &mut said);
        said
    })
}

/// A [`round`] in which `work` has all of a desk's asks at once, and answers
/// each. The longest desks are told that they may use a
/// [second](Pile::second) thread, which is then one of `threads`, if the round
/// should end sooner that way.
///
/// # Panics
///
/// As [`round`], or if `work` does not answer every ask.
pub fn piles<D, A, R>(
    desks: &mut [D],
    asks: &[A],
    threads: usize,
    desk_of: impl Fn(&A) -> usize,
    work: impl Fn(&mut D, &Pile<'_, A>) -> Vec<R> + Sync,
) -> Vec<R>
where
    D: Send,
    A: Sync,
    R: Send,
{
    deal(desks, asks, threads, LONG, desk_of, work)
}

/// About how long a round takes, in asks, if the first `seconds` of these desks
/// have two threads each. Two do a desk in two thirds of the time, as measured
/// on futures.
fn takes(lengths: &[usize], threads: usize, seconds: usize) -> usize {
    let mut busy = vec![0; threads.max(1) - seconds];
    for (place, length) in lengths.iter().enumerate() {
        let time = if place < seconds {
            length * 2 / 3
        } else {
            *length
        };
        if let Some(first) = busy.iter_mut().min() {
            *first += time;
        }
    }
    busy.into_iter().max().unwrap_or(0)
}

/// `long` is how many asks a desk must have to be given a second thread.
fn deal<D, A, R>(
    desks: &mut [D],
    asks: &[A],
    threads: usize,
    long: usize,
    desk_of: impl Fn(&A) -> usize,
    work: impl Fn(&mut D, &Pile<'_, A>) -> Vec<R> + Sync,
) -> Vec<R>
where
    D: Send,
    A: Sync,
    R: Send,
{
    // Sorted by desk, by counting: `sorted` holds places in `asks`, each
    // desk's together and in their sequence.
    let mut ends = vec![0_usize; desks.len()];
    for ask in asks {
        ends[desk_of(ask)] += 1;
    }
    let mut total = 0;
    for end in &mut ends {
        let count = std::mem::replace(end, total);
        total += count;
    }
    let mut sorted = vec![0_usize; asks.len()];
    for (place, ask) in asks.iter().enumerate() {
        let end = &mut ends[desk_of(ask)];
        sorted[*end] = place;
        *end += 1;
    }

    let mut left = sorted.as_slice();
    let mut start = 0;
    let mut piles = Vec::new();
    for (desk, end) in desks.iter_mut().zip(ends) {
        let (pile, rest) = left.split_at(end - start);
        (left, start) = (rest, end);
        if !pile.is_empty() {
            let places = pile;
            let second = false;
            piles.push((
                desk,
                Pile {
                    asks,
                    places,
                    second,
                },
            ));
        }
    }
    piles.sort_by_key(|(_, pile)| Reverse(pile.places.len()));
    let lengths: Vec<_> = piles.iter().map(|(_, pile)| pile.places.len()).collect();
    let most = lengths.iter().take_while(|length| **length >= long).count();
    let seconds = (0..=most.min(threads / 2))
        .min_by_key(|seconds| takes(&lengths, threads, *seconds))
        .unwrap_or(0);
    for (_, pile) in &mut piles[..seconds] {
        pile.second = true;
    }

    let helpers = (threads - seconds).min(piles.len()).saturating_sub(1);
    let piles = Mutex::new(piles.into_iter());
    let next = || piles.lock().unwrap_or_else(PoisonError::into_inner).next();
    let labour = || {
        let mut done = Vec::new();
        while let Some((desk, pile)) = next() {
            let said = work(desk, &pile);
            assert_eq!(said.len(), pile.places.len(), "every ask has an answer");
            done.push((pile.places, said));
        }
        done
    };
    let done = thread::scope(|scope| {
        let helpers: Vec<_> = (0..helpers).map(|_| scope.spawn(labour)).collect();
        let mut done = labour();
        for helper in helpers {
            match helper.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });

    let mut answers: Vec<Option<R>> = asks.iter().map(|_| None).collect();
    for (pile, said) in done {
        for (at, answer) in pile.iter().zip(said) {
            answers[*at] = Some(answer);
        }
    }
    // Every ask is in one pile, so none is missing.
    answers.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::in_many_orders;

    #[test]
    fn whichever_thread_is_free_first_every_desk_works_its_asks_in_sequence() {
        in_many_orders(400, || {
            let mut desks = vec![Vec::new(); 5];
            // Longest first is desk 0; desk 4 has nothing to do.
            let asks: Vec<usize> = (0..24).map(|n| [0, 1, 0, 2, 0, 1, 3, 2][n % 8]).collect();
            let numbered: Vec<_> = asks.iter().copied().enumerate().collect();
            let said = round(
                &mut desks,
                &numbered,
                3,
                |(_, desk)| *desk,
                |desk, (n, _)| {
                    thread::yield_now();
                    desk.push(*n);
                    *n * 10
                },
            );
            assert_eq!(said, (0..24).map(|n| n * 10).collect::<Vec<_>>());
            for (at, desk) in desks.iter().enumerate() {
                let its = numbered.iter().filter(|(_, to)| *to == at).map(|(n, _)| *n);
                assert_eq!(*desk, its.collect::<Vec<_>>());
            }
        });
    }
}
