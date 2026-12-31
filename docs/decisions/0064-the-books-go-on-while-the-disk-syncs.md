# 0064: The books go on while the disk syncs

Status: accepted (2026-12-31), and built (`listen/books.rs`,
`listen/keeping.rs`). Changes one part of
[0011](0011-one-writer-many-agents.md): the thread that has the books no longer
has the disk.

The server answered what was waiting, synced once for all, and let the answers
go. While it synced, nobody worked. Nguyen, Alhomssi, Ziegler and Leis
(*Moving on From Group Commit*, SIGMOD 2025) let work go on and hold back only the
word that it is done.

## Decision

**A second thread has the files.** It is handed one flush: the entries of the
log, the commands of the journal, and the answers that rest on them. It writes
the journal, then the log, and then lets the answers go. Meanwhile the books'
thread works out the next flush. There is never more than one on its way.

**An answer may rest on something not yet on the disk, and nobody hears it
before that is.** Flushes are stored in their sequence, so what an answer rests
on is stored before the answer. If a flush fails, the process ends, and no answer
of it or after it has left. [0030](0030-five-upgrades-chosen-by-measurement.md)
took out "sync while applying" because a failed write would have left the book
ahead of the disk. Here nothing is ever answered from such a book.

**The types say so.** Of the log one gets a `Pledge` when a batch is signed.
Only by storing the batch does it become the `Receipts` that make an answer
readable ([0058](0058-nobody-at-the-door-keeps-the-others-out.md)).

**History waits for the disk where it must.** A stretch of history ends at a
place in the journal, and that place must be known to be stored. When a stretch
is full, the books wait for the flush on its way. All else in history goes on.

**The disk waits a moment for those it has just answered.** With eight clients
and a slow disk, the first version was 20 to 30% slower than before. The clients
had split into two halves, each waiting for the other's sync. So where a sync
takes longer than the answers, the disk stands idle for up to a quarter of a sync
if fewer are ready than it last answered.

A restart finds what it found before: a journal at most one batch ahead of the
log ([0016](0016-the-log-is-the-commit-record.md)).

## What it bought

Requests due at a fixed rate from 256 connections, before and after, medians of
seven rounds in turn. The slower disks are this one with a wait before each sync.

| Sync | Due a second | Typical answer | Slowest in a hundred |
|---|---:|---:|---:|
| as it is, 0.1 ms | 2,000 | 0.57 → 0.58 ms | 1.5 → 1.5 ms |
| | 6,000 | 0.94 → 0.79 | 7.8 → 5.7 |
| | 9,000 | 1.54 → 1.20 | 8.5 → 6.4 |
| 1 ms more | 2,000 | 2.70 → 2.95 | 4.4 → 4.7 |
| | 6,000 | 3.73 → 3.28 | 14.0 → 10.3 |
| | 9,000 | 5.49 → 4.02 | 16.6 → 11.9 |
| 5 ms more | 2,000 | 9.7 → 10.2 | 15.2 → 15.8 |
| | 6,000 | 12.3 → 10.9 | 24.1 → 19.9 |
| | 9,000 | 16.6 → 12.4 | 29.7 → 22.2 |

At the most the server can do, with clients that ask again once they are
answered, it does 6 to 10% more for 256 of them and 2 to 10% more for 64. More
is in the [benchmarks](../benchmarks/server.md#while-the-disk-syncs).

## What it costs

- **At light load a typical answer takes up to 10% longer.** An answer worked
  out during a sync waits for that sync and then for its own. One client alone
  gets up to 6% fewer answers, for the way to another thread and back.
- The simulator does not run this thread. It models what a crash can leave: it
  moves history while a flush is on its way, and loses that flush. How the two
  threads take turns is tested in many orders
  ([0063](0063-threads-take-turns-as-a-seed-says.md)).

## What would change our minds

A server that is mostly idle and counts microseconds.
