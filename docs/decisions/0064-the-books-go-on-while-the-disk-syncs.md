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
had split into two halves, each waiting for the other's sync. So if fewer have
come back than were last answered, and a sync takes longer than the answers, the
disk stands idle for up to a quarter of a sync, and for 5 ms at the most. After
that nobody is waited for, so a client that comes alone after a pause is not
held up.

Who comes back is counted from the end of the sync, while others are still being
sent their answers. A version that counted from the end of the sending
waited for clients who were already there, and answered up to 12% less than the
server before it. The rows of versions we threw away were not kept.

**Several agents get as long as a sync to come together,** or a millisecond if
that is longer, as long as somebody is always ready. With a fixed millisecond, eight agents on a slow disk fell into
halves again.

A restart finds what it found before: a journal at most one batch ahead of the
log ([0016](0016-the-log-is-the-commit-record.md)).

## What it bought

Requests of one agent, due at a fixed rate from 256 connections, before and after, medians of
seven rounds in turn. The slower disks are this one with a wait before each sync.

| Sync | Due a second | Typical answer, ms | Slowest in a hundred, ms |
|---|---:|---:|---:|
| as it is | 2,000 | 0.50 → 0.51 | 1.15 → 1.24 |
| | 6,000 | 0.70 → 0.63 | 5.17 → 4.55 |
| | 9,000 | 1.34 → 0.97 | 7.18 → 5.12 |
| 1 ms more | 2,000 | 2.52 → 2.70 | 4.08 → 4.17 |
| | 6,000 | 3.30 → 3.07 | 10.2 → 7.13 |
| | 9,000 | 4.66 → 3.61 | 13.6 → 10.5 |
| 5 ms more | 2,000 | 9.27 → 9.88 | 14.1 → 15.3 |
| | 6,000 | 11.7 → 10.7 | 24.0 → 19.6 |
| | 9,000 | 15.5 → 12.1 | 27.3 → 21.7 |

At the most the server can do, with one agent's clients that ask again once
they are answered, it does 9 to 11% more for 256 of them and 3 to 8% more for 64.
For several agents it does 4 to 32% more. More is in the
[benchmarks](../benchmarks/server.md#while-the-disk-syncs).

## What it costs

- **At light load an answer can take longer.** The typical one took 2 to 7%
  longer. An answer worked out during a sync waits for that sync and
  then for its own.
- **One client alone gets 4% fewer answers,** and 9% in a set of races before the
  last fix, for
  the way to another thread and back. That is on the fast disk, where a sync takes
  a tenth of a millisecond.
- The simulator does not run this thread. It models what a crash can leave: it
  moves history while a flush is on its way, and loses that flush. How the two
  threads take turns is tested in many orders
  ([0063](0063-threads-take-turns-as-a-seed-says.md)).

## What would change our minds

A server that is mostly idle and counts microseconds.
