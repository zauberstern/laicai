//! Look-through for many portfolios at once, across cores.
//!
//! Portfolios do not interact, so each worker takes a contiguous run of
//! them and writes a disjoint part of the output. The result is the same
//! bytes whatever the number of workers, which is what lets a parallel
//! kernel live in a deterministic system; a property test holds it to that.
//!
//! This is the kernel to reach for first. The vector kernel in
//! [`batch`](crate::batch) is the other acceleration, for books where many
//! portfolios hold the same instruments; `docs/BENCHMARKS.md` has both
//! measured side by side.

use std::thread;

use laicai_core::InstrumentId;

use crate::graph::Graph;

/// Computes every portfolio's exposure to every issuer.
///
/// `out[portfolio * slots + slot]` receives `Σ value × weight`, undivided,
/// for the issuer at `graph.slots()[slot]`, and is overwritten. Returns, per
/// portfolio, the total value held in instruments the graph does not know.
///
/// `workers` is how many threads to use; zero means one per available core.
///
/// # Panics
///
/// If `out` is not `books.len() * graph.slots().len()` long.
pub fn exposures(
    graph: &Graph,
    books: &[Vec<(InstrumentId, i128)>],
    out: &mut [i128],
    workers: usize,
) -> Vec<i128> {
    let slots = graph.slots().len();
    assert_eq!(
        out.len(),
        books.len() * slots,
        "one total per portfolio and issuer"
    );
    let mut unknown = vec![0i128; books.len()];
    if books.is_empty() {
        return unknown;
    }
    if slots == 0 {
        // A graph that places nothing: every holding is unknown. Handled
        // here because there is no output to share out between workers.
        for (book, unknown) in books.iter().zip(&mut unknown) {
            *unknown = graph.accumulate(book, &mut []);
        }
        return unknown;
    }
    let workers = match workers {
        0 => thread::available_parallelism().map_or(1, usize::from),
        n => n,
    };
    let share = books.len().div_ceil(workers.min(books.len()));
    thread::scope(|scope| {
        let work = books
            .chunks(share)
            .zip(out.chunks_mut(share * slots))
            .zip(unknown.chunks_mut(share));
        for ((books, out), unknown) in work {
            scope.spawn(move || {
                for ((book, acc), unknown) in books.iter().zip(out.chunks_mut(slots)).zip(unknown) {
                    acc.fill(0);
                    *unknown = graph.accumulate(book, acc);
                }
            });
        }
    });
    unknown
}
