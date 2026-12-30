# 0035: One account can be asked for before the rest is back

Status: accepted (2026-12-24), and built.

After [0032](0032-where-laicai-still-lost.md) laicai was faster in 230 of
the 252 comparisons of the race on real payments. Eighteen of the other 22
were one question: how long after a kill until an account's balance can be
read. SQLite needs 1 to 6 ms. laicai took 12 ms after four thousand
payments and up to 6 s after ten million, because it put every account in
place before it answered for one. The other four were the socket: a
statement took 1 µs to find and 17 to send.

0032 decided not to answer early, because the payments since the last
checkpoint would have to be done again first and that would take tens of
milliseconds. That was wrong twice. Only the payments that name the account
have to be done again. And finding them takes under a millisecond.

## What others do

- Graefe, Guy and Sauer, *Instant Recovery with Write-Ahead Logging*
  (2015): open at once, and restore a page when somebody asks for it. The
  rest follows in the background.
- Sauer, Graefe and Härder, *FineLine* (PVLDB 11, 2018): a log that is
  sorted by page can restore one page without reading the others. Such a
  system is back in seconds where a restart from a plain log took minutes.
- Magalhães et al., *Indexed Log Recovery* (EDBT 2021), and Lee et al.,
  *Index Checkpoints for Instant Recovery* (PVLDB 15, 2022), do that for
  databases in memory. The second found building the indexes to be what
  takes longest, and paid 5 to 11% of its throughput to avoid it.

All of them keep an index so as not to read the log. laicai's log is short
by design: beyond a checkpoint it holds at most a few megabytes, packed to
the bit. Reading all of it is quicker than keeping an index of it, and costs
nothing while payments are posted.

## What was built

1. **`Starting`** (`early.rs`) can be asked for one account at once, and
   brings back the whole book behind the first answer. It takes the account from its page,
   picks the transfers that name it out of the rest of the journal, and
   lets a small book made of only those accounts carry them out. So the
   rules are the ones the whole book has.
2. **It says "not yet" where it could be wrong**: if a reservation is open or
   made, if transfers are linked, if the other account has a limit, if an
   identifier came before, if a total could overflow, if a clock went back,
   and if the journal ends in anything but a whole batch and zeros. Then the
   caller waits, as before.
3. **The end of the journal is read from many places at a time**
   (`journal/skim.rs`). A thread starts anywhere, looks for the next frame,
   and checks what follows. Side by side the parts have to join, by
   position and by digest. Each frame's digest is under the next frame, so
   only the last needs its own checksum looked at. Nothing is unpacked but
   the columns that are searched.
   The threads start once, while the checkpoint is being read, and do both
   that and the search for the accounts on the other side. Starting them for
   each of the two took a sixth of the answer's time.
4. **The whole journal is checked on every core** when a book opens.
5. **The checkpoint says what the greatest total was**, so that nobody has to
   read all accounts to know that none can overflow. History in the format
   before is built again from the journal, once.
6. **A megabyte of zeros is written ahead in the journal, not four.** After a
   kill they all have to be looked at.
7. **Directories are synced with the first write and not when a file is
   opened.** A new file's name has to be durable before anything in it is
   acknowledged, and whoever only reads need not wait for that.
8. **The server of the race listens on a Unix socket**, as PostgreSQL's did
   already, and its client watches for the answer for a moment before it
   sleeps, as laicai's server does.

9. **`laicai balance`** asks for one account from the command line and leaves
   the files as they are.

## What was not

- **A checkpoint for the book that lives in memory alone.** It would answer
  as soon as the other. It would also be a second set of files, which is
  what `--history` is.
- **Shared memory that survives the process** (Goel et al., *Fast Database
  Restarts at Facebook*, SIGMOD 2014; 2 to 3 hours to 2 to 3 minutes). It
  helps when a server is restarted on purpose, not when the machine dies,
  and mapping memory needs `unsafe`, which this workspace forbids.
- **An index in the journal.** It could halve what a book of single payments
  needs, for a new format and more to write with each of them.

- **A fork of DuckDB.** It is built for the opposite question, a few columns
  of very many rows. In *SQLite: Past, Present, and Future* (Gaffney et al.,
  PVLDB 15, 2022) SQLite does 10 to 500 times as many small transactions a
  second on a server. Asked what was lost here, one balance after a kill,
  DuckDB 2.0.1 took 94 ms after a thousand single payments, 172 ms after 600
  batches of a hundred and 41 ms after 60 full batches. (Three to five runs of
  a short script from Python, on the machine of the race; not a race.) It
  posted 400, 25,000 and 690,000 payments a second. The last is more than
  any other engine here but laicai, and is over a much shorter run.
- **Another codec.** A page already keeps every field in as few bits as it
  needs and gives up any row by itself. FastLanes (Afroozeh and Boncz, PVLDB
  16, 2023) unpacks many times faster, 1,024 values at a time. One account
  needs one row, and what takes the time is reading and checking the page it
  is in.

## What it came to

The race on the [same real payments](../benchmarks/ledger.md#the-same-race-on-real-payments),
all nine engines again, medians of ten rounds. Time from a kill to one
balance:

| | Before | After | SQLite | SQLite, indexed |
|---|---:|---:|---:|---:|
| 10 M payments, history on disk | 257 ms | 0.88 ms | 1.4 ms | 6.0 ms |
| the same, behind a socket | 267 ms | 2.3 ms | | |
| the same, all in memory | 6.1 s | 58 ms | | |
| 200,000 in batches of a hundred, history on disk | 30 ms | 0.86 ms | 1.4 ms | 1.2 ms |
| the same, behind a socket | 34 ms | 2.2 ms | | |
| the same, all in memory | 90 ms | 1.7 ms | | |
| 4,000 one at a time, history on disk | 13 ms | 0.67 ms | 1.3 ms | 0.80 ms |
| the same, behind a socket | 16 ms | 2.4 ms | | |
| the same, all in memory | 15 ms | 0.66 ms | | |

A statement over the socket went from 17 to 19 µs on the small books to 2.7
to 4.0 µs, where SQLite's index takes 9 to 12 µs in the client's own process.

**laicai is now faster in 243 of the 252 comparisons, slower in 8 and level
in 1.** Of the 22, 13 are won. With history on disk none is lost. What is left
is one question against one engine, the first balance against SQLite:

- *Behind a socket* (4 lost, 1 level). About 1.4 of the 2.3 ms are a server
  process starting. SQLite has none to start.
- *All in memory, without a checkpoint* (4 lost). The whole journal has to be
  looked through, 58 ms of it after ten million payments. `--history` is the
  answer to that and wins.

## What it costs

- **It is balances, one account at a time, and not the book.** The first
  payment and the first statement still wait until everything is back, as
  long as before: 0.23 s after ten million payments with history on disk, and
  5.2 s without. The race now times that as well, until a sample of 2,197
  balances is out, and there SQLite wins every time (8 ms).
- **`laicai serve` does not use it.** The gateway needs every account, the
  office file and the signed log before it may answer anybody. Giving it
  this means deciding what an agent may be told by a server that has not
  yet compared its journal with its log. That is not decided here.
- Two ways to work out a balance after a restart have to agree for ever.
  Tests hold every early answer to the whole book's, over histories with
  everything in them and with bits flipped, ends cut off and pages damaged
  (D15). Each of fifteen conditions was taken out in turn, and each time a
  test failed.

## What would change our minds

If `serve` had to be back within milliseconds, the log would have to be
settled the same way: for one client first, and the rest behind it.
