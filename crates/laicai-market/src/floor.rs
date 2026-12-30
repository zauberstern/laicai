//! Many instruments, a few threads.
//!
//! A desk is one instrument: its venue and the book it settles in. Desks
//! share nothing, so any number of them can work at once. What decides how
//! fast a floor is, is who works on which. Dealing the desks out by number
//! gives one thread two busy instruments and another none, and the day is
//! as long as the longest share of it.
//!
//! So nobody has a desk of their own. Orders are taken a [`round`] at a
//! time, sorted by desk, and the desk with the most to do goes to the first
//! thread that is free, then the next. That is Graham's longest-first rule
//! (*Bounds on Multiprocessing Timing Anomalies*, 1969): with `m` threads it
//! never takes more than 4/3 - 1/(3m) of the shortest time there could be.
//! A desk does all of its round in one go, with its accounts and its orders
//! still in the processor's cache, which makes even one thread faster.
//!
//! Which thread did what leaves no trace. A desk sees its own orders, all
//! of them, in the sequence they came, from one thread at a time.

use std::cmp::Reverse;
use std::sync::{Mutex, PoisonError};
use std::thread;

/// How many orders to take in one round when more than that are waiting.
/// A longer round is faster, up to the whole day, and the first order in it
/// waits longer to be answered.
pub const ROUND: usize = 1 << 16;

/// Gives each of `asks` to the desk that `desk_of` names, and returns what
/// `work` said to each, in the sequence of `asks`.
///
/// Asks for one desk are worked in their sequence and never two at once.
/// Between desks there is no sequence. At most `threads` threads work,
/// this one among them, and never more than there are desks with something
/// to do.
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

/// A [`round`] in which a desk that has done all its asks is given to
/// `close`, with what it said to them, before anybody is told: to put them
/// all on the disk at once, say, and to take back what did not get there.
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
            piles.push((desk, pile));
        }
    }
    piles.sort_by_key(|(_, pile)| Reverse(pile.len()));

    let helpers = threads.min(piles.len()).saturating_sub(1);
    let piles = Mutex::new(piles.into_iter());
    let next = || piles.lock().unwrap_or_else(PoisonError::into_inner).next();
    let labour = || {
        let mut done = Vec::new();
        while let Some((desk, pile)) = next() {
            let mut said: Vec<R> = pile.iter().map(|at| work(desk, &asks[*at])).collect();
            close(desk, &mut said);
            done.push((pile, said));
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
