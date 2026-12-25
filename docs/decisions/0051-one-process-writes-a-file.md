# 0051: One process writes a file, and what is not understood is refused

Status: accepted (2026-12-25), and built.

Before the second release the whole of laicai was reviewed again, by AI
agents that had not written it and were asked to break it
([0007](0007-a-second-model-reviews.md)). Much of what they found was on the
command line. A market run twice on one journal lost orders it had answered.
`--archive` pointed at another file cut that file back to its last signed
head, which it did not have, and so to nothing. `--polcy` served by the
shipped rules without a word. Each is a slip that a tired operator makes,
and no promise in `INVARIANTS.md` covered it, because each promise began
after the files were open.

## What was decided

1. **The writer of a file holds a lock on it.** `journal::claim` takes the
   operating system's own lock, for `serve`, `net`, `market` and `proxy`,
   and for a replica and `follow` on their directories. It ends with the
   process, however that ends, so there is no stale lock file to delete after a power cut.
   This closes "two processes on one directory", which
   [0039](0039-kept-means-on-enough-machines.md) left out.
2. **`laicai net` takes the archive first,** before it reads the journal.
   Two runs used to read both, and one could write down an approval of
   debts the other was adding to. The next run then found an approval that
   fits no debts, and refused the circle.
3. **Readers take nothing.** An auditor, `follow` at its source, `balance`
   and DuckDB read beside a running server as before, and `balance` no
   longer needs permission to write.
4. **A file that cannot be the beginning of an archive is refused.** What
   a crash left of the very first write is still dropped, and it is told
   from other files by its shape: an entry begun, then a head begun or
   blocks that were never filled, and nothing else.
5. **One table says what each command takes,** and it is checked before the
   command starts. A test holds the table to the usage text. The commands
   that take any number of documents, and `gym`, already did this
   themselves.
6. **A replica draws a number when it starts and says it.** Under two
   addresses it is still one, and counts once.

## What it costs

`std::fs::File::try_lock` came with Rust 1.89, so that is the oldest
compiler now. A script that passed a flag laicai ignored has to stop
doing so. On a file system that cannot lock nothing is held, and nothing
says so.

## What would change it

A second process with a reason to write the same journal. Nothing here
needs one: whoever wants more throughput adds agents and not servers
([0011](0011-one-writer-many-agents.md)).
