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

Some of it has been found since ([decision
0032](decisions/0032-where-laicai-still-lost.md)). laicai now goes through
the graph a level at a time on every core, with the same result to the bit.
The filings could not be fetched on the machine where that was measured, so
the table below is still the old build's. On an invented market of the same
size, on four shared cores, the old build took 3.4 s, DuckDB 3.1 s and the
new one 0.55 s.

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
| A million accounts, full batches | 1,607,550 /s | 231,949 /s · ×6.93 (6.82 to 7.09) | 227,411 /s · ×7.07 (6.94 to 7.23) | 161,342 /s · ×9.96 (9.37 to 10.2) | 105,120 /s · ×15.3 (15.2 to 15.5) |
| the same, history on disk | 1,268,806 /s | ×5.47 (5.35 to 5.6) | ×5.58 (5.45 to 5.71) | ×7.86 (7.38 to 8.06) | ×12.1 (11.8 to 12.2) |
| Ten thousand accounts, full batches | 2,961,265 /s | 946,326 /s · ×3.13 (3.02 to 3.23) | 997,612 /s · ×2.97 (2.83 to 3.07) | 1,387,607 /s · ×2.13 (2.07 to 2.18) | 324,614 /s · ×9.12 (8.86 to 9.32) |
| the same, history on disk | 2,287,508 /s | ×2.42 (2.27 to 2.5) | ×2.29 (2.14 to 2.38) | ×1.65 (1.56 to 1.7) | ×7.05 (6.66 to 7.24) |
| Batches of a hundred | 1,421,149 /s | 164,750 /s · ×8.63 (8.4 to 8.97) | 185,345 /s · ×7.67 (7.4 to 8.11) | 316,704 /s · ×4.49 (4.27 to 4.69) | 116,032 /s · ×12.2 (11.8 to 12.9) |
| the same, history on disk | 1,281,644 /s | ×7.78 (7.5 to 7.98) | ×6.91 (6.61 to 7.26) | ×4.05 (3.83 to 4.2) | ×11.1 (10.5 to 11.6) |
| One transfer at a time | 27,733 /s | 4,494 /s · ×6.17 (5.91 to 7.66) | 4,748 /s · ×5.84 (5.63 to 7.26) | 18,568 /s · ×1.49 (1.33 to 1.87) | 6,334 /s · ×4.38 (4.2 to 5.43) |
| the same, history on disk | 27,423 /s | ×6.1 (5.84 to 7.15) | ×5.78 (5.54 to 6.73) | ×1.48 (1.31 to 1.73) | ×4.33 (4.13 to 5.04) |
| Slowest full batch in a hundred, a million accounts | 6.0 ms | 52 ms · ×8.6 (8.15 to 8.98) | 189 ms · ×31.4 (29.7 to 32.1) | 62 ms · ×10.3 (9.78 to 11.2) | 142 ms · ×23.7 (22.4 to 24.1) |
| the same, history on disk | 17 ms | ×3.04 (2.92 to 3.44) | ×11.1 (10.6 to 12.4) | ×3.65 (3.5 to 4.21) | ×8.37 (8.03 to 9.4) |
| Ten thousand accounts | 3.5 ms | 18 ms · ×5.07 (4.49 to 5.4) | 64 ms · ×18.2 (16 to 19.6) | 8.9 ms · ×2.53 (2.24 to 2.69) | 35 ms · ×9.91 (8.72 to 10.9) |
| the same, history on disk | 12 ms | ×1.53 (1.33 to 1.64) | ×5.47 (4.76 to 5.9) | ×0.76 (0.66 to 0.82), **slower** | ×2.99 (2.6 to 3.27) |
| Batches of a hundred | 150 µs | 11 ms · ×76.3 (65.8 to 86.5) | 15 ms · ×103 (88.3 to 115) | 790 µs · ×5.26 (4.31 to 5.83) | 1.6 ms · ×10.5 (8.92 to 12.8) |
| the same, history on disk | 186 µs | ×61.7 (54.5 to 70.6) | ×83.2 (72.1 to 94.1) | ×4.26 (3.57 to 4.77) | ×8.47 (7.31 to 10.4) |
| One at a time | 70 µs | 1.4 ms · ×20.7 (19 to 22.4) | 2.6 ms · ×37.3 (34.2 to 40.8) | 139 µs · ×2 (1.77 to 2.21) | 251 µs · ×3.6 (3.3 to 3.95) |
| the same, history on disk | 75 µs | ×19.2 (18.2 to 21.1) | ×34.8 (32.7 to 38.2) | ×1.86 (1.67 to 2.07) | ×3.35 (3.16 to 3.69) |
| Killed, and answering again | 1.4 s | 13 s · ×9.16 (7.96 to 10.9) | 13 s · ×9.23 (8.71 to 10.7) | 4.9 ms · ×0.0035 (0.0034 to 0.0037), **slower** | 5.9 s · ×4.18 (4.11 to 4.43) |
| the same, history on disk | 196 ms | ×66 (57.3 to 78.3) | ×66.6 (62.6 to 77.1) | ×0.025 (0.024 to 0.026), **slower** | ×30.2 (29.5 to 31.9) |
| On the disk after two million transfers | 19 MB, or 143 MB with history on disk | 3,487 MB | 3,546 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. There are 144 such comparisons in
[`race.json`](bench/race.json), so the p values are corrected for all of
them (Holm), and "tie" means the corrected p is above 0.05. laicai posts
more transfers a second than every other engine on every workload, both
ways; the weakest of those 32 results has a corrected p of 0.0016. Batch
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

- *Restart, to SQLite.* SQLite answers in 4.9 ms, because it reads only
  what it is asked for. laicai replays its history and takes 1.4 s, or with
  history on disk reads every account and takes 0.2 s. The second follows
  from keeping all accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 12 ms, against 8.9 ms for SQLite. At full speed the threads
  that write history cannot keep up on four cores, and now and then a batch
  waits for them.
- *Disk space, with history on disk.* 143 MB against 84 for SQLite, which
  has no index for statements here. Without that history laicai needs 19 MB.
  Invented transfers are kind to it, because they pack well; real ones take
  more, as the next section shows.

**What changed.** The table is from the build of [decision
0032](decisions/0032-where-laicai-still-lost.md). The same race the day
before had laicai's history on disk at 917,000 transfers a second between a
million accounts, 431 ms to restart and 1,403 MB.

A run before that had laicai level with SQLite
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

All 252 comparisons at once, from every workload and every way laicai runs.
Opened by itself, [the picture](bench/race-real-all.svg) says what each dot
is. `scripts/race/pictures.py` draws it from
[`bench/race-real.json`](bench/race-real.json).

![Every comparison, one dot each: 230 won, 2 level, 20 lost, 18 of them restarts against SQLite](bench/race-real-all.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement | On the disk |
|---|---:|---:|---:|---:|---:|
| laicai | 1,719,999 | 7.7 ms | 6.1 s | 1.3 µs | 121 MB |
| laicai, history on disk | 1,336,518 | 17 ms | 257 ms | 6.7 µs | 640 MB |
| laicai, behind a socket | 1,292,622 | 18 ms | 267 ms | 12 µs | 642 MB |
| TigerBeetle | 325,906 | 46 ms | 22 s | 724 µs | 15,468 MB |
| TigerBeetle, 4 clients | 316,704 | 185 ms | 24 s | 769 µs | 15,529 MB |
| SQLite | 200,999 | 61 ms | 1.7 ms | no index | 322 MB |
| SQLite, indexed | 57,737 | 209 ms | 6.3 ms | 21 µs | 698 MB |
| PostgreSQL | 207,774 | 61 ms | 14 s | no index | 3,862 MB |
| PostgreSQL, indexed | 105,454 | 119 ms | 27 s | 77 µs | 6,297 MB |

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.0 (3.7 to 4.4) | ×2.6 (2.5 to 2.9) | ×82 (74 to 89) | ×59 (30 to 66) |
| TigerBeetle, 4 clients | ×4.1 (3.7 to 4.5) | ×11 (9.6 to 11) | ×88 (77 to 99) | ×63 (32 to 69) |
| SQLite | ×6.4 (5.8 to 7.1) | ×3.5 (3.3 to 3.8) | ×0.0063 (0.0053 to 0.01), **slower** | no index |
| SQLite, indexed | ×22 (21 to 25) | ×12 (11 to 12) | ×0.024 (0.021 to 0.026), **slower** | ×1.7 (0.87 to 1.8), tie |
| PostgreSQL | ×6.2 (5.9 to 7.0) | ×3.5 (3.2 to 3.8) | ×53 (48 to 60) | no index |
| PostgreSQL, indexed | ×12 (11 to 13) | ×6.8 (6.3 to 7.1) | ×102 (92 to 111) | ×6.2 (3.0 to 6.8) |

Small batches, in transfers a second, against the same laicai:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,249,605 | 24,598 |
| laicai, history on disk | 1,127,554 | 23,807 |
| laicai, behind a socket | 889,123 | 15,732 |
| TigerBeetle | 80,738 · ×11 (10 to 11) | 3,769 · ×4.2 (4.0 to 4.6) |
| TigerBeetle, 4 clients | 85,814 · ×10 (9.8 to 11) | 3,905 · ×4.0 (3.8 to 4.5) |
| SQLite | 264,645 · ×3.4 (3.2 to 3.6) | 14,564 · ×1.1 (1.0 to 1.2) |
| SQLite, indexed | 67,947 · ×13 (12 to 14) | 12,676 · ×1.2 (1.2 to 1.4) |
| PostgreSQL | 128,849 · ×6.9 (6.3 to 7.2) | 5,485 · ×2.9 (2.8 to 3.5) |
| PostgreSQL, indexed | 88,782 · ×10 (9.4 to 11) | 5,547 · ×2.8 (2.6 to 3.2) |

Medians of ten rounds after one thrown away, with the same tests as above.
There are 252 comparisons in [`race-real.json`](bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. laicai is faster in 230, slower in 20 and
tied in 2. After every round all nine agreed on every balance, and on the
statements, except that TigerBeetle's four clients post in no fixed order,
so its statements were not compared then.

**Twice as many.** The first 20 million payments, between 3.7 million
accounts, seven rounds, measured before [decision
0032](decisions/0032-where-laicai-still-lost.md) and not again since. The
indexed databases and the second TigerBeetle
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

- *Restart, to SQLite, always.* That is 18 of the 20. It answers in 1 to
  6 ms because it reads only what it is asked for. laicai reads every account
  first, which takes it 0.26 s here. With everything in memory it does all
  the payments again, and at 20 million loses to TigerBeetle too.
- *Statements of a small book, behind a socket, to SQLite in the client's
  process.* That is the other two. The books of the small batches fit in
  SQLite's cache, and the socket alone costs more than its answer. At 10
  million payments the two are level this way, and without the socket laicai
  takes a third of the time.
- *Disk space, to SQLite without its index, with history on disk.* 640 MB
  against 322, and such an SQLite has no quick way to a statement. With the
  index it needs 698. With history in memory laicai needs 121.

**Read this with it.** The server behind that socket is a small one written
for the race (`scripts/race/src/served.rs`). It passes batches to the book
and answers. `laicai serve` also checks each caller's rights and signs and
logs every answer, and none of that is timed. The rest of what was said
about the race above holds here too: one shared virtual machine whose syncs
stop at the virtual disk, no replication anywhere, and a book of accounts beside databases that can do
much else.

**What changed since the last run.** This table was first published a day
earlier, for the build before [decision
0032](decisions/0032-where-laicai-still-lost.md). laicai then lost 24 of the
252 comparisons: statements from disk took 21 µs against 20 for SQLite,
single transfers behind a socket were slower than SQLite without one, and
history on disk took 998 MB. Rates are lower this time for every engine, by
7 to 12% for the others and by 4 to 17% for laicai with full batches: the
machine is a shared one. That is why engines are compared within a run and
never between two.

The two builds of laicai were therefore also raced against each other,
taking turns, with history on disk and these 10 million payments:

| | Before | After |
|---|---:|---:|
| Transfers a second, 7 rounds | 1,693,000 | 1,628,000 |
| Slowest batch in a hundred, 7 rounds | 13.5 ms | 14.9 ms |
| Killed, and answering again, 5 rounds with the build of the race | 367 ms | 237 ms |
| A statement, in the same 5 rounds | 20 µs | 6.4 µs |

So the new one loads 4% slower. That is the price of packing the journal and
the history more tightly and of writing down each movement's predecessor. It
was 7% in the build that ran the race above; packing a batch has become
quicker since. With history in memory nothing was lost: 1,883,000 before and
1,941,000 after, in three rounds.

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
also audits its signed log at a restart. It used to check every signature in
it, which took about 16 s for 1.18 million entries. Now the log records its
own digest as it grows, and a restart that finds the file unchanged up to
there checks only what follows. For a log of 200,000 answers, on the
four-core machine of the race, that took 0.12 to 0.17 s where the full audit
took 4.2 to 5.4. A file that differs by one byte gets the full audit.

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

The build that became 0.1.0 was timed three times more on a machine of the
same kind (`cargo run --release -p laicai-sim --example latency -- 200000`).
The medians agree to within 3%, the tails do not, so the middle run of three
stands here with the range beside it:

| Tool | median | 99.9th |
|---|---|---|
| `nav` | 58 µs (57 to 58) | 114 µs (89 to 145) |
| `exposure` | 67 µs (67 to 68) | 130 µs (114 to 150) |
| `verify_claims` | 50 µs (49 to 50) | 86 µs (79 to 125) |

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
[`bench/race-market.jsonl`](bench/race-market.jsonl). The rounds were
run one commit before the book's packed rows were merged in; three
rounds afterwards fell inside the same intervals. A guard a reviewer
asked for went in after that and costs the order book one lookup for
each order that waits: three runs with it took 2.4 to 2.6 seconds on
9 March, inside the interval and at its slower end.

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

### The same race on the chain's own record of trades

The orders above are rebuilt from sizes at prices, and the traders are
invented. The dataset `TimeSeventeen/Polymarket-v1` (arXiv 2606.04217) is
the other half of the truth: every fill Polymarket's first exchange
settled on the chain, with the wallet that made it and the wallet that
took it. It has no orders and no cancels. So each maker's order is placed
as it was filled, and then the taker's one order takes them all, and an
engine must report exactly one trade for every row of the day
(`scripts/race-market/fills.py`). Every order here trades. That is the
hardest flow there is for an engine that settles, and the kindest to one
that only matches.

The same two days: 9 March 2026 is 5.76 million fills among 101,068
wallets in 14,956 tokens, 9.2 million orders; 18 March is 6.55 million
fills, 101,256 wallets, 19,505 tokens, 10.5 million orders. Same machine,
same method, thirteen rounds with the first thrown away, and all five
engines agreed on every trade of both days. Each trader is given money
in each token they come to before the clock starts, in every engine.

| 9 March, 9.2M orders | median seconds | 95% interval | orders a second |
|---|---|---|---|
| laicai, order book alone | 0.65 | 0.64 to 0.70 | 14,102,000 |
| laicai market, settled, four writers | 3.72 | 3.15 to 3.91 | 2,462,000 |
| exchange-core, its default configuration | 4.35 | 4.09 to 4.69 | 2,106,000 |
| exchange-core, configured for latency | 4.92 | 4.32 to 5.36 | 1,861,000 |
| lobster | 6.61 | 6.36 to 6.93 | 1,385,000 |
| laicai market, settled, one writer | 14.23 | 13.31 to 15.73 | 644,000 |
| orderbook-rs | 17.10 | 16.11 to 18.71 | 536,000 |

| 18 March, 10.5M orders | median seconds | 95% interval | orders a second |
|---|---|---|---|
| laicai, order book alone | 0.75 | 0.73 to 0.77 | 14,051,000 |
| laicai market, settled, four writers | 4.27 | 3.95 to 4.48 | 2,466,000 |
| exchange-core, its default configuration | 5.15 | 4.83 to 5.28 | 2,043,000 |
| exchange-core, configured for latency | 5.44 | 4.37 to 5.90 | 1,937,000 |
| lobster | 7.36 | 7.10 to 7.87 | 1,431,000 |
| laicai market, settled, one writer | 15.53 | 14.68 to 17.98 | 678,000 |
| orderbook-rs | 20.73 | 19.59 to 21.53 | 508,000 |

| times as fast as | 9 March | 18 March | after Holm |
|---|---|---|---|
| order book alone, against lobster | 10.2 (9.4 to 10.8) | 9.8 (9.4 to 10.5) | p < 0.0001 both days |
| order book alone, against orderbook-rs | 26.3 (24.0 to 29.0) | 27.7 (25.8 to 29.0) | p < 0.0001 both days |
| four writers, against exchange-core default | 1.17 (1.07 to 1.41) | 1.21 (1.11 to 1.30) | p = 0.0002 and p < 0.0001 |
| four writers, against exchange-core for latency | 1.32 (1.14 to 1.57) | 1.27 (1.01 to 1.42) | p < 0.0001 and p = 0.007 |
| one writer, against exchange-core default | 0.31 (0.27 to 0.35) | 0.33 (0.28 to 0.36) | p < 0.0001 both days |
| one writer, against exchange-core for latency | 0.35 (0.29 to 0.38) | 0.35 (0.27 to 0.38) | p < 0.0001 both days |

The order book is ten times lobster here and was three times on the
other flow: there are fifteen thousand books here and each is nearly
empty, so what a book costs to keep probably counts for more than how it
searches. lobster was not profiled to find out.

On four cores the settled market is now ahead of `exchange-core` on both
days. It was not when this race was first run: the two could not be told
apart (0.92 and 1.02 times, p = 0.38 and 1), and one writer did a
quarter of `exchange-core`'s work. An order that took from one other was
five transfers in the book, and the first of the five held the order's
money only to let it go in the same chain. Now an order that trades, and
whose trader can cover all of it, pays what it meets directly: three
transfers, and 2n+1 for n fills where there were 3n+2
([0038](decisions/0038-an-order-that-trades-pays-directly.md)). The book
also keeps its list of steps to take back from one batch to the next,
and the market keeps an order's plan and chain for the next order.
Counted by callgrind, an order costs two fifths fewer instructions than
it did.

The machine was quicker on the evening of the second race than on the
morning of the first, for every engine: `exchange-core` took 6.72
seconds for 9 March then and 4.35 now with nothing of its own changed.
So read the ratios, which are taken within one race with the engines in
turn, and not one race's seconds against the other's.

One writer still does a third of what `exchange-core` does, and that is
not noise. The book writes down every transfer and keeps it, nine
gigabytes for one of these days, and `exchange-core` keeps balances and
no history. Four writers are four books on four cores.

#### Every month the dataset has

Two days are two days. The dataset runs from November 2022 to April
2026, in two cleaned layers: trades of two-outcome markets and trades of
markets with many outcomes. The busiest day of each month was taken from
each layer, 71 days, 33.2 million fills, 55.6 million orders, from a day
of fifteen orders to one of 10.7 million. A few early rows have one
wallet on both sides; no market lets a trader meet their own order, so
those 6,736 rows of 22.5 million were left out. Five rounds with the
first thrown away, and a day's time for an engine is the median of the
other four. All five engines agreed on every trade of every day.

| all 71 days | seconds | orders a second |
|---|---|---|
| laicai, order book alone | 4.1 | 13,613,000 |
| laicai market, settled, four writers | 26.7 | 2,087,000 |
| exchange-core, its default configuration | 40.5 | 1,373,000 |
| exchange-core, configured for latency | 46.9 | 1,187,000 |
| lobster | 60.4 | 922,000 |
| laicai market, settled, one writer | 97.7 | 569,000 |
| orderbook-rs | 112.3 | 495,000 |

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against lobster | 14.8 | 13.2 to 18.3 | 71 of 71 | 1.5e-12 |
| order book alone, against orderbook-rs | 27.5 | 24.6 to 29.1 | 71 of 71 | 1.5e-12 |
| four writers, against exchange-core default | 1.52 | 1.33 to 2.02 | 69 of 71 | 1.5e-12 |
| four writers, against exchange-core for latency | 1.76 | 1.50 to 2.44 | 69 of 71 | 1.5e-12 |
| one writer, against exchange-core default | 0.41 | 0.35 to 0.59 | 57 of 71 | 3.5e-06 |
| one writer, against exchange-core for latency | 0.48 | 0.40 to 0.72 | 59 of 71 | 3.5e-07 |

The interval is from 10,000 resamples of the days, and the test is
Wilcoxon's signed-rank test over the days, on each day's ratio
(`scripts/race-market/across.py`).

Two things in that table flatter laicai and should be read with it.
A Java engine starts slowly: on a day of a few thousand orders
`exchange-core` is timed before its compiler has warmed, and loses by
five times or fifty for that reason and no other. That is why one writer
wins 57 days and still takes more than twice the time over all of them.
Left to the 39 days of 100,000 orders or more, which are 99 orders in
every 100, four writers are 1.47 times `exchange-core` (1.29 to 1.94)
and ahead on 37 days, with p below a billionth; one writer is 0.40
times, and the count of days it wins says nothing either way (p = 0.9).

The second is the years. The lead narrows as the days grow:

| year | days | orders | four writers against exchange-core default | one writer against it |
|---|---|---|---|---|
| 2024 | 24 | 4.0 million | 3.54 | 1.42 |
| 2025 | 24 | 11.2 million | 2.79 | 0.87 |
| 2026 | 8 | 40.4 million | 1.09 | 0.28 |

On the eight days of 2026, which are most of the orders, four writers
are ahead by a tenth, and on the two of them raced thirteen times above,
by a sixth to a fifth. The more a day holds, the more the book's kept
history weighs. The two days four writers lose are the two days of 2026
from the many-outcome layer, about two million orders each. The order
book alone does not narrow: it is thirteen to nineteen times lobster in
each of those years.

The measurements are in
[`bench/race-market-v1.jsonl`](bench/race-market-v1.jsonl) and
[`bench/race-market-v1-wide.jsonl`](bench/race-market-v1-wide.jsonl):
times, counts and a digest of the trades for each run, and no row of the
dataset.

The dataset is licensed for use that is not commercial (CC BY-NC 4.0).
None of it is in this repository, and a wallet is a number here and its
address is written nowhere.

### When a few instruments are most of the day

Polymarket's days are spread over thousands of markets. Hyperliquid's
own perpetuals are not: of about 185 contracts, five are over half of a
day. Four of its days, each the record of fills turned into orders as
above (`Hydromancer/hyperliquid-reservoir`, CC BY 4.0, 26.9 million
orders in all), took four writers 1.37 times as long as `exchange-core`
while instrument `i` went to writer `i mod 4`, which gave one writer up to
42% of the orders. They lost three of the days and drew one.

Now the orders waiting are taken as a round, sorted by instrument, and
the longest pile goes to the first free thread
([0043](decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md)).
The clock takes in the sorting. Five rounds of the race with the first
thrown away, the engines in turn, and every engine agreed on every trade:

| median seconds | 2025-11, 7.4M | 2026-01, 5.4M | 2026-03, 4.1M | 2026-12, 10.0M | all four |
|---|---|---|---|---|---|
| laicai, four threads, 65,536 a round | 2.96 | 2.03 | 1.66 | 4.40 | 11.05 |
| exchange-core, its default configuration | 3.29 | 2.48 | 1.89 | 4.40 | 12.06 |
| laicai, four threads, 16,384 a round | 3.33 | 2.25 | 1.79 | 4.81 | 12.18 |
| exchange-core, configured for latency | 3.58 | 3.22 | 2.68 | 4.93 | 14.40 |
| laicai, four writers, dealt out by number | 4.99 | 2.50 | 2.55 | 6.42 | 16.46 |

| times as fast as, all four days | 65,536 a round | 16,384 a round |
|---|---|---|
| laicai, dealt out by number | 1.49 (1.42 to 1.63) | 1.35 (1.29 to 1.49) |
| exchange-core, its default configuration | 1.09 (1.03 to 1.13) | 0.99 (0.94 to 1.03) |
| exchange-core, configured for latency | 1.30 (1.19 to 1.39) | 1.18 (1.08 to 1.26) |

The intervals are from 10,000 resamples of the four kept runs of each
engine and day, so they speak for these four days and this machine and
not for days in general.

**Read the two columns together.** A longer round is faster and its first
order waits longer for its answer. `exchange-core` keeps up to 16,384
orders in flight in its default configuration, 2,048 when configured for
latency and 65,536 for throughput, which wants more cores than there are
here. With as many in hand as the default, laicai is level with it and
not ahead. On the largest day it is level with the longer round too.

One thread, which has nobody to share with, gains as well: it does all of
one instrument's orders of a round with that instrument's books in its
cache. Over the four days, four rounds with the first thrown away, it
takes 30.3 seconds in rounds of 65,536 and 43.2 in the order of the file:
1.42 times as fast (1.28 to 1.61).

The same race with the hot code of
[pull request 23](https://github.com/zauberstern/laicai/pull/23) merged
in, seven rounds with the first thrown away: 1.17 times the default
configuration (1.12 to 1.23) at 65,536 a round and 1.06 (1.01 to 1.11) at
16,384.

One correction to the client: the clock for every Rust engine, laicai's
and the others', used to run on while its books were given back to the
machine, and now stops when the last order is done, as it does for
`exchange-core`. The tables further up were measured before that. In a
few runs on two of these days it was about 4% of the settled market's
time, against laicai; for the engines that only match it was not measured.

The measurements are in
[`bench/race-market-floor.jsonl`](bench/race-market-floor.jsonl),
[`bench/race-market-floor-one.jsonl`](bench/race-market-floor-one.jsonl) and
[`bench/race-market-floor-0042.jsonl`](bench/race-market-floor-0042.jsonl).

## A training ground for agents

`laicai gym` lets agents trade among the recorded orders of a day, in the
market's own order book, with every trade and fee booked. Two questions:
how fast can an agent be trained on it, and does an agent learn anything
there. What would count as winning was written down before either was
measured, as were the days, the agents and the comparisons.

**Machine.** A rented virtual machine without a graphics card, four cores
of an Intel Xeon at 2.3 GHz, 16 GiB, Linux.

### How fast

JaxMARL-HFT is an open simulator built for just this, training agents on
recorded orders at speed. **It is made for graphics cards, and this machine has none**, so
this says who is faster on a processor and nothing more. We expect to lose
on a graphics card, where one instruction moves thousands of its games,
and have not measured it.

Ten rounds, the sides taking turns in an order drawn by lot, each with the
number of environments that had been found fastest for it (4 for
JaxMARL-HFT; 64 for laicai's steps and 1,024 for its training):

| steps a second | mean | lowest to highest | laicai is faster by |
|---|---:|---:|---:|
| **training**, laicai | 21,821 | 20,398 to 23,186 | |
| **training**, JaxMARL-HFT | 1,063 | 962 to 1,273 | 20.7 (19.7 to 21.6) |
| steps alone, laicai | 32,929 | 30,672 to 38,453 | |
| steps alone, JaxMARL-HFT | 1,135 | 1,051 to 1,430 | 29.1 (27.9 to 30.4) |
| steps alone, tradefloor | 4,640 | 3,869 to 5,396 | 7.1 (6.7 to 7.5) |
| steps alone, ABIDES | 66 | 48 to 94 | 518 (453 to 583) |

The intervals are 95% for all three comparisons of steps together, from
resampling rounds; every one is at p < 0.001 after Holm's correction.

Only the comparison with JaxMARL-HFT is on the same terms: the same eight
markets of 7 March 2026, 100 recorded acts a step, one market maker with
the same eight inputs and ten choices, the same network, update and
settings. Of 436 best prices after a step, its book and the recording
agree on 432. The others cannot replay these days. A step of ABIDES is 40
seconds of its own simulated market, in which about 98 orders and cancels
arrive; a step of tradefloor is its default one. Those two rows say how
long one waits for a step and not who does the same work faster.

What laicai does more of in a step: it keeps the whole book and not a
hundred orders a side, in 64-bit numbers, and books every trade. Its
opponent's work is shaped for another machine.

### Whether agents learn

Two tasks. The **maker** has five minutes to earn by waiting on both sides,
holding at most 500 shares. The **execution** agent has two minutes to buy
or sell 1,000 shares, scored against the middle price on arrival. Takers
pay the venue's fee, and what is open at the end is closed in the book at
what that costs. Ten networks for each task were trained by PPO on six
days in March, two million steps each; settings and simple rules were
chosen on three later days, and twenty days after those were opened once,
at the end. Dollars a game, the mean of twenty days:

| | maker | execution |
|---|---:|---:|
| does nothing | **0.00** | -31.39 (-34.09 to -29.17) |
| simple rule: two cents behind the best | -17.30 (-18.49 to -16.06) | |
| simple rule: wait at the best price, cross at the end | | -23.63 (-25.26 to -21.96) |
| a tenth every twelve seconds (TWAP) | | **-19.72** (-20.18 to -19.28) |
| PPO, mean of ten networks | -5.87 | -23.43 |
| PPO, its best and its worst network | 0.00 and -19.86 | -20.84 and -31.11 |

PPO against each, resampling days and networks, 95% intervals each on its
own, p corrected for the five comparisons:

| | dollars a game | p |
|---|---|---:|
| execution, against doing nothing | +7.96 (5.18 to 11.13) | 0.0005 |
| execution, against waiting | +0.20 (-2.02 to 1.96) | 0.79 |
| execution, against TWAP | **-3.70** (-6.06 to -1.70) | 0.002 |
| maker, against the simple rule | +11.43 (4.77 to 16.85) | 0.007 |
| maker, against doing nothing | **-5.87** (-12.63 to 0.00) | 0.03 |

**Execution can be learned, and a schedule is still better.** The trained
agent saves a quarter of what doing nothing costs, is no better than
waiting at the best price, and loses to taking a tenth every twelve
seconds. On the tuning days waiting had looked better than TWAP; on the
twenty others it was not.

**Nobody made money by making a market.** Every simple rule tried lost on
the tuning days. Seven of the ten networks learned not to quote at all,
which is the best score in the table, and the three that quoted lost about
$20 a game. No sentence here says that learned trading earns anything.

**By the rule written down before,** the training ground was to win if it
trains faster and if in both tasks something beats doing nothing after
fees. It trains faster, and only one of the two tasks passes. The spread
between networks is 2.82 in execution, well below the distance of 7.96
from doing nothing. In the maker task it is 9.46 against 5.87: which
network one happens to train matters more there than having trained one, so
the maker task does not tell a good agent from a poor one except by how
soon it stops.

### What this does not show

- **The recording does not react.** Whoever would have cancelled on seeing
  an agent's order does not. An agent that did well here has done well
  against a recording.
- **One kind of market.** Fifteen-minute bitcoin markets of one venue, in
  two months. Most markets of a day were left out because the source had
  holes in them of a minute or more, 15 to 40 of 45 to 100 a day remain.
- **The orders are rebuilt.** The source says what size waits at a price,
  not whose. 7% of what was traded finds nobody in the rebuilt book, and
  12% meets an order at a better price that the source had not yet
  reported gone.

The measurements are in [`bench/race-gym.jsonl`](bench/race-gym.jsonl) and
[`bench/learn-gym.jsonl`](bench/learn-gym.jsonl), and how to repeat them is
in [`scripts/race-gym`](../scripts/race-gym/README.md). None of the
recorded days is in this repository.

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
