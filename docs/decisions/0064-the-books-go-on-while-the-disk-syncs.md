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
if fewer are ready than it last answered. After a longer pause nobody is waited
for, so a client that comes alone is not held up.

**Several agents get as long as a sync to come together,** or a millisecond if
that is longer. With a fixed millisecond, eight agents on a slow disk fell into
halves again.

A restart finds what it found before: a journal at most one batch ahead of the
log ([0016](0016-the-log-is-the-commit-record.md)).

## What it bought

Requests of one agent, due at a fixed rate from 256 connections, before and after, medians of
seven rounds in turn. The slower disks are this one with a wait before each sync.

| Sync | Due a second | Typical answer, ms | Slowest in a hundred, ms |
|---|---:|---:|---:|
| as it is | 2,000 | 0.47 → 0.51 | 1.02 → 1.23 |
| | 6,000 | 0.70 → 0.65 | 5.09 → 4.61 |
| | 9,000 | 1.36 → 1.06 | 7.32 → 5.62 |
| 1 ms more | 2,000 | 2.46 → 2.59 | 3.79 → 4.02 |
| | 6,000 | 3.29 → 3.03 | 10.1 → 7.56 |
| | 9,000 | 4.53 → 3.55 | 13.8 → 9.52 |
| 5 ms more | 2,000 | 9.39 → 9.75 | 14.6 → 15.7 |
| | 6,000 | 11.6 → 11.0 | 22.7 → 19.4 |
| | 9,000 | 14.4 → 11.8 | 25.6 → 19.9 |

At the most the server can do, with one agent's clients that ask again once
they are answered, it does 8 to 10% more for 256 of them and 2 to 7% more for 64.
Several agents gain more, 17 to 37% in four cases of five. The fifth is under
"What it costs". More is in the [benchmarks](../benchmarks/server.md#while-the-disk-syncs).

## What it costs

- **At light load an answer takes longer.** The typical one took 4 to 9% longer
  and the slowest in a hundred up to 20%. An answer worked out during a sync waits
  for that sync and then for its own. One client alone gets up to 5% fewer
  answers, for the way to another thread and back.
- **Sixteen agents with four connections each, on a disk that takes 5 ms
  more, get 10% fewer answers.** We tried three rules for how long to wait for
  them. This is the best of the three there, and we do not know what else it
  would take.
- The simulator does not run this thread. It models what a crash can leave: it
  moves history while a flush is on its way, and loses that flush. How the two
  threads take turns is tested in many orders
  ([0063](0063-threads-take-turns-as-a-seed-says.md)).

## What would change our minds

A server that is mostly idle and counts microseconds.
