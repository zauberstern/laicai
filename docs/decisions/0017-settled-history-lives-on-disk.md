# 0017: Settled history lives on disk

Status: proposed (2026-12-23). Nothing here is built.

The book is maps in memory, rebuilt from the whole journal at every start.
The [race](../BENCHMARKS.md#four-ledgers-one-race) put numbers on what
that costs:

- **Restart grows with history.** 3.7 s after two million transfers, where
  SQLite takes 5 ms.
- **Pauses grow with history.** When the table of transfers doubles, one
  batch waits for all of it to be copied: about 50 ms at 459 thousand
  transfers, 90 to 115 at 918 thousand, 200 at 1.8 million.
- **Memory grows with history**, and the book stops when it runs out.

A snapshot of the maps would shorten the first and leave the other two. In
a trial, two million transfers came back in about 1 s where replay took 4,
and that second still grows.

## The proposal

What can still change stays in memory: accounts, open reservations and
their expiries. What is settled never changes again, so it goes into
sorted files that are written once and never edited.

| Part | Holds | Answers |
|---|---|---|
| Recent table, in memory, of a fixed size | the newest transfers and postings | both questions below |
| Transfer runs, sorted by identifier | settled transfers | has this identifier been used, and for what? |
| Posting runs, sorted by account, then time | movements | one account's past, as known on any day |
| Checkpoint | accounts, reservations, clock, the list of runs, the journal's position | where a restart begins |

- **Pages.** A run is a sequence of pages of one size. Each has a checksum
  that covers the run's name and the page's place in it, so a page written
  to the wrong place is caught as well as a damaged one. An index of first
  keys ends the run. Pages read are kept in a cache of a fixed size.
- **Filters.** Nearly every new transfer asks about an identifier that was
  never used. A small filter per run answers that without a read.
- **Merging.** Runs are merged as they accumulate, a bounded amount per
  batch, so no batch pays for all of it. The schedule depends on the
  commands and on nothing else, so the simulator can replay it.
- **The journal stays the truth.** Runs and checkpoints can be deleted and
  rebuilt from it. A damaged page is an error and never an empty answer.
- **The log vouches for a checkpoint** as it does for the journal
  ([0016](0016-the-log-is-the-commit-record.md)): it records the
  checkpoint's digest. A restart takes the newest checkpoint the log
  names, then replays the journal from that position.
- **A checkpoint appears whole or not at all.** Runs are synced first, then
  the checkpoint under a new name, then the directory.

## What it costs

- Reads of history can fail, and return values where they lent
  references. Every caller of `transfer`, `postings` and `postings_of`
  changes.
- `Book::digest` and `Book::check` walk all of history. They have to read
  it as a stream, and stop being something a caller does casually.
- A restart also audits the signed log from its first entry, and the
  journal's chain is read from its beginning. Both need a starting point
  that the log vouches for, or restart still grows. This is part of the
  work and not a detail after it.
- It is the largest piece of code in the repository that can lose data.

It does not bring replication or concurrent transactions. One writer is
deliberate ([0011](0011-one-writer-many-agents.md)).

## How we would know it works

1. The book in memory stays, as the model. The simulator runs the same
   commands through both and compares every reply and every read.
2. Every bit of a small run and a small checkpoint flipped: all refused.
3. The machine killed at every byte written during a checkpoint and a
   merge: the restart gives the book before or after, never another.
4. The race again, at two million and at twenty. Restart and the slowest
   batch may not differ by more than half between them, and memory may not
   grow with history. If they do, this has failed at its purpose.

In order: pages and runs; the model comparison; checkpoints and restart;
merging; the switch. The old path stays until the fourth check passes.

## What was not chosen

- **Snapshots alone.** Much less code. Right if no deployment will hold
  more than a few million transfers, since a second at startup hurts
  nobody. Wrong if it is meant to answer "this is not a database".
- **TigerBeetle underneath.** It has all of this and replication, and has
  been tested for years longer. laicai would be the layer above it. It
  asks an operator to run a second server, and laicai's reads by effective
  date and by what was known would need a place of their own.
- **SQLite underneath.** It did well in the race and is one file. It would
  bring its own journal beside ours, and the simulator could not schedule
  what it does inside.

## What would change our minds

A customer who needs a standby that never misses an answer. Then
TigerBeetle underneath is the better purchase than an engine of our own.
