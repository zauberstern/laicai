# Benchmarks

Numbers without a method are rumours, so the method comes first, and the
numbers that flatter least come before the ones that flatter most.

**Machine.** One laptop, except for the race between ledgers, which
names its own: Apple M2, four fast cores and four slow ones,
16 GiB, macOS 27.2, its own SSD, on mains power with nothing else
running. `rustc 1.100.1`, release profile, thin LTO, one codegen unit,
overflow checks left on in laicai's own code.

**Method.** Micro-benchmarks use Criterion with one second of warm-up
and three of measurement, and report the median. Latency is not an
average: every one of 200,000 calls per tool is timed and the
percentiles are read off the sorted list. The load test starts a real
server and real clients over loopback HTTP for five seconds per point.
Durable means durable: `F_FULLFSYNC` on macOS, `fdatasync` on Linux,
before anything is acknowledged.

**Reproduce.** `scripts/bench.sh` runs all of it in about a quarter of
an hour and rewrites [`bench/results.json`](bench/results.json) and
every chart on this page from what it measured. The charts are drawn
from that file and nothing else, so if a sentence here disagrees with a
chart, the sentence is wrong.

## Beside other engines

Most of this page is laicai timed against a stopwatch.
This section and the next are not. Here laicai is timed against DuckDB,
SQLite and PostgreSQL, on data none of us made up.
`scripts/real/bench.sh` downloads it, runs all of it in under an hour and
rewrites [`bench/real.json`](bench/real.json).

![What one client waits for](bench/real-ask.svg)

**The data.** The SEC's Form N-PORT for the second quarter of 2025:
12,921 funds reporting 2,690,319 long dollar holdings in 654,440
issuers, with 18,055 places where one fund holds another. On top of the
real funds sit a thousand invented clients, each holding between five
and forty of them.

**The question.** For each client, one at a time: the ten issuers you
hold most of, looking through every fund to the bottom. It is the
question a portal asks when a client opens it.

**The answer.** laicai takes 0.28 ms for the median client. SQLite takes
8 times as long, DuckDB 17 times, PostgreSQL 33 times. All four return
the same ten issuers with the same amounts for every client; the widest
gap on any line is one cent, which is the databases' floating point.

![Flattening the quarter](bench/real-flatten.svg)

**The round laicai loses.** Before any client can be asked about, "fund
holds fund holds company" has to become "fund holds company". DuckDB
does the whole quarter in 0.80 s and laicai in 1.30 s. DuckDB uses eight
cores and floating point for it. laicai uses one core, keeps every
weight an integer, shares the rounding out so that each fund's lines sum
to exactly one, refuses a fund that holds itself and fingerprints the
result. It was 1.86 s the first time this was run, and a third of that
went on the day; there is more to find.

| | laicai | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|
| One client, median | 282 µs | 4.87 ms · ×17.30 (16.86 to 17.58) | 2.30 ms · ×8.17 (8.06 to 8.22) | 9.40 ms · ×33.40 (32.43 to 34.03) |
| One client, 99th percentile | 1.05 ms | 7.17 ms · ×6.86 (5.72 to 8.69) | 8.76 ms · ×8.37 (8.26 to 8.59) | 36.1 ms · ×34.51 (33.66 to 35.80) |
| Flatten the quarter | 1.30 s | 802 ms · ×0.62 (0.60 to 0.72) | 9.83 s · ×7.55 (7.30 to 7.65) | 14.8 s · ×11.34 (11.03 to 11.57) |

Medians over ten measured rounds. A ratio is the other engine's time over
laicai's, with the 95% interval of that ratio from ten thousand bootstrap
resamples of the rounds. Every comparison separates completely: no round
of one engine overlaps any round of the other, which for ten rounds a
side is p = 0.00001 on a Mann-Whitney test.

**Kept fair.** Every engine reads the same integers: weights are parts
per billion before any of them opens a file. Each database gets the
query a careful engineer would write, a recursive common table
expression into an indexed table and then a prepared statement per
client; DuckDB runs on every core and PostgreSQL has two gigabytes of
shared buffers. Rounds are interleaved, engine after engine, so that
whatever else the machine was doing fell on all of them, and the first
round is thrown away. The answers are compared, and a fast wrong one
would have been thrown out.

**Not claimed.** These are not wealth platforms, which are closed and
publish nothing that can be rerun; they are the open engines such
platforms are built on. They are general and laicai is not: a database
that did only this could do it as fast. And the machine was a laptop in
use, which the intervals are honest about and the levels are not.

**What the filings found.** Two funds in the quarter own each other. No
finite look-through exists for that, and laicai refused the graph, but
it named sixteen funds: the two in the ring and fourteen that merely
hold one of them. It names the two now. And the kernel that reads an
accumulator as wide as the graph, fine for four thousand issuers, would
have read 654,440 slots for a client who reaches a few thousand; the
one measured here reads only what a portfolio reaches.

## Four ledgers, one race

The book copies [TigerBeetle](https://docs.tigerbeetle.com)'s data model,
so TigerBeetle is the opponent that matters. `scripts/race/run.py` races
the two of them, SQLite and PostgreSQL on the same transfers, and
`scripts/race/report.py` rewrites [`bench/race.json`](bench/race.json)
and the two charts here. laicai runs twice, with settled history in
memory and with it on disk (`serve --history`).

**This replaces an unfair comparison.** An earlier version of this page
said laicai posted transfers 2.8 times as fast as PostgreSQL and 7.9
times as fast as SQLite. The two databases were driven from Python and
laicai from Rust, and TigerBeetle was not there. Those figures are
withdrawn. Every engine is now driven by one Rust program through its
native client.

![Transfers a second, each batch on the disk](bench/race-post.svg)

| | laicai | TigerBeetle | TigerBeetle, 4 clients | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| A million accounts, full batches | 1,458,815 /s | 225,351 /s · ×6.47 (6.22 to 6.76) | 224,035 /s · ×6.51 (6.23 to 6.83) | 153,887 /s · ×9.48 (8.98 to 9.81) | 105,024 /s · ×13.89 (13.51 to 14.33) |
| the same, history on disk | 917,329 /s | ×4.07 (3.7 to 4.31) | ×4.09 (3.7 to 4.35) | ×5.96 (5.36 to 6.28) | ×8.73 (7.98 to 9.19) |
| Ten thousand accounts, full batches | 2,507,650 /s | 872,814 /s · ×2.87 (2.56 to 2.99) | 943,818 /s · ×2.66 (2.43 to 2.74) | 1,369,568 /s · ×1.83 (1.7 to 1.89) | 319,559 /s · ×7.85 (7.28 to 8.14) |
| the same, history on disk | 1,445,611 /s | ×1.66 (1.51 to 1.75) | ×1.53 (1.45 to 1.6) | ×1.06 (1.03 to 1.11) | ×4.52 (4.39 to 4.78) |
| Batches of a hundred | 1,077,394 /s | 158,649 /s · ×6.79 (6.23 to 7.24) | 175,314 /s · ×6.15 (5.75 to 6.45) | 303,895 /s · ×3.55 (3.27 to 3.7) | 117,648 /s · ×9.16 (8.57 to 9.75) |
| the same, history on disk | 887,081 /s | ×5.59 (5.17 to 6.15) | ×5.06 (4.72 to 5.48) | ×2.92 (2.71 to 3.18) | ×7.54 (7.04 to 8.28) |
| One transfer at a time | 25,356 /s | 4,300 /s · ×5.9 (5.64 to 6.4) | 4,386 /s · ×5.78 (5.51 to 6.48) | 14,984 /s · ×1.69 (1.6 to 1.82) | 6,161 /s · ×4.12 (3.88 to 4.57) |
| the same, history on disk | 25,383 /s | ×5.9 (5.67 to 6.39) | ×5.79 (5.55 to 6.49) | ×1.69 (1.6 to 1.82) | ×4.12 (3.89 to 4.53) |
| Slowest full batch in a hundred, a million accounts | 7.3 ms | 53 ms · ×7.21 (6.14 to 8.22) | 191 ms · ×26.12 (21.82 to 30.01) | 79 ms · ×10.78 (9.09 to 12.19) | 138 ms · ×18.95 (15.91 to 21.32) |
| the same, history on disk | 21 ms | ×2.51 (2.29 to 2.74) | ×9.1 (8.33 to 9.97) | ×3.76 (3.39 to 4.06) | ×6.6 (6.03 to 7.06) |
| Ten thousand accounts | 4.2 ms | 19 ms · ×4.6 (4.1 to 4.79) | 68 ms · ×16.23 (14.89 to 17.36) | 9.3 ms · ×2.23 (2.1 to 2.36) | 37 ms · ×8.93 (8.44 to 10.41) |
| the same, history on disk | 17 ms | ×1.15 (0.91 to 1.33), tie | ×4.06 (3.32 to 4.71) | ×0.56 (0.45 to 0.65), **slower** | ×2.23 (1.79 to 2.68) |
| Batches of a hundred | 210 µs | 11 ms · ×54.21 (52.27 to 67.09) | 16 ms · ×76.58 (73.19 to 94.99) | 840 µs · ×4 (3.69 to 4.99) | 1.5 ms · ×7.03 (6.89 to 8.79) |
| the same, history on disk | 547 µs | ×20.85 (20.1 to 22.28) | ×29.45 (27.76 to 31.45) | ×1.54 (1.42 to 1.68) | ×2.7 (2.65 to 2.9) |
| One at a time | 93 µs | 1.5 ms · ×15.91 (14.14 to 17.5) | 2.8 ms · ×30.08 (27.04 to 34.76) | 193 µs · ×2.06 (1.75 to 2.38) | 316 µs · ×3.38 (2.75 to 4.11) |
| the same, history on disk | 92 µs | ×16.22 (14.68 to 17.87) | ×30.68 (27.59 to 35.12) | ×2.1 (1.79 to 2.43) | ×3.45 (2.73 to 4.19) |
| Killed, and answering again | 1.5 s | 15 s · ×9.43 (7.54 to 12.24) | 14 s · ×8.81 (7.47 to 11.66) | 5.1 ms · ×0.0033 (0.0029 to 0.0035), **slower** | 6.1 s · ×3.92 (3.76 to 4.04) |
| the same, history on disk | 431 ms | ×33.83 (25.47 to 44.21) | ×31.61 (24.23 to 43.66) | ×0.012 (0.0097 to 0.013), **slower** | ×14.08 (12.17 to 15.45) |
| On the disk after two million transfers | 258 MB, or 1,403 MB with history on disk | 3,488 MB | 3,564 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. There are 128 such comparisons in
[`race.json`](bench/race.json), so the p values are corrected for all of
them (Holm), and "tie" means the corrected p is above 0.05. laicai posts
more transfers a second than every other engine on every workload, both
ways; the weakest of those 32 results has a corrected p of 0.0015. Batch
times with four clients include waiting behind the other three.

**Read this before the ratios.** They do not say laicai is a better
database than TigerBeetle, because the two are not doing the same work.

- laicai is a library in the client's own process. This is its book and
  journal. A laicai server also signs, logs and syncs a record of every
  answer, which is not measured here. TigerBeetle and PostgreSQL are
  servers, so each batch crosses a socket.
- TigerBeetle writes a replicated log and then its storage, with indexes,
  on pages it can evict. Run as one replica, it pays for that design and
  gets none of the replication. laicai writes one journal and keeps
  everything else in memory, or its accounts and the latest history if the
  rest is on disk.
- The SQLite and PostgreSQL ledgers do less per transfer. They write each
  account once per batch, with its changes added up, keep 64-bit amounts
  and check no limits. laicai and TigerBeetle check every transfer in
  turn. That is why SQLite does so well on a book of few accounts.
- TigerBeetle is built for servers with fast disks and more cores than
  this machine's four, which it shares here with the client.

**Where laicai loses.**

- *Restart, to SQLite.* SQLite answers in 5.1 ms, because it reads only
  what it is asked for. laicai replays its history and takes 1.5 s, or with
  history on disk reads every account and takes 0.43 s. The second follows
  from keeping all accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 17 ms, against 9.3 ms for SQLite and a tie with
  TigerBeetle. At full speed the threads that write history cannot keep up
  on four cores, and now and then a batch waits for them.
- *Disk space.* SQLite needs a third of the room, and a seventeenth of what
  laicai needs with history on disk.

**What changed.** An earlier run of this race had laicai level with SQLite
on hot accounts and single transfers, and slower than three of the four on
pauses. [Decision 0030](decisions/0030-five-upgrades-chosen-by-measurement.md)
says what was done about it and what each part was predicted to do. The old
build against the new, alternating, six rounds each:

| | In memory, before | after | On disk, before | after |
|---|---:|---:|---:|---:|
| A million accounts, full batches | 533,000 /s | 1,494,000 /s | 465,000 /s | 896,000 /s |
| Ten thousand accounts, full batches | 1,371,000 /s | 2,461,000 /s | 843,000 /s | 1,314,000 /s |
| Batches of a hundred | 535,000 /s | 1,056,000 /s | 411,000 /s | 796,000 /s |
| One transfer at a time | 13,600 /s | 26,800 /s | 13,300 /s | 23,500 /s |
| Slowest full batch in a hundred, a million accounts | 59 ms | 6.3 ms | 33 ms | 21 ms |
| The same, ten thousand accounts | 50 ms | 4.1 ms | 27 ms | 19 ms |
| Slowest batch of a hundred transfers | 3.1 ms | 6.2 ms | 3.3 ms | 8.5 ms |
| Killed, and answering again, a million accounts | 3.9 s | 1.6 s | 0.81 s | 0.45 s |

All of these differences have p = 0.002, the least that six rounds against
six can give. One got worse: when the zeroed space in the journal runs out,
one small batch pays for four more megabytes of it.

![From killed to answering again](bench/race-restart.svg)

**Kept fair.** One batch in flight per client. Nothing is acknowledged
before it is on the disk: `fdatasync` for laicai, SQLite
(`synchronous=full`, write-ahead log) and PostgreSQL
(`synchronous_commit=on`), direct I/O for TigerBeetle. Each database
stores a transfer as a row that can be found by its identifier, updates
two balances and refuses unknown accounts. PostgreSQL gets one stored
procedure call per batch and four gigabytes of shared buffers;
TigerBeetle gets a four-gigabyte cache and a second entry with four
clients, because it can work on several requests at once. Rounds are
interleaved and each starts with a different engine. After every round
the engine is killed with SIGKILL and started again, and every
account's balance is held to the other engines'. They agreed every time.

**Not claimed.** The machine was a shared virtual one: four Intel Xeon
cores, 15 GiB, Linux 6.18, ext4. One small `fdatasync` there takes
55 µs, far less than on the laptop in the rest of this page. The reason is
that the machine mounts its disk with `nobarrier`: a sync hands the data to
the virtual disk and does not ask it to empty its own cache. That is the
same for every engine, and it flatters them all. "On the disk" in both races
means as far as that. Where a sync goes all the way, it takes a larger share
and single transfers draw together. SIGKILL
tests a crash of the program and not a power cut. The transfers are
invented, from a fixed seed; the next section has real ones. Versions:
TigerBeetle 0.18.2, SQLite 3.55.0, PostgreSQL 16.16.

## The same race on real payments

Invented transfers spread themselves evenly. Real ones do not. So the race
was run again on USDT and USDC payments from Ethereum, which AWS publishes
in its public blockchain data. `scripts/race/stablecoins.py` fetches 60
days of them, from 1 June 2025: 30.3 million transfers between 5.1 million
accounts. The busiest thousand accounts have half of all movements, and
one account in six moved once. Only totals are kept here, no address and no
transfer.

Three things were made harder for laicai than in the race above.

- **It also runs behind a socket**, in a process of its own like
  TigerBeetle and PostgreSQL, with history on disk.
- **SQLite and PostgreSQL also run with an index for statements**, by
  account and time, which laicai and TigerBeetle always keep. Without it
  they do less work for each transfer.
- **Each engine is asked for statements** after its restart: the ten latest
  movements of each of a thousand accounts.

![Real payments a second, each batch on the disk](bench/race-real-post.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement | On the disk |
|---|---:|---:|---:|---:|---:|
| laicai | 1,788,240 | 8.3 ms | 5.6 s | 1.2 µs | 205 MB |
| laicai, history on disk | 1,608,642 | 15 ms | 388 ms | 21 µs | 998 MB |
| laicai, behind a socket | 1,550,857 | 15 ms | 392 ms | 27 µs | 1,003 MB |
| TigerBeetle | 368,779 | 41 ms | 22 s | 701 µs | 15,463 MB |
| TigerBeetle, 4 clients | 355,729 | 161 ms | 22 s | 736 µs | 15,572 MB |
| SQLite | 223,991 | 54 ms | 1.2 ms | no index | 322 MB |
| SQLite, indexed | 63,842 | 177 ms | 5.7 ms | 20 µs | 698 MB |
| PostgreSQL | 222,863 | 51 ms | 14 s | no index | 3,862 MB |
| PostgreSQL, indexed | 116,259 | 91 ms | 27 s | 66 µs | 6,297 MB |

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.2 (3.9 to 4.6) | ×2.7 (2.5 to 3.1) | ×57 (50 to 63) | ×26 (21 to 28) |
| TigerBeetle, 4 clients | ×4.4 (4.0 to 4.7) | ×11 (10.0 to 12) | ×57 (51 to 63) | ×28 (22 to 30) |
| SQLite | ×6.9 (6.2 to 7.4) | ×3.6 (3.3 to 4.2) | ×0.0032 (0.0029 to 0.0036), **slower** | no index |
| SQLite, indexed | ×24 (22 to 26) | ×12 (11 to 13) | ×0.015 (0.013 to 0.017), **slower** | ×0.74 (0.6 to 0.8), **slower** |
| PostgreSQL | ×7.0 (6.3 to 7.4) | ×3.4 (3.2 to 4.0) | ×35 (32 to 38) | no index |
| PostgreSQL, indexed | ×13 (12 to 14) | ×6.1 (5.6 to 8.2) | ×68 (63 to 71) | ×2.5 (1.9 to 2.7) |

Small batches, in transfers a second, against the same laicai:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,402,928 | 24,227 |
| laicai, history on disk | 1,239,215 | 24,983 |
| laicai, behind a socket | 890,120 | 13,881 |
| TigerBeetle | 87,434 · ×10 (9.8 to 11) | 4,173 · ×3.3 (3.1 to 3.7) |
| TigerBeetle, 4 clients | 91,640 · ×9.7 (9.4 to 10) | 4,366 · ×3.2 (3.0 to 3.5) |
| SQLite | 283,413 · ×3.1 (3.0 to 3.3) | 16,039 · ×0.87 (0.8 to 0.96), **slower** |
| SQLite, indexed | 73,628 · ×12 (11 to 12) | 14,322 · ×0.97 (0.91 to 1.1), tie |
| PostgreSQL | 138,615 · ×6.4 (6.1 to 6.7) | 6,217 · ×2.2 (2.1 to 2.5) |
| PostgreSQL, indexed | 96,938 · ×9.2 (8.7 to 9.6) | 6,098 · ×2.3 (2.1 to 2.5) |

Medians of ten rounds after one thrown away, with the same tests as above.
There are 252 comparisons in [`race-real.json`](bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. laicai is faster in 225, slower in 24 and
tied in 3. After every round all nine agreed on every balance, and on the
statements, except that TigerBeetle's four clients post in no fixed order,
so its statements were not compared then.

**Twice as many.** The first 20 million payments, between 3.7 million
accounts, seven rounds. The indexed databases and the second TigerBeetle
were left out to keep it near an hour:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement | On the disk |
|---|---:|---:|---:|---:|---:|
| laicai | 1,722,830 | 8.3 ms | 12 s | 1.3 µs | 388 MB |
| laicai, history on disk | 1,568,130 | 15 ms | 830 ms | 27 µs | 1,757 MB |
| laicai, behind a socket | 1,416,203 | 16 ms | 831 ms | 30 µs | 1,779 MB |
| TigerBeetle | 280,607 | 53 ms | 3.2 s | 941 µs | 35,745 MB |
| SQLite | 186,381 | 64 ms | 3.9 ms | no index | 633 MB |
| PostgreSQL | 210,023 | 53 ms | 29 s | no index | 7,602 MB |

And against laicai behind a socket:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×5.0 (4.7 to 5.6) | ×3.3 (3.2 to 3.7) | ×3.9 (3.7 to 4.0) | ×31 (29 to 35) |
| SQLite | ×7.6 (7.1 to 8.3) | ×4.0 (3.7 to 4.2) | ×0.0047 (0.0041 to 0.0052), **slower** | no index |
| PostgreSQL | ×6.7 (6.3 to 7.1) | ×3.3 (3.2 to 3.6) | ×35 (34 to 37) | no index |

The lead over TigerBeetle and SQLite in speed is larger than at half the
size; the one over PostgreSQL is about the same. Of the 39 comparisons in
[`race-real-20m.json`](bench/race-real-20m.json) laicai is faster in 35 and
slower in 4: restart against SQLite, all three ways, and **restart against
TigerBeetle with everything in memory**, 12 s against 3.2. TigerBeetle came
back in 22 s at 10 million and in 3.2 s at 20. Probably that depends on how
much it had written since its last checkpoint; it was not looked into.
With history on disk laicai is back in 0.83 s.

**Where laicai loses.**

- *Restart, to SQLite, always.* That is 18 of the 24. It answers in 1 to
  6 ms because it reads only what it is asked for. At 20 million payments
  laicai with everything in memory loses to TigerBeetle too.
- *Statements, to SQLite with its index.* With both in the client's process
  and 10 million payments on disk, 21 µs against 20: a small loss, but a
  real one. Behind a socket laicai takes 27 µs, and nearly all of that is
  the socket. It loses there at every size.
- *One transfer at a time behind a socket, to SQLite in the client's
  process:* 13,900 a second against 16,000. Without the socket laicai does
  25,000.
- *Disk space, to SQLite with history on disk.* 998 MB against 322, or 698
  with its index. With history in memory laicai needs 205.

**Read this with it.** The server behind that socket is a small one written
for the race (`scripts/race/src/served.rs`). It passes batches to the book
and answers. `laicai serve` also checks each caller's rights and signs and
logs every answer, and none of that is timed. The rest of what was said
about the race above holds here too: one shared virtual machine whose syncs
stop at the virtual disk, no replication anywhere, and a book of accounts beside databases that can do
much else.

**An earlier run is not hidden.** The first ten rounds, before runs of
movements had a [filter](decisions/0031-rows-are-packed-by-column.md#what-was-built),
had laicai at 127 µs a statement from disk, slower than PostgreSQL's 64 and
SQLite's 19. The filter was added because of that and everything raced
again. A second attempt stopped in its third round, because the script
restarted PostgreSQL before its shared memory was free. The script was
mended and all ten rounds run anew. The figures here are the last run's.

## Ten times the history

`scripts/race/growth.py` posts two million transfers between a million
accounts and then twenty million, once with everything in memory and once
with settled history on disk ([decision
0017](decisions/0017-settled-history-lives-on-disk.md)). It rewrites
[`bench/growth.json`](bench/growth.json).

| | In memory, 2 M | 20 M | On disk, 2 M | 20 M |
|---|---:|---:|---:|---:|
| Killed, and answering again | 1.6 s | 13.8 s | 0.43 s | 0.52 s |
| Slowest batch | 6.5 ms | 21 ms | 24 ms | 84 ms |
| Slowest batch in a hundred | 6.3 ms | 7.7 ms | 22 ms | 49 ms |
| Memory | 0.76 GB | 5.7 GB | 0.36 GB | 0.42 GB |
| Transfers a second | 1,518,000 | 1,421,000 | 935,000 | 653,000 |
| On the disk, journal included | 0.26 GB | 2.3 GB | 1.4 GB | 9.7 GB |

Medians of three rounds, on the machine of the race. With history on disk,
restart and memory hardly follow it: a fifth more each, for ten times the
transfers. Speed and pauses do. Ten times the history costs 30% of the
speed and the slowest batch is 3.5 times as long, because the merges get
bigger and a client posting as fast as it can has to wait for them.

Before the [five upgrades](decisions/0030-five-upgrades-chosen-by-measurement.md)
twenty million transfers went onto disk at 522,000 a second, with a slowest
batch of 64 ms and 32 ms for the slowest in a hundred. So the new build is a
quarter faster there and **its pauses are longer**. With everything in
memory it is better on every line. The price in disk space is still four
times, because each transfer is kept in the journal, by identifier and
under both of its accounts.

These figures, and those of the race with invented transfers, are from
before rows were [packed by column](decisions/0031-rows-are-packed-by-column.md),
which takes less space and merges faster. They have not been measured again.

**This is the book alone, and so is every restart figure above.** A server
also audits its signed log at a restart, all of it, and that still grows
with every answer given. On a four-core cloud machine, with 528,299 commands
in the journal and 1.18 million entries in the log, the journal alone was
back in 0.58 s, or 0.09 s with `--history`. With the log `laicai serve` took
about 16 s either way, and 1.6 GB of memory with `--history` against 1.9.

## What an agent waits for

**Calls cost more than the tables below say.** Since those runs, the log
also records who asked and what, a second entry for every call. We
measured what that costs by building the code before and after it on one
machine, a shared virtual one with four Intel Xeon cores, 200,000 calls
per tool:

| Tool | median, before → now | 99th | 99.9th |
|---|---|---|---|
| `nav` | 38 → 57 µs | 62 → 89 µs | 79 → 122 µs |
| `exposure` | 48 → 67 µs | 72 → 160 µs | 83 → 194 µs |
| `verify_claims` | 31 → 50 µs | 52 → 80 µs | 60 → 119 µs |

Over HTTP the same machine answers about a sixth fewer requests with 16
agents and a fifth fewer with 256. The machine was shared and each tool
ran once at this length, so trust the medians more than the tails. The
laptop has not been measured again. Its figures, in the rest of this
section, in the next and in the paper, are for the code without the
second entry.

![Latency of a whole call](bench/latency.svg)

A whole call is a line of JSON in and a signed, receipted answer out,
through policy, look-through, minimisation, scrubbing, canonical JSON,
the Merkle log and an Ed25519 signature.

| Tool | median | 99th | 99.9th | worst of 200,000 |
|---|---|---|---|---|
| `nav` | 35 µs | 48 µs | 91 µs | 6.6 ms |
| `exposure` | 40 µs | 51 µs | 78 µs | 3.5 ms |
| `verify_claims` | 28 µs | 38 µs | 52 µs | 0.3 ms |

The worst calls are the operating system taking the core away, not
laicai: they do not grow with the log. The median of the first 25,000
`nav` calls and of the last 25,000, with 175,000 entries already in the
log, is the same 34 to 35 µs.

![Where one call's time goes](bench/call-parts.svg)

Most of a call is not arithmetic on the books. Signing the tree head
costs 11 µs and canonical JSON 8.5 µs. Evaluating the Cedar policy costs
21 µs the first time a session asks a question and 71 ns every time
after, because the decision for a given question is remembered for the
life of the session and of the policy. Checking a capability's signature
costs 31 µs and is paid once per session over stdio, once per request
over HTTP.

## Many agents, one server

![Requests per second over HTTP](bench/load.svg)

| Agents | In memory | p99 | Synced to disk | p50 | p99 |
|---:|---:|---:|---:|---:|---:|
| 1 | 12,661 /s | 0.10 ms | 329 /s | 3.0 ms | 5.0 ms |
| 4 | 19,392 /s | 0.24 ms | 1,079 /s | 4.0 ms | 6.2 ms |
| 16 | 19,361 /s | 0.98 ms | 3,324 /s | 5.0 ms | 7.1 ms |
| 64 | 21,237 /s | 3.3 ms | 10,214 /s | 6.0 ms | 9.0 ms |
| 256 | 23,357 /s | 12.0 ms | 18,958 /s | 13.1 ms | 18.1 ms |

Two things to read off this.

**One agent with a disk gets 329 answers a second, and that is the
disk.** A flush that survives a power cut takes about three
milliseconds on this SSD, and laicai does not let an answer leave before
the record of it is down. No amount of cleverness in the server changes
that number; a disk with a capacitor does.

**The flush is shared.** The server answers everything that is waiting,
flushes once, and then releases the replies, so 256 agents get within a
fifth of what they would get with no disk at all. Before this was built
the durable server did about 340 requests a second with four agents.

There is one writer thread, by design, so the in-memory line is flat
from four agents on: that is one core's worth of signing. A deployment
that needs more than twenty thousand signed answers a second from one
process should sign a head per batch and not per answer. Nobody has
needed it yet.

## The ledger

![Transfers per second, by batch size](bench/ledger.svg)

| | batch | time | rate |
|---|---:|---:|---:|
| Posted transfers, in memory | 8,190 | 1.93 ms | 4.3 M /s |
| Reservations, in memory | 8,190 | 2.18 ms | 3.8 M /s |
| Posted transfers, in memory | 1 | 268 ns | 3.7 M /s |
| Posted transfers, flushed to disk | 1 | 2.34 ms | 427 /s |
| Posted transfers, flushed to disk | 100 | 2.99 ms | 33 K /s |
| Posted transfers, flushed to disk | 8,190 | 6.83 ms | 1.2 M /s |
| Restart: read, checksum and replay a journal | 1,000,000 | 465 ms | 2.2 M /s |

One thread on the laptop, ten thousand accounts, every transfer checked
against the balance rules. For laicai beside other ledgers, see the race
above.

In memory a transfer costs about a quarter of a microsecond whether it
arrives alone or with eight thousand others. Batching buys nothing
there. On disk it buys everything, because the flush costs the same
for one transfer as for a hundred.

## Looking through funds

![Look-through cost per leaf](bench/lens-scale.svg)

| | size | time | rate |
|---|---:|---:|---:|
| Full recomputation, one portfolio | 21,381 leaves | 25 µs | 856 M leaves/s |
| Full recomputation, one large portfolio | 1,011,381 leaves | 1.04 ms | 976 M leaves/s |
| One trade and its reversal, incrementally | 1,000 issuer updates | 27 µs | 37 M updates/s |
| Building the graph | 4,000 issuers, 23 funds | 4.4 ms | |

The cost per leaf is flat at about a nanosecond from twenty thousand
leaves to a million, which is what a single pass over flat arrays
should do.

![Vector kernel against the scalar kernel](bench/lens-vector.svg)
![4,096 portfolios across cores](bench/lens-cores.svg)

The vector kernel, which lays portfolios that hold the same instruments
side by side, is 12 to 25 per cent faster than the scalar one, not the
several times its name might suggest: the scalar loop was already one
the compiler vectorises. Across cores, 4,096 portfolios go 3.6 times
faster on the four fast cores and 4.7 times on all eight, the four slow
ones adding what slow cores add. Both kernels and every thread count
produce the same bytes, and a test holds them to it.

**The incremental view is slower per element than the full kernel.**
The kernel walks a flat array; the incremental view updates per-client
maps. For one large client a full recomputation competes with a delta,
and the planner's cost model knows it.

## The log

![Proofs stay small as the log grows](bench/proofs.svg)

| | size | time |
|---|---:|---:|
| Append (hash, tree, freshness) | 10,000 entries | 7.5 ms, 1.3 M entries/s |
| Sign a tree head | | 11 µs |
| Verify a tree head | | 31 µs |
| Build an inclusion proof | log of 1,000,000 | 1.2 µs |
| Check an inclusion proof | log of 1,000,000 | 4.0 µs |
| Check that a log only grew | log of 1,000,000 | 5.4 µs |
| Audit a whole archive, every signature | 185,465 answers, 118 MB | 1.8 s |
| Restart a server on that archive | the same | 1.9 s |

A thousand times more entries costs a proof a few more hashes. The audit
and the restart check every head's signature, on every core; on one
core the same audit takes about three times as long.

## An office of some size

![One client's calls as the office grows](bench/scale.svg)

The demo office has three clients, which is no test of anything. So
`scripts/corpus.py` writes synthetic offices of any size from a seed,
and the same client is asked the same questions in three of them.

| Clients | Accounts | Office file | Opened in | `nav` | `exposure` | `transactions` |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 36,216 | 3.0 MB | 0.2 s | 139 µs | 152 µs | 100 µs |
| 1,000 | 145,201 | 4.9 MB | 0.6 s | 134 µs | 149 µs | 107 µs |
| 4,000 | 581,834 | 12.7 MB | 2.4 s | 138 µs | 155 µs | 94 µs |

Medians over HTTP with one agent. This client holds about thirty
positions, several of them funds of funds, over 4,250 instruments, so
the answers are four times the size of the demo's and cost about twice
as much. What matters is that the lines are flat: sixteen times the
office, the same call. This sweep was run with other programs busy on
the machine, so read the level with a pinch of salt and the flatness
without one.

They were not flat the first time. See the end of this page.

## The market on a real day of orders

`laicai market` matches orders and settles every trade in the book. Two
questions: is the order book itself fast, and what does settling cost.
`scripts/race-market` asks both on real orders, against the open engines
that could be reached and run: `lobster` 0.7.0 and `orderbook-rs` 0.16.1,
which match and do nothing else, and `exchange-core` 0.5.3, which matches
and keeps every trader's balances, as laicai's market does.

**Orders.** Two days of Polymarket's bitcoin markets from the dataset
`gregyoung14/openmarket-btc-polymarket`: 9 March 2026, 29.2 million
orders across 111 instruments that make 3.4 million trades, and 18 March,
21.9 million orders and 2.6 million trades. No engine was timed on the
second day until the code was finished. The data records sizes at prices and not
orders, so the orders are rebuilt, and
[`scripts/race-market/README.md`](../scripts/race-market/README.md) says
how and what is guessed.

**Machine.** Not the laptop: a rented virtual machine, four cores of an
Intel Xeon at 2.1 GHz, 16 GiB, Linux, other tenants unknown. That shows
in the spread, which is why there are intervals.

**Method.** Every engine reads the same file and must end with the same
digest of every trade: maker, taker, price and quantity, in order within
each instrument. All five did, on both days. Eight interleaved rounds a
day, each starting with a different engine, the first thrown away.
Nothing is written to a disk by any engine. `exchange-core` gets a
warm-up pass first and is timed on its second.

| 9 March, 29.2M orders | median seconds | 95% interval | orders a second |
|---|---|---|---|
| laicai, order book alone | 2.11 | 2.00 to 2.88 | 13,860,000 |
| lobster | 8.02 | 6.95 to 8.12 | 3,640,000 |
| orderbook-rs | 38.31 | 32.06 to 39.95 | 762,000 |
| laicai market, settled, four writers | 10.66 | 9.96 to 10.96 | 2,739,000 |
| exchange-core, its default configuration | 14.04 | 13.66 to 14.94 | 2,081,000 |
| exchange-core, configured for latency | 19.07 | 18.41 to 21.60 | 1,531,000 |
| laicai market, settled, one writer | 32.83 | 29.55 to 33.77 | 889,000 |

| 18 March, 21.9M orders | median seconds | 95% interval | orders a second |
|---|---|---|---|
| laicai, order book alone | 1.86 | 1.55 to 2.17 | 11,756,000 |
| lobster | 5.65 | 5.15 to 5.99 | 3,867,000 |
| orderbook-rs | 27.85 | 25.38 to 30.02 | 785,000 |
| laicai market, settled, four writers | 7.84 | 7.52 to 8.20 | 2,788,000 |
| exchange-core, its default configuration | 12.17 | 11.53 to 12.94 | 1,796,000 |
| exchange-core, configured for latency | 15.67 | 14.13 to 17.09 | 1,395,000 |
| laicai market, settled, one writer | 25.16 | 24.29 to 27.36 | 869,000 |

| times as fast as | 9 March | 18 March |
|---|---|---|
| order book alone, against lobster | 3.8 (2.7 to 4.1) | 3.0 (2.6 to 3.8) |
| order book alone, against orderbook-rs | 18.2 (12.5 to 19.6) | 15.0 (12.2 to 18.9) |
| four writers, against exchange-core default | 1.32 (1.25 to 1.48) | 1.55 (1.43 to 1.70) |
| four writers, against exchange-core for latency | 1.79 (1.69 to 2.14) | 2.00 (1.75 to 2.23) |
| one writer, against exchange-core default | 0.43 (0.41 to 0.48) | 0.48 (0.44 to 0.52) |
| one writer, against exchange-core for latency | 0.58 (0.55 to 0.72) | 0.62 (0.53 to 0.69) |

Intervals are bootstrap intervals for the ratio of medians. Each of the
twelve comparisons is an exact Mann-Whitney test of seven runs against
seven, and in each the two engines' runs do not overlap at all: p is
0.0006, and 0.007 after Holm's correction for twelve. So ten of these
are laicai ahead beyond doubt and two are laicai behind beyond doubt.
`scripts/race-market/report.py` writes these tables from
[`bench/race-market.jsonl`](bench/race-market.jsonl).

**Where laicai is behind.** With one writer the settled market does
under half of what `exchange-core` does. `exchange-core` is a pipeline
over several threads; laicai with one writer is one thread, and that
thread writes five to seven transfers to a double-entry book for an
order that trades once and keeps every one, 9 GiB of history by the end
of the day.
`exchange-core` keeps balances and no history. A profile puts two thirds
of laicai's time in the book and a sixth in the market.

**What four writers means.** A venue is one instrument and its own book,
so instruments share nothing and each can have its own thread; the four
writers are four threads on the same four cores `exchange-core` has. The
price is that a trader's cash in one instrument is not their cash in
another. `exchange-core` holds one balance for a trader across all its
instruments, which is more than laicai's market does today.
`exchange-core`'s third configuration, for throughput, wants more cores
than this machine has and took 69 seconds in its one run.

**Each order, timed.** Three more runs on 9 March with a clock read
around every order, which adds some tens of nanoseconds to each. Medians
of the three:

| | half under | 99% under | 99.9% under |
|---|---|---|---|
| laicai, order book alone | 88 ns | 336 ns | 0.99 µs |
| lobster | 256 ns | 864 ns | 4.9 µs |
| orderbook-rs | 1.0 µs | 6.1 µs | 37 µs |
| laicai market, settled, one writer | 640 ns | 9.2 µs | 45 µs |

`exchange-core` answers on another thread, so this clock cannot time it
and it is left out.

**What changed.** The first run had laicai's order book level with
lobster. Each price held its orders in a sorted map, and a cancel paid
for the search. Orders at a price are now a chain through one slab, a
cancel unlinks in place, and the order book went from 4.4 to 13 million
orders a second.

**What this is not.** Not durable: no engine wrote to a disk, and with
a flush for every order laicai's market did about nine thousand a
second in one short run here, and will until it learns to share a flush
as the ledger's server does. Not every
engine: liquibook and the commercial ones were out of reach. Not real
orders: sizes at prices, with the orders, the trades at the best price
and the traders rebuilt as said. And one market's flow, short-lived
binary markets with prices between one and 999, says little about a
deep equity book.

## What these numbers are not

- **Two small machines.** A laptop, and for the race a shared virtual
  machine. Nothing here was measured on a server of its own or on a disk
  known to have power-loss protection. The shape should carry over; the
  values will not.
- **One process.** `laicai follow` keeps a checked copy after the fact,
  which costs the server nothing; there is no synchronous replication,
  so there is none of its cost in these figures.
- **Synthetic offices.** No real custodian's data was used. The fund
  filings in the first section are real, and so are the payments in one of
  the two races, but those are payments between wallets and not a
  custodian's bookings. The latency and load figures use the small demo
  office, and the size sweep uses
  generated ones, which are tidier than real books.
- **Loopback.** The load test has no network in it.

## What benchmarking found that was not a number

The first run of `verify_claims` took 6.9 ms and grew with every call,
because the set of figures served in a session was a list that never
deduplicated. The first durable load test showed 340 requests a second
with four agents as with one, which is how the shared flush came to be
written. And for a while this page said a lone transfer cost 26 µs:
the benchmark was timing the teardown of ten thousand accounts along
with it.

The first run against a thousand-client office found four more. The
leak check searched each answer once per sensitive string, a third of a
millisecond at that size; it is one automaton now. Valuing a client
walked every instrument the office knew, and listing transactions
walked every posting in the book; both now read the client's own
accounts. And the client's dollars were missing from their net asset
value, because only cash in the reporting currency was counted. That
one was not slow. It was wrong, and no benchmark of a three-client
office with no foreign cash would ever have shown it.

Slow is often wrong, sometimes in the code and sometimes in
the stopwatch, and a chart is a cheap way to be told.
