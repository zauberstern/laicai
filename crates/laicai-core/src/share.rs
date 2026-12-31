//! Work shared out over threads, in the one shape most of it has: some items,
//! each worked on by itself, and what came of them in the order they came in.
//! So the answer never depends on how many threads there were or which was
//! first. Whoever needs no more than that needs no threads of its own (as in
//! "When Is Parallelism Fearless and Zero-Cost with Rust?", SPAA 2024).

use std::num::NonZero;
use std::sync::{Mutex, OnceLock};

/// How many threads can run at a time. Asking takes a while, and the answer
/// stays the same.
pub fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, NonZero::get))
}

/// `f` of every one of `items`, in order, worked out by as many as `hands`
/// threads. Whoever is done takes the next, so that a slow one holds up
/// nobody for long.
///
/// # Panics
///
/// If `f` does.
pub fn shared<T: Send, U: Send>(items: Vec<T>, hands: usize, f: impl Fn(T) -> U + Sync) -> Vec<U> {
    if hands < 2 || items.len() < 2 {
        return items.into_iter().map(f).collect();
    }
    let count = items.len();
    let left = Mutex::new(items.into_iter().enumerate());
    let next = || left.lock().ok()?.next();
    let work = || {
        let mut done = Vec::new();
        while let Some((n, item)) = next() {
            done.push((n, f(item)));
        }
        done
    };
    let mut all: Vec<(usize, U)> = std::thread::scope(|scope| {
        let others: Vec<_> = (1..hands.min(count)).map(|_| scope.spawn(work)).collect();
        let mut all = work();
        for other in others {
            match other.join() {
                Ok(more) => all.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        all
    });
    all.sort_unstable_by_key(|(n, _)| *n);
    all.into_iter().map(|(_, done)| done).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shared_out_comes_back_once_and_in_order_whoever_did_it() {
        for hands in 0..6 {
            for items in [0_u64, 1, 2, 3, 1_000] {
                // The first is the slowest, so that others overtake it.
                let square = |n: u64| {
                    if n == 0 && items > 1 {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    n * n
                };
                let all = shared((0..items).collect(), hands, square);
                assert!(all.into_iter().eq((0..items).map(|n| n * n)));
            }
        }
    }

    #[test]
    fn a_panic_in_one_of_them_is_said_as_it_was() {
        let said = std::panic::catch_unwind(|| {
            shared((0..64).collect(), 4, |n| {
                assert!(n != 40, "number {n} is wrong");
            })
        });
        let said = said.unwrap_err();
        assert_eq!(said.downcast_ref::<String>().unwrap(), "number 40 is wrong");
    }
}
