//! Look-through for many portfolios at once, across cores. Each worker writes
//! its own part of the output, so the bytes do not depend on how many there
//! are. Where many portfolios hold the same instruments, see
//! [`batch`](crate::batch).

use std::thread;

use laicai_core::InstrumentId;

use crate::graph::Graph;

/// Computes every portfolio's exposure to every issuer, with `workers`
/// threads, or one per core if zero. `out[portfolio * slots + slot]` is
/// overwritten with `Σ value × weight`, undivided, for `graph.slots()[slot]`.
/// Returns, per portfolio, the value held in instruments the graph does not
/// know.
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
