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
and the two charts here. laicai runs with settled history in memory and with
it on disk (`serve --history`).

**This replaces an unfair comparison.** An earlier version of this page
said laicai posted transfers 2.8 times as fast as PostgreSQL and 7.9
times as fast as SQLite. The two databases were driven from Python and
laicai from Rust, and TigerBeetle was not there. Those figures are
withdrawn. Every engine is now driven by one Rust program through its
native client.

![Transfers a second, each batch on the disk](bench/race-post.svg)

| | laicai | TigerBeetle | TigerBeetle, 4 clients | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| A million accounts, full batches | 1,531,012 /s | 213,795 /s · ×7.16 (6.79 to 7.48) | 216,313 /s · ×7.08 (6.81 to 7.47) | 153,298 /s · ×9.99 (9.46 to 10.4) | 104,281 /s · ×14.7 (14.3 to 15.2) |
| the same, history on disk | 1,166,979 /s | ×5.46 (5.15 to 5.68) | ×5.39 (5.17 to 5.68) | ×7.61 (7.2 to 7.91) | ×11.2 (10.8 to 11.5) |
| Ten thousand accounts, full batches | 3,009,384 /s | 916,968 /s · ×3.28 (3.2 to 3.37) | 981,620 /s · ×3.07 (2.99 to 3.16) | 1,376,026 /s · ×2.19 (2.14 to 2.24) | 326,106 /s · ×9.23 (9.04 to 9.4) |
| the same, history on disk | 2,345,943 /s | ×2.56 (2.52 to 2.63) | ×2.39 (2.35 to 2.47) | ×1.7 (1.69 to 1.75) | ×7.19 (7.12 to 7.33) |
| Batches of a hundred | 1,359,070 /s | 155,684 /s · ×8.73 (8.45 to 9.53) | 169,696 /s · ×8.01 (7.75 to 8.82) | 292,018 /s · ×4.65 (4.45 to 5.13) | 116,106 /s · ×11.7 (11.5 to 13) |
| the same, history on disk | 1,246,064 /s | ×8 (7.51 to 8.24) | ×7.34 (6.87 to 7.69) | ×4.27 (3.96 to 4.44) | ×10.7 (10.1 to 11.5) |
| One transfer at a time | 25,593 /s | 4,234 /s · ×6.05 (5.67 to 7.64) | 4,383 /s · ×5.84 (5.53 to 7.38) | 15,164 /s · ×1.69 (1.58 to 2.14) | 6,109 /s · ×4.19 (3.92 to 5.3) |
| the same, history on disk | 24,221 /s | ×5.72 (5.48 to 5.87) | ×5.53 (5.34 to 5.69) | ×1.6 (1.53 to 1.66) | ×3.96 (3.79 to 4.05) |
| Slowest full batch in a hundred, a million accounts | 6.4 ms | 56 ms · ×8.81 (8.27 to 9.31) | 195 ms · ×30.8 (29.4 to 32.8) | 76 ms · ×12 (11.4 to 12.9) | 139 ms · ×21.9 (21.1 to 22.8) |
| the same, history on disk | 18 ms | ×3.12 (2.62 to 3.49) | ×10.9 (9.2 to 12.2) | ×4.25 (3.58 to 4.79) | ×7.76 (6.55 to 8.6) |
| Ten thousand accounts | 4.8 ms | 18 ms · ×3.72 (3.63 to 3.91) | 66 ms · ×13.9 (13.4 to 14.5) | 9.3 ms · ×1.95 (1.88 to 2.07) | 34 ms · ×7.18 (6.94 to 7.48) |
| the same, history on disk | 11 ms | ×1.62 (1.59 to 1.69) | ×6.04 (5.82 to 6.26) | ×0.85 (0.82 to 0.9), **slower** | ×3.12 (3.06 to 3.23) |
| Batches of a hundred | 165 µs | 12 ms · ×70.8 (61.3 to 78.8) | 17 ms · ×103 (87.5 to 114) | 849 µs · ×5.13 (4.43 to 5.8) | 1.5 ms · ×8.88 (7.71 to 10.6) |
| the same, history on disk | 222 µs | ×52.8 (45.7 to 60) | ×76.6 (66.3 to 86.5) | ×3.83 (3.33 to 4.39) | ×6.63 (5.76 to 8) |
| One at a time | 91 µs | 1.5 ms · ×16.4 (14.6 to 21.1) | 2.7 ms · ×29.8 (26.6 to 38.6) | 165 µs · ×1.82 (1.62 to 2.37) | 258 µs · ×2.85 (2.53 to 3.66) |
| the same, history on disk | 92 µs | ×16.1 (14.6 to 16.9) | ×29.2 (26.5 to 30.9) | ×1.79 (1.6 to 1.98) | ×2.8 (2.54 to 2.95) |
| Killed, and one balance, a million accounts | 5.9 ms | 13 s · ×2,130 (2,007 to 2,385) | 15 s · ×2,512 (2,214 to 2,898) | 5.4 ms · ×0.91 (0.85 to 0.94), **slower** | 6.2 s · ×1,059 (1,025 to 1,084) |
| the same, history on disk | 772 µs | ×16,190 (15,125 to 18,244) | ×19,101 (16,435 to 21,758) | ×6.95 (6.41 to 7.19) | ×8,047 (7,673 to 8,301) |
| Killed, and a thousand balances from all over | 1.4 s | 13 s · ×8.65 (8.11 to 9.84) | 15 s · ×10.2 (8.88 to 11.6) | 8.7 ms · ×0.006 (0.0056 to 0.0064), **slower** | 6.3 s · ×4.34 (4.14 to 4.6) |
| the same, history on disk | 199 ms | ×63 (59.4 to 71.3) | ×74.4 (65.1 to 85.1) | ×0.044 (0.041 to 0.045), **slower** | ×31.6 (30.6 to 32.7) |
| On the disk after two million transfers | 19 MB, or 143 MB with history on disk | 3,486 MB | 3,559 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. The run also had laicai behind a socket and the databases with
an index for statements, as the next section has, so there are 336 such
comparisons in [`race.json`](bench/race.json). The p values are corrected for
all of them (Holm), and "tie" means the corrected p is above 0.05. laicai is
faster in 319, slower in 16 and tied in 1. It posts more transfers a second
than every other engine on every workload, all three ways; the weakest of
those 72 results has a corrected p of 0.0036. Batch times with four clients
include waiting behind the other three.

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

- *The first balance after a kill, to SQLite, on small books.* That is 15 of
  the 16. With a million accounts and history on disk laicai is seven times
  as fast. With ten thousand it takes 0.8 to 4.6 ms and SQLite 0.6 to 1.7.
- *All balances after a kill, to SQLite.* It reads only what it is asked
  for. laicai replays its history and takes 1.4 s, or with history on disk
  reads every account and takes 0.2 s. The second follows from keeping all
  accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 11 ms, against 9.3 ms for SQLite. At full speed the threads
  that write history cannot keep up on four cores, and now and then a batch
  waits for them.
- *Disk space, with history on disk.* 143 MB against 84 for SQLite, which
  has no index for statements here. Without that history laicai needs 19 MB.
  Invented transfers are kind to it, because they pack well; real ones take
  more, as the next section shows.

**What changed.** The table is from the build of [decision
0034](decisions/0034-one-account-before-the-rest.md), which answers for one
account before it has all of them back. Before that the first balance took
1.4 s, or 196 ms with history on disk. A day earlier the same race had laicai's history on disk at 917,000 transfers a second between a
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
six can give. One got worse: when the zeroed space in the journal ran out,
one small batch paid for four more megabytes of it. It is one megabyte now.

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
70 to 85 µs, far less than on the laptop in the rest of this page. The reason is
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

![Every comparison, one dot each: 243 won, 1 level, 8 lost, all to SQLite at the first balance after a kill](bench/race-real-all.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | Every account back | A statement | On the disk |
|---|---:|---:|---:|---:|---:|---:|
| laicai | 1,884,941 | 6.5 ms | 58 ms | 5.2 s | 1.2 µs | 118 MB |
| laicai, history on disk | 1,637,563 | 16 ms | 882 µs | 232 ms | 6.9 µs | 637 MB |
| laicai, behind a socket | 1,528,020 | 16 ms | 2.3 ms | 237 ms | 9.9 µs | 638 MB |
| TigerBeetle | 373,289 | 40 ms | 22 s | 22 s | 724 µs | 15,467 MB |
| TigerBeetle, 4 clients | 369,477 | 157 ms | 21 s | 21 s | 736 µs | 15,577 MB |
| SQLite | 219,803 | 56 ms | 1.4 ms | 8.1 ms | no index | 322 MB |
| SQLite, indexed | 61,595 | 183 ms | 6.0 ms | 13 ms | 19 µs | 698 MB |
| PostgreSQL | 224,267 | 50 ms | 14 s | 14 s | no index | 3,862 MB |
| PostgreSQL, indexed | 118,922 | 87 ms | 25 s | 25 s | 65 µs | 6,297 MB |

"Every account back" is until 2,197 balances from all over the book are out.
It is a separate column because laicai answers for one account before it has
brought back the rest ([decision
0034](decisions/0034-one-account-before-the-rest.md)), and the first
payment has to wait for that rest. Until then laicai behind a socket is 93
times as fast as TigerBeetle, and not the thousands of the next table.

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.1 (3.9 to 4.3) | ×2.5 (2.4 to 2.6) | ×9524 (8035 to 10782) | ×73 (70 to 74) |
| TigerBeetle, 4 clients | ×4.1 (3.9 to 4.4) | ×9.8 (9.3 to 10) | ×9004 (8143 to 9677) | ×74 (71 to 77) |
| SQLite | ×7.0 (6.6 to 7.3) | ×3.5 (3.3 to 3.6) | ×0.61 (0.54 to 1.1), tie | no index |
| SQLite, indexed | ×25 (24 to 26) | ×12 (11 to 12) | ×2.6 (2.4 to 2.8) | ×2.0 (1.9 to 2.0) |
| PostgreSQL | ×6.8 (6.5 to 7.0) | ×3.1 (3.0 to 3.3) | ×5849 (5618 to 6172) | no index |
| PostgreSQL, indexed | ×13 (12 to 13) | ×5.5 (5.2 to 5.6) | ×10744 (10153 to 11423) | ×6.6 (6.3 to 6.7) |

And **laicai with history on disk, in the client's process**, beside the one
engine that is there too:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| SQLite | ×7.5 (7.1 to 7.8) | ×3.6 (3.4 to 3.9) | ×1.6 (1.4 to 2.9) | no index |
| SQLite, indexed | ×27 (26 to 28) | ×12 (11 to 13) | ×6.8 (6.3 to 7.1) | ×2.8 (2.7 to 2.9) |

Small batches, in transfers a second, against laicai behind a socket:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,233,761 | 24,039 |
| laicai, history on disk | 1,119,534 | 21,942 |
| laicai, behind a socket | 1,062,080 | 21,487 |
| TigerBeetle | 88,408 · ×12 (12 to 12) | 4,043 · ×5.3 (5.1 to 5.5) |
| TigerBeetle, 4 clients | 93,267 · ×11 (11 to 12) | 4,094 · ×5.2 (5.1 to 5.4) |
| SQLite | 276,770 · ×3.8 (3.6 to 4.0) | 14,832 · ×1.4 (1.4 to 1.6) |
| SQLite, indexed | 75,578 · ×14 (14 to 15) | 12,779 · ×1.7 (1.6 to 1.8) |
| PostgreSQL | 146,333 · ×7.3 (7.1 to 7.5) | 5,888 · ×3.6 (3.5 to 3.8) |
| PostgreSQL, indexed | 103,012 · ×10 (10 to 11) | 5,686 · ×3.8 (3.6 to 3.9) |

Medians of ten rounds after one thrown away, with the same tests as above.
There are 252 comparisons in [`race-real.json`](bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. **laicai is faster in 243, slower in 8 and
tied in 1.** With history on disk and no socket it is faster in every one. The
time until every account is back is held to the others separately, 54 more
comparisons: laicai is faster in 36, and SQLite in the other 18. After every
round all nine agreed on every balance, and on the statements, except that
TigerBeetle's four clients post in no fixed order, so its statements were not
compared then.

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

- *The first balance after a kill, to SQLite, behind a socket.* That is 4 of
  the 8, and the tie. laicai takes 2.3 ms, of which 1.4 are a server
  process starting. SQLite runs in the client's and answers in 0.8 to 1.4.
- *The same with everything in memory.* That is the other 4. Without
  `--history` there is no checkpoint, so the whole journal is looked
  through: 58 ms after 10 million payments, 1.7 ms after 200,000.
- *Every account after a kill, to SQLite, always.* laicai needs 0.23 s with
  history on disk and 5.2 s without. SQLite reads the ones it is asked for
  in 8 ms. laicai has them all in memory from then on, and that is where its
  speed comes from. At 20 million, in memory, it loses this to TigerBeetle too.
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

**What changed since the last runs.** The first of these tables had laicai
behind in 24 of the 252 comparisons and the second in 22: eighteen first
balances after a kill, and four over the socket. [Decision
0032](decisions/0032-where-laicai-still-lost.md) and [decision
0034](decisions/0034-one-account-before-the-rest.md) say what was done. The
server of the race now listens on a Unix socket, as PostgreSQL's always did,
which took a statement from 17 µs to 3 or 4. Rates are higher this time for
every engine, by 7 to 17% for the others with full batches: the machine is a
shared one. That is why engines are compared within a run and never
between two.

For decision 0032 the two builds of laicai were also raced against each other,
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
