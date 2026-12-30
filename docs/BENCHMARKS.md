# Benchmarks

Numbers without a method are rumours, so the method comes first, and the
numbers that flatter least come before the ones that flatter most.

**Machine.** Every engine in a race runs on the same machine. The races
between engines name theirs, mostly four shared cores in the cloud. The rest
of this page is one laptop: Apple M2, four fast cores and four slow ones,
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

**The answer.** laicai takes 0.49 ms for the median client, on four shared
cores in the cloud. SQLite takes 4.9 times as long, DuckDB 29 times,
PostgreSQL 47 times. On the laptop, with an earlier build, it was 0.28 ms and
8, 17 and 33 times. All four return
the same ten issuers with the same amounts for every client; the widest
gap on any line is one cent, which is the databases' floating point.

**The round laicai used to lose.** Before any client can be asked about,
"fund holds fund holds company" has to become "fund holds company". On the
laptop DuckDB did the whole quarter in 0.80 s and laicai in 1.30 s, on one
core of eight. laicai now goes through the graph a level at a time on every
core, with the same result to the bit ([decision
0032](decisions/0032-where-laicai-still-lost.md)), and takes 0.12 s.

Do not quote the ×13 in the table's last row. There each database writes the result
into an indexed table for the questions that follow, by one plain recursive
query. Given the best of several ways to do it, and nothing to write, DuckDB
takes 341 ms, which is 2.6 times laicai: that race is [the next
section](#funds-that-hold-each-other).

| | laicai | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|
| One client, median | 489 µs | 14.3 ms · ×29.19 (23.34 to 31.54) | 2.39 ms · ×4.89 (3.95 to 7.01) | 23.2 ms · ×47.35 (37.73 to 52.21) |
| One client, 99th percentile | 2.02 ms | 19.2 ms · ×9.48 (8.11 to 10.83) | 9.26 ms · ×4.57 (3.81 to 6.63) | 88.4 ms · ×43.69 (37.17 to 50.26) |
| Flatten the quarter, into a table | 124 ms | 1.63 s · ×13.11 (11.59 to 13.86) | 11.3 s · ×91.24 (72.74 to 110.92) | 25.1 s · ×202.51 (175.43 to 220.98) |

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
that did only this could do it as fast. And the machine was shared,
which the intervals are honest about and the levels are not.

**What the filings found.** Two funds in the quarter own each other.
This page used to say that no finite look-through exists for that. It was
wrong: there is one, and the next section is about finding it. laicai
then refused the graph. For this race, whose queries follow every path to
its end, the smaller of the two stakes is left out. And the kernel that
reads an accumulator as wide as the graph, fine for four thousand
issuers, would have read 654,440 slots for a client who reaches a few
thousand; the one measured here reads only what a portfolio reaches.

## Funds that hold each other

![Looking through every fund](bench/rings.svg)

In 24 of the 28 quarters of fund filings from 2019 Q4 to 2026 Q3, some
funds hold each other: two, three or four at a time. What each of them holds in
the end is the solution of a small linear system, and laicai solves it
exactly ([decision 0045](decisions/0045-a-ring-of-funds-is-solved.md)).
`scripts/real/rings.sh` downloads the filings, checks and races, and
writes [`bench/rings.json`](bench/rings.json). The rules for winning were
written before the code, and laicai was tuned on 2025 Q2 alone.

**Exact.** A second program sharing no code, in Python with fractions,
worked out every line of all 28 quarters: 199,120,188 lines, and none
differs. Nor does any with a ring of 2, 3, 10, 30, 100 or 300 funds
planted in 2025 Q2.

**The race** is from filings in memory to what every fund holds in the
end, rings included, on four shared cores. A path round a ring has no end, so the
databases follow each until less than 10⁻¹⁰ is left on it, and so does
SciPy. Each engine had two to four ways to do it, and runs its fastest.

| | laicai | SciPy | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| 2025 Q2, as filed | 129 ms | 168 ms · ×1.30 (1.20 to 1.38) | 341 ms · ×2.64 (2.39 to 2.92) | 3.70 s · ×29 (27 to 31) | 7.46 s · ×58 (53 to 62) |
| 2026 Q3, as filed (no ring) | 122 ms | 174 ms · ×1.43 (1.31 to 1.59) | 346 ms · ×2.84 (2.59 to 3.04) | 3.50 s · ×29 (28 to 30) | 6.65 s · ×55 (54 to 57) |
| 30 funds in a ring | 197 ms | 248 ms · ×1.26 | 474 ms · ×2.41 | over 60 s | 13.4 s · ×68 |
| 100 | 295 ms | 329 ms · ×1.12 | 930 ms · ×3.16 | over 60 s | 25.9 s · ×88 |
| 300 | 860 ms | 1.06 s · ×1.24 | 3.37 s · ×3.92 | over 60 s | over 60 s |

Medians of ten interleaved rounds after one thrown away, with 95%
bootstrap intervals. Every difference holds with p below 0.003, exact
Mann-Whitney, corrected (Holm) for all 32 comparisons. On both quarters
no round of a rival overlaps one of laicai's.

**Where laicai loses.**

- *On one core SciPy is faster,* by about 6% (some 176 ms to 188 ms in ten runs each).
  laicai uses all four and SciPy cannot.
- *The others are nearer the answer with no rounding at all.* laicai rounds each
  fund to whole parts per billion before the funds that hold it, so that
  each adds to exactly one. Its furthest line is 1.2 parts per billion from the
  unrounded answer; theirs, which stop early, are within 0.2. A fund's lines in
  them come to up to 2 parts per billion too little, and laicai's to
  exactly one.
- *2026 Q3 has no ring,* so of the two quarters that decide only one
  shows a ring being solved.

**What did not get slower.** Against the version before rings, on 2025 Q2
with its ring cut, by turns, 40 rounds each: 107 ms and 381 ms, a
ratio of 0.28 (0.27 to 0.29).

**One filing corrected.** For 200 funds drawn at random and both in the
ring, bringing the graph forward took 77 ms (median) and building it
again 144 ms, and the two were equal in every line. Only one fund is worked out again as a rule; most
of that goes into moving seven million lines along and into the graph's digest.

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
| A million accounts, full batches | 1,707,918 /s | 202,563 /s · ×8.43 (7.85 to 9.32) | 198,932 /s · ×8.59 (7.83 to 9.35) | 144,093 /s · ×11.8 (10.9 to 12.5) | 101,215 /s · ×16.9 (15.7 to 17.8) |
| the same, history on disk | 1,115,543 /s | ×5.51 (4.93 to 6.27) | ×5.61 (5 to 6.24) | ×7.74 (6.88 to 8.39) | ×11 (9.86 to 12) |
| Ten thousand accounts, full batches | 3,415,616 /s | 677,308 /s · ×5.04 (4.87 to 5.24) | 705,340 /s · ×4.84 (4.63 to 5.12) | 1,314,418 /s · ×2.6 (2.51 to 2.7) | 318,841 /s · ×10.7 (10.4 to 11.4) |
| the same, history on disk | 2,150,525 /s | ×3.18 (2.94 to 3.47) | ×3.05 (2.79 to 3.4) | ×1.64 (1.51 to 1.79) | ×6.74 (6.27 to 7.49) |
| Batches of a hundred | 1,289,312 /s | 132,483 /s · ×9.73 (8.97 to 10.5) | 149,016 /s · ×8.65 (7.94 to 9.28) | 294,287 /s · ×4.38 (3.93 to 4.73) | 105,853 /s · ×12.2 (11.2 to 12.9) |
| the same, history on disk | 1,169,682 /s | ×8.83 (8.36 to 9.71) | ×7.85 (7.43 to 8.4) | ×3.97 (3.67 to 4.27) | ×11.1 (10.5 to 11.8) |
| One transfer at a time | 19,361 /s | 3,574 /s · ×5.42 (5.15 to 5.73) | 3,606 /s · ×5.37 (5.14 to 5.66) | 13,100 /s · ×1.48 (1.42 to 1.54) | 5,493 /s · ×3.52 (3.33 to 3.91) |
| the same, history on disk | 19,987 /s | ×5.59 (5.36 to 5.92) | ×5.54 (5.36 to 5.84) | ×1.53 (1.47 to 1.59) | ×3.64 (3.47 to 4.03) |
| Slowest full batch in a hundred, a million accounts | 5.9 ms | 65 ms · ×10.9 (8.58 to 13) | 260 ms · ×43.8 (33.3 to 49.8) | 80 ms · ×13.4 (10.1 to 14.7) | 143 ms · ×24.1 (17.9 to 26.4) |
| the same, history on disk | 20 ms | ×3.29 (2.8 to 4.57) | ×13.2 (10.7 to 17.2) | ×4.05 (3.46 to 5.09) | ×7.27 (6.27 to 9.14) |
| Ten thousand accounts | 4.5 ms | 23 ms · ×5.08 (4.77 to 5.28) | 87 ms · ×19.4 (17.9 to 20.6) | 10 ms · ×2.28 (2.08 to 2.41) | 38 ms · ×8.47 (7.86 to 9.09) |
| the same, history on disk | 13 ms | ×1.78 (1.67 to 1.97) | ×6.78 (6.32 to 7.55) | ×0.8 (0.73 to 0.9), **slower** | ×2.96 (2.76 to 3.41) |
| Batches of a hundred | 192 µs | 12 ms · ×61.6 (39.4 to 69.4) | 16 ms · ×85.6 (54.7 to 96.5) | 864 µs · ×4.51 (2.85 to 5.17) | 1.7 ms · ×8.68 (5.37 to 9.84) |
| the same, history on disk | 240 µs | ×49.3 (44.4 to 65.7) | ×68.5 (61.8 to 91.4) | ×3.6 (3.23 to 4.81) | ×6.94 (6.23 to 9.25) |
| One at a time | 119 µs | 1.8 ms · ×15.1 (13.7 to 17) | 3.5 ms · ×29.4 (27 to 32.6) | 216 µs · ×1.82 (1.56 to 1.99) | 388 µs · ×3.27 (2.78 to 4.05) |
| the same, history on disk | 113 µs | ×15.9 (13.7 to 17.5) | ×30.9 (26.8 to 33.6) | ×1.92 (1.58 to 2.04) | ×3.44 (2.82 to 4.22) |
| Killed, and one balance, a million accounts | 6.7 ms | 14 s · ×2,146 (1,734 to 2,625) | 18 s · ×2,754 (2,308 to 3,236) | 5.4 ms · ×0.8 (0.7 to 0.96), **slower** | 6.3 s · ×943 (821 to 1,098) |
| the same, history on disk | 907 µs | ×15,877 (13,577 to 19,377) | ×20,376 (18,170 to 24,035) | ×5.95 (5.52 to 7.02) | ×6,975 (6,501 to 8,154) |
| Killed, and a thousand balances from all over | 1.3 s | 14 s · ×11.4 (9.64 to 13.3) | 19 s · ×14.6 (12.9 to 16) | 8.6 ms · ×0.0068 (0.0062 to 0.0076), **slower** | 6.4 s · ×5.04 (4.68 to 5.7) |
| the same, history on disk | 222 ms | ×64.9 (53.2 to 77.1) | ×83.3 (70 to 94.1) | ×0.039 (0.033 to 0.044), **slower** | ×28.8 (24.8 to 33.4) |
| On the disk after two million transfers | 19 MB, or 143 MB with history on disk | 3,486 MB | 3,560 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. The run also had laicai behind a socket and the databases with
an index for statements, as the next section has, so there are 336 such
comparisons in [`race.json`](bench/race.json). The p values are corrected for
all of them (Holm), and "tie" means the corrected p is above 0.05. laicai is
faster in 319 and slower in 17, all of them to SQLite. It posts more transfers a second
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
  the 17. With a million accounts and history on disk laicai is six times
  as fast. With ten thousand it takes 0.9 to 4.5 ms and SQLite 0.7 to 1.7.
- *All balances after a kill, to SQLite.* It reads only what it is asked
  for. laicai replays its history and takes 1.3 s, or with history on disk
  reads every account and takes 0.2 s. The second follows from keeping all
  accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 13 ms, or 12 behind a socket, against 10 ms for SQLite. Those
  are the other two. At full speed the threads
  that write history cannot keep up on four cores, and now and then a batch
  waits for them.
- *Disk space, with history on disk.* 143 MB against 84 for SQLite, which
  has no index for statements here. Without that history laicai needs 19 MB.
  Invented transfers are kind to it, because they pack well; real ones take
  more, as the next section shows.

**What changed.** The table was made again with the build that becomes 0.2.0;
the one before it had the same 319 wins. Since [decision
0035](decisions/0035-one-account-before-the-rest.md) laicai answers for one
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
70 to 95 µs, far less than on the laptop in the rest of this page. The reason is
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

![Every comparison, one dot each: 237 won, 6 level, 9 lost, all to SQLite at the first balance after a kill](bench/race-real-all.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | 2,197 balances back | A statement | On the disk |
|---|---:|---:|---:|---:|---:|---:|
| laicai | 1,991,942 | 7.3 ms | 64 ms | 4.8 s | 1.8 µs | 118 MB |
| laicai, history on disk | 1,431,687 | 18 ms | 1.0 ms | 282 ms | 7.3 µs | 637 MB |
| laicai, behind a socket | 1,333,327 | 19 ms | 2.6 ms | 285 ms | 10 µs | 638 MB |
| TigerBeetle | 292,351 | 52 ms | 24 s | 24 s | 965 µs | 15,461 MB |
| TigerBeetle, 4 clients | 285,851 | 213 ms | 28 s | 28 s | 970 µs | 15,567 MB |
| SQLite | 219,871 | 57 ms | 1.3 ms | 7.8 ms | no index | 322 MB |
| SQLite, indexed | 54,458 | 467 ms | 2.9 ms | 9.6 ms | 20 µs | 698 MB |
| PostgreSQL | 216,468 | 57 ms | 14 s | 15 s | no index | 3,862 MB |
| PostgreSQL, indexed | 112,296 | 108 ms | 29 s | 29 s | 65 µs | 6,297 MB |

"2,197 balances back" is until that many, from all over the book, are out. laicai
brings back every account for it, and SQLite reads those it is asked for.
It is a separate column because laicai answers for one account before it has
brought back the rest ([decision
0035](decisions/0035-one-account-before-the-rest.md)), and the first
payment has to wait for that rest. Until then laicai behind a socket is 84
times as fast as TigerBeetle, and not the thousands of the next table.

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.6 (3.9 to 5.2) | ×2.8 (2.4 to 3.5) | ×9114 (8515 to 10266) | ×93 (81 to 99) |
| TigerBeetle, 4 clients | ×4.7 (4.1 to 5.2) | ×11 (9.7 to 14) | ×10564 (9533 to 11745) | ×93 (80 to 105) |
| SQLite | ×6.1 (5.3 to 6.8) | ×3.1 (2.6 to 3.7) | ×0.48 (0.45 to 0.54), **slower** | no index |
| SQLite, indexed | ×24 (21 to 28) | ×25 (14 to 37) | ×1.1 (1.1 to 1.3) | ×1.9 (1.7 to 2.0) |
| PostgreSQL | ×6.2 (5.4 to 6.9) | ×3.0 (2.5 to 3.8) | ×5539 (5101 to 6378) | no index |
| PostgreSQL, indexed | ×12 (10 to 13) | ×5.8 (4.5 to 7.0) | ×11116 (10093 to 12745) | ×6.2 (5.5 to 6.6) |

And **laicai with history on disk, in the client's process**, beside the one
engine that is there too:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| SQLite | ×6.5 (5.9 to 7.0) | ×3.1 (2.7 to 3.6) | ×1.2 (1.1 to 1.4), tie | no index |
| SQLite, indexed | ×26 (23 to 28) | ×26 (15 to 37) | ×2.9 (2.5 to 3.2) | ×2.7 (2.2 to 2.9) |

Small batches, in transfers a second, against laicai behind a socket. These
are the first 200,000 payments, between 80,706 accounts, and the first 4,000,
between 3,003:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,148,353 | 19,117 |
| laicai, history on disk | 949,819 | 19,104 |
| laicai, behind a socket | 846,355 | 13,819 |
| TigerBeetle | 70,214 · ×12 (10 to 13) | 2,910 · ×4.8 (4.3 to 5.9) |
| TigerBeetle, 4 clients | 74,253 · ×11 (9.6 to 12) | 3,255 · ×4.2 (3.9 to 5.2) |
| SQLite | 267,921 · ×3.2 (2.7 to 3.7) | 12,352 · ×1.1 (1.0 to 1.4) |
| SQLite, indexed | 67,103 · ×13 (11 to 15) | 10,980 · ×1.3 (1.1 to 1.6) |
| PostgreSQL | 125,591 · ×6.7 (5.8 to 7.5) | 4,618 · ×3.0 (2.6 to 3.9) |
| PostgreSQL, indexed | 89,190 · ×9.5 (8.1 to 10) | 4,329 · ×3.2 (2.8 to 4.0) |

Medians of ten rounds after one thrown away, with the same tests as above.
There are 252 comparisons in [`race-real.json`](bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. **laicai is faster in 237, slower in 9 and
tied in 6**, and all fifteen of those are against SQLite. Against TigerBeetle
and PostgreSQL it is faster in every one of the 171. The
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

- *The first balance after a kill, to SQLite, behind a socket.* That is 5 of
  the 9. laicai takes 2.6 ms, and most of that is a server process
  starting. SQLite runs in the client's and answers in 0.9 to 1.4.
- *The same with everything in memory.* That is the other 4. Without
  `--history` there is no checkpoint, so the whole journal is looked
  through: 64 ms after 10 million payments, 2.0 ms after 200,000.
- *Single payments over the socket are close.* SQLite posts them without one,
  and laicai is ahead by 12% (2 to 40). Three of the six ties are the time one
  such payment takes.
- *Every account after a kill, to SQLite, always.* laicai needs 0.28 s with
  history on disk and 4.8 s without. SQLite reads the ones it is asked for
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
0035](decisions/0035-one-account-before-the-rest.md) say what was done. The
server of the race now listens on a Unix socket, as PostgreSQL's always did,
which took a statement from 17 µs to 3 or 4. The run before this one had
laicai faster in 243. This one is of the build that becomes 0.2.0, on another
machine of the same size whose disk takes 83 µs for a small sync instead of
71: nearly every engine posts more slowly here, TigerBeetle by a fifth and
laicai behind its socket by an eighth. That is why engines are compared
within a run and never between two.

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
| Killed, and one balance | 9.6 ms | 79 ms | 1.1 ms | 0.9 ms |
| Slowest batch | 12 ms | 16 ms | 27 ms | 62 ms |
| Slowest batch in a hundred | 10 ms | 11 ms | 20 ms | 28 ms |
| Memory | 0.33 GB | 1.8 GB | 0.28 GB | 0.34 GB |
| Transfers a second | 1,264,000 | 1,253,000 | 888,000 | 772,000 |
| On the disk, journal included | 0.02 GB | 0.18 GB | 0.14 GB | 0.93 GB |

Medians of three rounds, on the machine of the race. With history on disk,
ten times the transfers cost 13% of the speed, a fifth more memory and
nothing at the first balance after a kill. Pauses do follow it: the slowest
batch is 2.3 times as long, because the merges get bigger and a client
posting as fast as it can has to wait for them. The price in disk space is
five times the journal alone, because each transfer is kept in the journal,
by identifier and under both of its accounts.

The first time this was measured, before rows were [packed by
column](decisions/0031-rows-are-packed-by-column.md) and a balance was
[found before the rest](decisions/0035-one-account-before-the-rest.md),
ten times the history on disk cost 30% of the speed, took 9.7 GB and was
back after half a second.

**This is the book alone, and so is every restart figure above.** A server
waits for every account and also audits its signed log at a restart. It used
to check every signature in it, which took about 16 s for 1.18 million entries. Now the log records its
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

And three times again on the code of 0.2.0, on another machine of that kind,
a slower one: the same ledgers and databases ran 10 to 20% behind their last
race on it.

| Tool | median | 99.9th |
|---|---|---|
| `nav` | 64 µs (61 to 66) | 200 µs (153 to 250) |
| `exposure` | 73 µs (70 to 84) | 261 µs (208 to 309) |
| `verify_claims` | 52 µs (52 to 62) | 241 µs (139 to 275) |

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

On the four shared cores of the race, where the clients sit too, 256 agents
get 7,266 answers a second with every one on the disk, and one agent 3,191.

There is one writer thread, by design, so the in-memory line is flat
from four agents on: that was one core's worth of signing when each answer
had a signature of its own. Now a flush has one for all of them. The laptop
has not been measured again; what it changed on the shared machine is under
[A crowd at the door](#a-crowd-at-the-door).

**When nobody waits for anybody.** All of the above has clients that ask again
once they are answered, which hides a pause. On four shared cores, in memory, such
clients get 9,606 answers a second, half within 0.81 ms and 99 in a hundred
within 1.51. With a call due 2,000 times a second whatever happens, measured
from when it was due, it is 0.43 and 0.77 ms. `laicai load --per-second` does this.
One run each, on a machine shared with strangers.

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

## A market, on six records of real trading

![Six records of real trading](bench/race-market-six.svg)

The sections further down race the market as it was built, one record and
one improvement at a time, and say so where a record had not been raced since.
Here all six were raced again with the code of 0.2.0 and `exchange-core` 0.5.3: 268 days and sessions,
423.7 million orders, the same versions of the other engines, on the same
kind of machine, four cores of a shared Xeon at 2.3 GHz. Every engine that
finished a day gave the trades that were published for it before, to the
digest.

Settled means matched, and every trade paid for in a double-entry book that
keeps all of its transfers. laicai has four threads and takes 16,384 orders
at a time, as many as `exchange-core` has in flight by default.

| record | orders | settled, against `exchange-core` | days won | configured for latency | on one thread |
|---|---:|---:|---:|---:|---:|
| Polymarket, 2022 to 2026 | 55.6M | **2.06** (1.81 to 2.72) | 71 of 71 | 2.41 | 0.94 |
| Kalshi, every month since 2021 | 17.2M | **2.16** (1.74 to 3.75) | 56 of 56 | 2.16 | 0.88 |
| Polymarket's second exchange | 52.9M | **1.67** (1.55 to 1.85) | 18 of 18 | 1.70 | 0.69 |
| Hyperliquid, orders as they were sent | 66.0M | **1.61** (1.54 to 1.68) | 14 of 14 | 1.94 | 0.93 |
| Hyperliquid, fills of eleven venues | 177.0M | **1.53** (1.41 to 1.72) | 100 of 101 | 1.88 | 0.58 |
| Polymarket, another party's record | 55.0M | **1.47** (1.41 to 1.51) | 8 of 8 | 1.39 | 0.58 |

It is ahead on every record and on 267 of the 268 days and sessions. Against
whichever of the two configurations was faster on the day it is ahead on 265:
it loses Kalshi's largest day by 2% and one of another party's by 1%. Five of
the six hold after Holm's correction with p of 0.001 or less. The one of eight
days has the least p that eight days can give, which is 0.047 corrected for
the settled comparisons and 0.055 with the order book's counted too, so it is
ahead every day and still not many days. In rounds of 65,536 it is 1.56 to 2.59 times
`exchange-core`, and the first order of a round waits longer.

A Java engine starts cold, which costs it most on small days. On the days of
100,000 orders or more alone, the six are 1.98, 1.85, 1.67, 1.61, 1.49 and
1.47.

**On one thread it is behind,** on all six. `exchange-core` is a pipeline
over several threads whatever it is asked to do, so the last column is
laicai's one thread against those: 58 to 94% of their work.

| record | order book alone, orders a second | against lobster | against orderbook-rs |
|---|---:|---:|---:|
| Polymarket, 2022 to 2026 | 17.1M | 15.2 (13.4 to 19.0) | 30.5 (27.0 to 32.4) |
| Kalshi, every month since 2021 | 15.0M | 21.3 (18.2 to 27.4) | 28.8 (25.2 to 30.8) |
| Polymarket's second exchange | 16.8M | 20.6 (17.7 to 25.8) | 28.3 (26.6 to 29.7) |
| Hyperliquid, orders as they were sent | 21.2M | 13.8 (10.3 to 18.3) | 20.0 (18.8 to 21.3) |
| Hyperliquid, fills of eleven venues | 17.5M | 330, one run a day | 23.4 (23.0 to 23.9) |
| Polymarket, another party's record | 14.4M | did not finish | 29.1 (26.8 to 31.5) |

These two were the open Rust libraries we knew. [Faster ones have been raced
since](#seventy-five-sessions-nobody-had-raced).

The order book is ahead on every day the others finished. lobster ran out
of memory on thirteen of the largest days and out of the 180 seconds it had on
twelve; such a day counts for nobody in its column.

**Rules, written before the first run.** Settled engines five rounds and
engines that only match three, in turn, the first thrown away; a day's time
is the median of the rest; all days are added up; the interval is from
10,000 resamples of the days. Nobody's settings were changed after a figure
was seen, and no day was left out. Four days are the first ten million of their
orders, as when they were first published: two of another party's Polymarket and
two of Hyperliquid's fills. Two slips of ours were found by the
digests and the counts while it ran, and those days raced again by the same
rules after the others: Polymarket's largest day had been cut at ten million
orders, and nine of the eighteen days of its second exchange had been left
out by a file pattern.

**What it is not.** The races keep everything in memory and write nothing
to a disk, for every engine alike. `laicai market` as a command waits for
the disk before it answers, once for the orders that came together, and then
the disk sets the pace. lobster and
orderbook-rs match and nothing else. `exchange-core` keeps one balance
for a trader across all instruments, where here each instrument has books
of its own; and it keeps balances and no history.

The runs are in [`bench/campaign`](bench/campaign). `scripts/race-market/six.py
docs/bench/campaign docs/bench/race-market-six.svg` makes the tables and the
picture from them, and `across.py` the tests.

## Seventy-five sessions nobody had raced

![The order book against the fastest of seven others, and the settled market against exchange-core 0.6.0](bench/race-market-fresh.svg)

The race above has two weak spots. Its order books were measured against two Rust
libraries, and the README made "21 times the next" of it. Nobody had tried the
fast ones. And `exchange-core` brought out 0.6.0 on 7 December 2026, its first
release in six years, with a new pipeline that its makers call experimental.
So all of it was raced again, on orders none of these engines had seen:

- **CME futures**, every order as it was sent: S&P, micro Nasdaq, gold and micro
  gold, ten sessions.
- **Kalshi**, every change at every price in seven series on 25 October 2026.
- **Hyperliquid**, eight December days of its perpetuals, of the stocks and
  commodities on xyz and of spot, and twenty of its outcome markets.
- **Polymarket**, the fifth of each month from November 2025 to December 2026, on two
  exchanges.

229 million orders. Every engine that finished gave the same trades.

**Matching alone.** The tables give laicai's lead: how many times as long the other
engine took.

| | all together | 95% interval | sessions laicai won | closest session |
|---|---:|---:|---:|---:|
| CppTrader (C++), tuned for this machine | **1.60** | 1.55 to 1.66 | 75 of 75 | 1.18 |
| CppTrader, as its makers build it | 1.80 | 1.73 to 1.89 | 75 of 75 | 1.29 |
| Liquibook (C++) | 2.63 | 2.41 to 2.84 | 75 of 75 | 1.84 |
| matchcore (Rust) | 2.77 | 2.44 to 3.22 | 75 of 75 | 1.61 |
| CoralME (Java) | 4.35 | 3.75 to 5.18 | 75 of 75 | 2.38 |
| orderbook (Go) | 25.9 | 21.9 to 31.6 | 75 of 75 | 12.1 |
| orderbook-rs (Rust) | 36.3 | 30.7 to 44.3 | 75 of 75 | 17.9 |
| lobster (Rust), one run each | 83.6 | 49.9 to 134.4 | 75 of 75 | 3.3 |

laicai did 24.0 million orders a second over all of them, on one core and as it
is released, for any x86-64. CppTrader got the instructions of this very processor
and link-time optimisation. After Holm's correction p is below 10⁻¹² for each.

**Matching, and settling every trade.** laicai has four threads and 16,384 orders in
hand, as in the race above.

| | asks | exchange-core 0.6.0, new pipeline, for latency | new pipeline, default | as it comes | for latency |
|---|---:|---:|---:|---:|---:|
| CME futures | 44.1M | **0.56** | **0.61** | **0.89** | 1.17 |
| Kalshi, whole order books | 53.9M | **0.62** | **0.78** | 1.02 | 1.28 |
| Hyperliquid, perpetuals | 28.4M | **0.62** | **0.85** | 1.39 | 1.61 |
| Hyperliquid, stocks and commodities | 23.1M | **0.88** | 1.12 | 1.65 | 1.83 |
| Hyperliquid, spot | 2.6M | 4.46 | 2.34 | 6.40 | 6.17 |
| Hyperliquid, outcomes | 15.4M | 2.82 | 2.30 | 3.76 | 4.00 |
| Polymarket | 61.5M | 1.37 | 1.69 | 2.04 | 2.45 |
| **All together** | 228.9M | **0.92** (0.79 to 1.11) | 1.07 (0.91 to 1.27) | 1.48 (1.28 to 1.76) | 1.77 (1.54 to 2.07) |
| Sessions laicai won | | 46 of 75 | 52 of 75 | 66 of 75 | 73 of 75 |

Bold is where laicai lost. **With its new pipeline exchange-core is level with laicai
over the whole and 1.8 times as fast on futures.** One or two instruments are most of
such a session. laicai gives each instrument to one thread, which matches and
books, so three of its four have little to do. exchange-core splits the work of one
instrument over several. On Polymarket, and on Hyperliquid's
spot and outcomes, where many trade at once, laicai is ahead by 1.4 to 2.3 times
of whichever way of setting it up was faster. Taking 65,536 orders at a time makes it 8% faster,
which is a tie with the faster of the two over all, and the first of them wait longer.
Its transfers are all kept, as before, and exchange-core keeps balances.

A Java engine has a tenth of the session to warm up on, untimed. That is least on
the short sessions, and spot and outcomes are mostly short.

**What had been expected,** written down first. That laicai's order book would lead
CppTrader by 1.2 to 1.6 times: it does, by 1.60. That CppTrader would be level or
ahead on some gold sessions: it never was. That laicai's settled market would lose by
about a third where one or two instruments trade: it loses by nearly half. That it
would win by about half where thousands do: on Polymarket by 1.37 times, so less.

**The rules,** also first. Five rounds for the order books, three for the slow
ones, one for lobster, which needs a minute for a day of Hyperliquid. The settled
markets had three rounds, and two for sessions over about five million orders. The first
round is thrown away where there are several. A session's time is the median, and
sessions are added up. No session was left out. Days of fills are cut at ten million orders
and futures sessions at five. Of Kalshi's series only bitcoin was cut, at fifteen; the
longest, ether, has 18.6 million.

**Three things went wrong and were raced again.** Hyperliquid's outcome record has
shares that changed hands for nothing, at a price of zero. Those are no orders and went out. An order on
Kalshi's football session met more than a thousand others, which laicai's market
refuses, so it goes in as two for everybody. And CoralME ran out of the 6 GB we
give Java on five days of Polymarket. It got 12 for those.

**What it does not show.** Kalshi's orders are rebuilt from sizes at prices, and
Hyperliquid's and Polymarket's from fills, where every order trades. Only the
futures are orders as they were sent, with invented traders. Nothing was written to
a disk. Commercial engines cannot be had. Polymarket's third exchange has a record
that asks for its terms to be accepted, which nobody here had done.

The rows are in [`bench/race-market-fresh.jsonl`](bench/race-market-fresh.jsonl),
and [`fresh.py`](../scripts/race-market/fresh.py) makes the tables and the picture.
Where the data comes from, and which engines were left out:
[`scripts/race-market`](../scripts/race-market/README.md). What made the order book
faster: [0060](decisions/0060-the-best-price-is-kept-at-hand.md).

## The market on a real day of orders

*The sections from here to the [payments](#shapes-in-payments-beside-ibms), and
[those on five more records](#five-more-records-none-of-them-chosen-for-laicai),
are how it got there. Their figures are from the builds they name; the ones
above are current.*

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
second in one short run here. It has since learned to share one
([below](#five-costs-that-grew-with-the-office)). Not every
engine: the commercial ones are out of reach, and Liquibook came [later](#seventy-five-sessions-nobody-had-raced). Not real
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
([0038](decisions/0038-an-order-that-trades-pays-directly.md)). The
market also keeps an order's plan and chain for the next order.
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
other four. All five engines agreed on every trade of every day. The market has been
made faster since, and [all 71 days were raced again](#all-71-days-again).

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

## Shapes in payments, beside IBM's

Before a payment is approved laicai looks for the loops, spreads and
gatherings it completes
([0050](decisions/0050-a-shape-is-shown-to-the-reviewer.md)). The public
tool for this is the Graph Feature Preprocessor in IBM's Snap ML, so that
is what it is raced against: on speed, and on whether a model finds
laundering any better with one than with the other. The rules for winning
were written down first. The race and the search for laundering are
`scripts/race/shapes.py`; the check of the answers and the bitcoin payments
are `scripts/race/shapes_check.py`.

**Machine.** A shared virtual machine with four cores and 16 GiB, Linux.
Snap ML 1.17.2 has one thread for a payment at a time, two for 128 and four
for 2,048, the fastest of each on payments the race does not use. laicai
uses one core for everything.

**The data.** IBM's AMLworld, HI-Small and LI-Small: 5.1 and 6.9 million
invented payments, of which one in 981 and one in 1,942 is labelled as
laundering (CDLA-Sharing-1.0). And two days of real stablecoin payments on
Ethereum, 2 and 3 June 2025, 961,710 of them, which have no labels and are here for speed. None
of it is in the repository.

**The answers.** A plain telling of the rules in Python, with nothing
shared, gave the same loops, spreads, gatherings, counts, totals, largest
amounts and times for every payment it was asked about: 100,000 in a row of
each dataset, and 48,085 between AMLworld's launderers, where most of its
shapes are. None of these answers was cut short, and Snap ML counted the same
loops for all of them. In the first 100,000 stablecoin payments, where there
is more going on, laicai cut 117 answers short and said so, and the rest were
right. (Snap ML loses loops there while its window would begin before time 0.
Nobody's clock does that, and nothing here is counted from it.)

### One payment at a time

Ten rounds, each on another 20,000 payments, the two in turn. AMLworld has
the windows of IBM's paper, six hours for spreads and a day for the rest;
the stablecoins have twenty minutes for everything.

| 99th percentile | laicai | Snap ML | times as fast | interval | worst round |
|---|---|---|---|---|---|
| HI-Small | 5.2 µs | 2,192 µs | 423 | 288 to 642 | 131 |
| LI-Small | 6.0 µs | 2,890 µs | 479 | 406 to 1,036 | 163 |
| stablecoins | 33.5 µs | 797 µs | 24 | 19 to 32 | 16 |

| median | laicai | Snap ML | times as fast | interval |
|---|---|---|---|---|
| HI-Small | 1.3 µs | 12.4 µs | 10 | 9 to 12 |
| LI-Small | 1.4 µs | 12.6 µs | 9 | 8 to 11 |
| stablecoins | 0.9 µs | 16.6 µs | 19 | 17 to 23 |

Batches are what Snap ML is made for, and laicai has nothing better to do
with one than to take a payment after another. The median batch:

| | laicai | Snap ML | times as fast | interval |
|---|---|---|---|---|
| HI-Small, 128 | 0.19 ms | 10.4 ms | 56 | 48 to 78 |
| HI-Small, 2,048 | 3.1 ms | 80 ms | 26 | 24 to 36 |
| LI-Small, 128 | 0.21 ms | 14.8 ms | 70 | 44 to 95 |
| LI-Small, 2,048 | 3.4 ms | 106 ms | 31 | 22 to 46 |
| stablecoins, 128 | 0.36 ms | 7.0 ms | 20 | 15 to 24 |
| stablecoins, 2,048 | 6.1 ms | 143 ms | 23 | 17 to 32 |

The three intervals in the first table share 95% between them; each is from
20,000 resamples of the rounds. An earlier race, before laicai's figures had
amounts and times, gave 609, 914 and 23 for the first table. The rounds are
in [`bench/race-shapes.jsonl`](bench/race-shapes.jsonl), and those of the next
part in [`bench/race-shapes-laundering.jsonl`](bench/race-shapes-laundering.jsonl).

On the code of 0.2.0 two of the three were raced again
([rounds](bench/campaign/shapes.jsonl)). The stablecoins came out lower, on a
machine that was not quite idle:

| times as fast | HI-Small | stablecoins |
|---|---:|---:|
| one at a time, 99th percentile | 432 (264 to 544) | 18 (11 to 31) |
| one at a time, median | 11 (8 to 12) | 14 (10 to 19) |
| 128, median batch | 64 (47 to 83) | 13 (7 to 20) |
| 2,048, median batch | 29 (26 to 43) | 18 (9 to 25) |
| worst round, 99th percentile | 140 | 9 |

Read it with this:

- laicai is timed inside its process and Snap ML around its call from
  Python, which is its only interface. A call with next to nothing to find
  takes 3.1 µs at the median and 8.5 at the 99th percentile, so that is a
  part of the medians and not of the rest.
- They do not count the same spreads. Snap ML's scatter-gather takes no
  notice of which payment came first and fires on every leg; laicai counts
  what is in order. That is less to report, and less work.
- laicai stops after a bounded amount of work and then says that there may
  be more. It never had to in these 600,000 answers. Over a whole day of
  stablecoin payments, in trial runs, it had to for about a third. Snap ML
  has no such bound, and did not finish there with loops switched on.

### Does it find laundering?

LightGBM on what a payment says of itself, and beside that on each side's
figures. The first three fifths of the payments, in order of time, train it. The
next fifth chooses
among twelve settings and between the windows above and four days for
everything; four days it was, for everybody. The last fifth is the test,
with five seeds.

Snap ML gives times as dates, which a tree trained on earlier days can make
little of. laicai says how long ago, and its figures are divided by one
another before training. On the fifth for choosing, that explained most of
laicai's lead. So there is a second Snap ML in the table, **helped**: its
figures, and the same ages and ratios made of them. It was added after the
first test on HI-Small had been scored, to make it harder for laicai.

| F1 on the last fifth | HI-Small | LI-Small |
|---|---|---|
| neither | 0.277 | 0.138 |
| Snap ML, as it comes | 0.588 | 0.276 |
| Snap ML, helped | 0.535 | 0.303 |
| laicai | **0.704** | **0.357** |
| laicai ahead of Snap ML as it comes by | 0.116 (0.098 to 0.136) | 0.081 (0.049 to 0.115) |
| laicai ahead of Snap ML helped by | 0.169 (0.133 to 0.209) | 0.054 (0.024 to 0.084) |

Those numbers flatter everybody. AMLworld ends with a week of a few hundred
payments, more than half of them laundering, and no bank has such a week.
Without the days of fewer than 10,000 payments:

| F1 without the last days | HI-Small | LI-Small |
|---|---|---|
| neither | 0.164 | 0.076 |
| Snap ML, as it comes | 0.470 | 0.186 |
| Snap ML, helped | 0.528 | 0.216 |
| laicai | **0.566** | **0.245** |
| laicai ahead of Snap ML as it comes by | 0.095 (0.072 to 0.118) | 0.059 (0.024 to 0.094) |
| laicai ahead of Snap ML helped by | 0.038 (0.016 to 0.059) | 0.029 (0.000 to 0.057) |

The second table is the one to believe: laicai's figures are a little better
than Snap ML's well used, and on LI-Small only just. Each interval is from
10,000 resamples of the hours, at 97.5% for two datasets; nothing is taken
off for having several rivals. Snap ML was given batches of 2,048, in which a
payment is told of up to 2,047 later ones. Asked one payment at a time, as
somebody who has to decide would, with the windows of its paper and helped,
it had 0.488 and 0.226 where laicai has 0.566 and 0.245; on LI-Small that is
0.019 apart (-0.010 to 0.047), which says nothing either way.

**Where laicai's figures are no better.** Elliptic is real bitcoin, with
labels. It has no order within its 49 steps, no amounts and no loops, so
little was expected and it decides nothing. On what a transaction says of
itself the trees reach F1 0.734, with laicai's figures 0.739 and with Snap
ML's 0.762. For data without order or amounts Snap ML's figures were the
better ones.

None of this says that laicai finds laundering. It says that a model has a
little more to go on. laicai itself shows a shape to the person who approves
and scores nothing.

#### When a day has thousands of markets

The two days of 2026 that four writers lose above have 12,376 and
13,221 markets. A profile said why: an order there runs about as many instructions as
on a small day and waits far longer for memory. Now a transfer in the book
is one cache line and a book that has done little is small
([0046](decisions/0046-a-transfer-is-one-cache-line.md)).

Those two days, the two largest of the 71, and one small one. Seven rounds with the first
thrown away, the engines in turn, nothing else running, and every engine
agreed on every trade. "Before" is main without this change and without
the search of [0042](decisions/0042-hot-code-is-rewritten-by-search.md),
which this stands on.

| median seconds | 22 March, 1.8M | 12 April, 2.1M | 28 February, 9.9M | 23 March, 10.7M | 27 Dec 2024, 1.0M | all five |
|---|---|---|---|---|---|---|
| laicai, four writers | 1.06 | 1.33 | 3.91 | 4.12 | 0.29 | 10.70 |
| the same, with 0042 alone | 1.35 | 1.60 | 4.01 | 4.50 | 0.24 | 11.69 |
| the same, before | 1.55 | 1.80 | 4.77 | 4.99 | 0.26 | 13.36 |
| exchange-core, its default configuration | 1.44 | 1.58 | 5.68 | 5.72 | 1.08 | 15.50 |
| exchange-core, configured for latency | 1.76 | 1.34 | 5.74 | 6.34 | 1.25 | 16.42 |
| laicai, one writer | 3.56 | 4.17 | 12.26 | 12.62 | 0.57 | 33.19 |
| the same, before | 5.90 | 6.67 | 18.52 | 19.52 | 0.74 | 51.35 |

| times as fast as | 22 March | 12 April | 28 February | 23 March | all five |
|---|---|---|---|---|---|
| four writers, against exchange-core default | 1.36 (1.27 to 1.44) | 1.19 (1.06 to 1.34) | 1.45 (1.31 to 1.51) | 1.39 (1.29 to 1.57) | 1.45 (1.38 to 1.53) |
| four writers, against exchange-core for latency | 1.67 (1.27 to 1.95) | **1.01 (0.94 to 1.14)** | 1.47 (1.38 to 1.65) | 1.54 (1.39 to 1.71) | 1.54 (1.45 to 1.63) |
| the same before, against the default | 0.93 (0.88 to 1.00) | 0.88 (0.80 to 0.98) | 1.19 (1.06 to 1.25) | 1.15 (1.03 to 1.26) | 1.16 (1.09 to 1.22) |
| one writer, against exchange-core default | 0.40 (0.35 to 0.46) | 0.38 (0.34 to 0.42) | 0.46 (0.41 to 0.49) | 0.45 (0.41 to 0.51) | 0.47 (0.44 to 0.49) |
| four writers, against before | 1.46 (1.36 to 1.54) | 1.36 (1.25 to 1.44) | 1.22 (1.15 to 1.33) | 1.21 (1.17 to 1.36) | 1.25 (1.22 to 1.32) |
| one writer, against before | 1.66 (1.37 to 1.92) | 1.60 (1.46 to 1.78) | 1.51 (1.31 to 1.73) | 1.55 (1.39 to 1.68) | 1.55 (1.44 to 1.65) |

The intervals are from 4,000 resamples of the six kept runs of each engine
and day, so they speak for these days and this machine. The days were
chosen because laicai was slow on them; all 71 are
[raced again below](#all-71-days-again). On 12 April the two are level when `exchange-core` is configured
for latency. The small day is left out of the second table: `exchange-core`
is still warming up in it, and with four writers the change makes no
difference that thirty more rounds can show (0.26 seconds after, 0.27
before, 0.25 with 0042 alone). One writer is still at under half.

The most memory a process held, history and all, fell with it. In the
middle one of the six rounds that is 4.3 GiB instead of 10.2 on 23 March
with four writers, and 1.1 instead of 2.6 on 12 April. `exchange-core`,
which keeps no history, held 2.1 (1.8 to 4.3, as its collector pleased)
and 0.6.

A reviewer's change went in after the race. It touches transfers that a
market does not make, and nine rounds on the two days of March and April
found the two builds level.

The measurements are in
[`bench/race-market-rows.jsonl`](bench/race-market-rows.jsonl), and the
thirty more rounds in
[`bench/race-market-rows-small.jsonl`](bench/race-market-rows-small.jsonl).

##### With the orders taken in rounds

Those writers each had their own instruments. With the floor of
[0043](decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md),
where a round of orders is sorted by instrument, the two changes add up.
Same days and machine, six rounds with the first thrown away, and every
engine agreed on every trade. "Main" is the floor without the search of
0042 and without this change:

| median seconds | 22 March | 12 April | 28 February | 23 March | 27 Dec 2024 | all five |
|---|---|---|---|---|---|---|
| laicai, four threads, 65,536 a round | 0.80 | 0.86 | 3.57 | 3.52 | 0.31 | 9.05 |
| laicai, four threads, 16,384 a round | 0.89 | 0.96 | 3.81 | 4.07 | 0.56 | 10.29 |
| the first, on main | 1.27 | 1.35 | 4.46 | 4.90 | 0.39 | 12.38 |
| exchange-core, its default configuration | 1.57 | 1.58 | 5.47 | 6.26 | 1.11 | 16.00 |
| exchange-core, configured for latency | 1.88 | 1.63 | 6.51 | 7.37 | 1.34 | 18.73 |
| laicai, one thread, 65,536 a round | 2.11 | 2.48 | 9.33 | 10.32 | 0.74 | 24.98 |

| times as fast as, all five days | 65,536 a round | 16,384 a round | one thread |
|---|---|---|---|
| exchange-core, its default configuration | 1.77 (1.65 to 1.99) | 1.55 (1.46 to 1.77) | 0.64 (0.57 to 0.75) |
| exchange-core, configured for latency | 2.07 (1.78 to 2.27) | 1.82 (1.60 to 2.01) | 0.75 (0.64 to 0.85) |
| the floor on main | 1.37 (1.27 to 1.46) | | |

Four threads are ahead of both configurations on each of the five days, at
both lengths of round; 12 April is no longer level. The fairer column is
16,384 a round, which is what `exchange-core` keeps in flight by default.
One thread is still behind. The measurements are in
[`bench/race-market-rows-floor.jsonl`](bench/race-market-rows-floor.jsonl).

##### All 71 days again

Five chosen days are five chosen days, so the whole of
[every month the dataset has](#every-month-the-dataset-has) was raced
again with both changes in: the same 71 days, 55.6 million orders, five
rounds with the first thrown away, the median of the other four, and
nothing else running. The machine was slower than on the first occasion,
for every engine that had not changed (`exchange-core` took 46.2 seconds
where it had taken 40.5), so the ratios can be set beside that section and
the seconds can not. All eight engines agreed on every trade of every
day, with each other and with the first race.

| all 71 days | seconds | orders a second |
|---|---|---|
| laicai, order book alone | 5.2 | 10,745,000 |
| laicai market, settled, four threads, 65,536 a round | 19.5 | 2,854,000 |
| laicai market, settled, four threads, 16,384 a round | 22.3 | 2,491,000 |
| exchange-core, its default configuration | 46.2 | 1,205,000 |
| exchange-core, configured for latency | 53.0 | 1,050,000 |
| laicai market, settled, one thread, 65,536 a round | 53.9 | 1,031,000 |
| lobster | 66.8 | 833,000 |
| orderbook-rs | 133.8 | 416,000 |

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against lobster | 12.9 | 11.4 to 16.3 | 71 of 71 | 1.9e-12 |
| order book alone, against orderbook-rs | 25.8 | 24.0 to 27.4 | 71 of 71 | 1.9e-12 |
| four threads, 16,384 a round, against exchange-core default | 2.07 | 1.82 to 2.68 | 71 of 71 | 1.9e-12 |
| four threads, 16,384 a round, against exchange-core for latency | 2.37 | 2.06 to 3.17 | 71 of 71 | 1.9e-12 |
| four threads, 65,536 a round, against exchange-core default | 2.37 | 2.08 to 3.10 | 71 of 71 | 1.9e-12 |
| four threads, 65,536 a round, against exchange-core for latency | 2.72 | 2.35 to 3.64 | 71 of 71 | 1.9e-12 |
| one thread, against exchange-core default | 0.86 | 0.73 to 1.22 | 61 of 71 | 1e-11 |
| one thread, against exchange-core for latency | 0.98 | 0.83 to 1.42 | 63 of 71 | 1e-11 |

It was 1.52 and 69 days. The closest day is the largest, 23 March 2026,
at 1.42. The README and the site quote 16,384 a round, because that is as
many as `exchange-core` keeps in flight by default.

What flattered laicai then does now. A Java engine is timed cold on the
small days, so the 39 days of 100,000 orders or more are the fairer
table: four threads are 1.98 times `exchange-core`'s default (1.75 to
2.51), ahead on all 39, and one thread is 0.82 (0.71 to 1.14). One thread
wins 61 days and still takes a sixth longer over all of them, because the
days it loses are the large ones. And the lead still narrows as the
days grow:

| year | days | orders | four threads, 16,384 a round, against exchange-core default | one thread against it |
|---|---|---|---|---|
| 2024 | 24 | 4.0 million | 2.95 | 2.07 |
| 2025 | 24 | 11.2 million | 3.38 | 1.52 |
| 2026 | 8 | 40.4 million | 1.57 | 0.61 |

The five records below were raced before these two changes, and [again
since](#a-market-on-six-records-of-real-trading). The measurements are in
[`bench/race-market-v1-floor.jsonl`](bench/race-market-v1-floor.jsonl).

## Five more records, none of them chosen for laicai

One dataset is one exchange. The race above was run again on five
more records of real trading, four of them from other parties, picked before
anything was run on them and all reported here whatever they showed:
Hyperliquid's orders as they were sent, Hyperliquid's fills, Kalshi's
trades, a second party's record of Polymarket's chain, and the first
dataset's successor for Polymarket's second exchange. Same machine,
same engines, same rule that every engine must report the same
trades. 368 million asks in all, and no engine that
finished a day disagreed with another on one trade of it.

The short of it, before the tables. The order book alone was ahead of
both other Rust books on every day either of them finished, and by twelve
times at the least over any one record. The settled market with four writers was ahead of
`exchange-core` where there were real orders and cancels and on
Polymarket's second exchange, level with it on the other three records
of fills, and behind it on the largest days of fills,
most of all on Hyperliquid's own perpetuals. One writer was behind
`exchange-core` on every record, as it was above. So the lead the 71
days showed is a lead on that record and on real order flow. It is not
a lead everywhere, and the tables say where it is not.

### The orders as they were sent

Every race so far rebuilt its orders from something else: from sizes at
prices, or from fills. "An Open Book" (Albers, Cucuringu, Howison and
Shestopaloff, Zenodo 10.5281/zenodo.18184441, CC BY 4.0) needs no
rebuilding. It is every order Hyperliquid accepted for bitcoin, ether
and solana in December 2025, with the wallet behind it and what became
of it. The first six hours of 1 and 8 December were taken: 71.5 million
rows from 21,281 wallets.

The orders are replayed in their order against a book that starts
empty (`scripts/race-market/orders.py`, then the `replay` binary). An
order marked post-only that would trade is refused, as the exchange
refuses it; an order that would meet its trader's own order cancels
that one first, as the exchange does; an order leaves when the record
says it left. What the replay cannot have is the book as it stood at
midnight, and each of the fourteen sessions below starts from an empty
book again, so 2.8 million cancellations are of orders this book never
held and are passed over, 2.7 million post-only orders are refused that
the exchange took, and the 572,089 trades are this replay's trades and
not that morning's. The orders, the cancellations, their sequence and
their traders are that morning's.

That leaves 66.0 million asks in fourteen sessions of five million:
33.1 million orders that rest, 32.6 million cancellations and 256,688
orders that trade. It is the opposite of the fills above, where every
order trades: here one in 250 does, which is what a market made by
machines looks like. Five rounds with the first thrown away.

| fourteen sessions, 66.0M asks | seconds | asks a second |
|---|---|---|
| laicai, order book alone | 4.1 | 15,901,000 |
| laicai market, settled, four writers | 24.0 | 2,747,000 |
| exchange-core, its default configuration | 33.3 | 1,983,000 |
| exchange-core, configured for latency | 34.4 | 1,915,000 |
| laicai market, settled, one writer | 45.9 | 1,436,000 |
| lobster | 51.4 | 1,283,000 |
| orderbook-rs | 84.3 | 783,000 |

| times as fast as | all sessions together | 95% interval | sessions won | p, Holm |
|---|---|---|---|---|
| order book alone, against lobster | 12.4 | 8.5 to 18.0 | 14 of 14 | 0.0007 |
| order book alone, against orderbook-rs | 20.3 | 19.6 to 21.1 | 14 of 14 | 0.0007 |
| four writers, against exchange-core default | 1.39 | 1.33 to 1.45 | 14 of 14 | 0.0007 |
| four writers, against exchange-core for latency | 1.43 | 1.37 to 1.50 | 14 of 14 | 0.0007 |
| one writer, against exchange-core default | 0.72 | 0.69 to 0.76 | 1 of 14 | 0.0007 |
| one writer, against exchange-core for latency | 0.75 | 0.71 to 0.80 | 0 of 14 | 0.0007 |

With fourteen sessions 0.0007 is the smallest p the signed-rank test
can give after Holm's correction: every pair went one way in all
fourteen, or in all but one.

This is the flow the market was built for, and it shows. An order that
rests is one reservation and a cancellation is its release, and four
writers do that 1.4 times as fast as `exchange-core`, whose orders hold
nothing in a ledger. One writer does three quarters of `exchange-core`'s
work here against a third on the fills. There are three instruments, so
four writers are in truth three: the fourth has no contract to keep.

### Kalshi

`TrevorJS/kalshi-trades` (CC BY 4.0) is every trade Kalshi has printed,
from June 2021 to January 2026. Kalshi publishes no trader, so the
traders are invented: a thousand makers and a hundred takers, dealt in
turn, which settles no more and no less than real ones would. The
busiest day of each of the 56 months was taken, 9.5 million trades. The
harness numbers instruments in sixteen bits, so a day with more than
65,535 markets keeps its busiest 65,535: that left out 142,074 trades,
one and a half in a hundred, all from the last two months.

| all 56 days, 17.2M asks | seconds | asks a second |
|---|---|---|
| laicai, order book alone | 1.7 | 10,095,000 |
| laicai market, settled, four writers | 13.7 | 1,255,000 |
| exchange-core, configured for latency | 16.8 | 1,020,000 |
| exchange-core, its default configuration | 16.9 | 1,014,000 |
| orderbook-rs | 39.8 | 432,000 |
| laicai market, settled, one writer | 53.0 | 324,000 |

lobster is not in that table because it did not finish: on the three
largest days, of 53,339 books and twice 65,535, it asked for more memory than the
machine's fifteen gigabytes and was stopped. On the 53 days it finished
it took 11.4 seconds to the order book's 0.6.

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against lobster, 53 days | 19.5 | 16.5 to 27.6 | 53 of 53 | 7.2e-10 |
| order book alone, against orderbook-rs | 23.4 | 21.2 to 25.4 | 56 of 56 | 4.5e-10 |
| four writers, against exchange-core default | 1.24 | 0.99 to 2.18 | 52 of 56 | 7.2e-10 |
| four writers, against exchange-core for latency | 1.23 | 0.93 to 2.31 | 52 of 56 | 7.2e-10 |
| one writer, against exchange-core default | 0.32 | 0.25 to 0.58 | 41 of 56 | 0.0001 |
| one writer, against exchange-core for latency | 0.32 | 0.24 to 0.61 | 43 of 56 | 0.0001 |

Read the settled rows with the same care as the 71 days above, and for
the same reason. Most of these days are small, a Java engine is timed
before it has warmed, and days won say more about that than about
either engine. On the fifteen days of 100,000 asks or more, which are
96 asks in every 100, four writers are 1.07 times `exchange-core`
(0.89 to 1.71), ahead on eleven. The interval holds a tie, and the four
days it loses are the four largest and the four latest: from October
2025 four writers do 0.96, 0.83, 0.73 and 0.76 of `exchange-core`'s
work, the last on a day of 5.1 million asks in 65,535 markets. The
fair reading is that on Kalshi's trades four writers lead while a day
is small, are behind once it has tens of thousands of markets, and
that the order book alone is about twenty times the other two over
the record, and eight times at the least on its smallest day.

### Polymarket again, from another party's node

`ieshuaganocry/polymarket-onchain-trades` (CC BY 4.0) is the same chain
as the dataset raced above, read by someone else, and it runs six
months further, to October 2026. Where the two overlap they can be set
against each other. On 13 December 2022 they hold the same 277 fills
and the same quantity. On 9 March 2026 this record has 6.35 million
fills where the other's two-outcome layer has 5.76 million, because
this one is not cleaned into layers and holds every market.

Eight days: 9 and 18 March 2026 again, each cut after its first ten
million asks because a longer day of settled trades does not fit this
machine's memory, and the busiest day of each of the six months the
other dataset does not reach. 33.9 million fills, 55.0 million asks,
up to 53,928 markets in a day.

| all 8 days, 55.0M asks | seconds | asks a second |
|---|---|---|
| laicai, order book alone | 5.5 | 9,988,000 |
| exchange-core, configured for latency | 32.9 | 1,670,000 |
| laicai market, settled, four writers | 33.6 | 1,636,000 |
| exchange-core, its default configuration | 33.7 | 1,632,000 |
| laicai market, settled, one writer | 129.6 | 424,000 |
| orderbook-rs | 141.8 | 387,000 |

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against orderbook-rs | 25.8 | 24.7 to 26.6 | 8 of 8 | 0.039 |
| four writers, against exchange-core default | 1.00 | 0.95 to 1.05 | 4 of 8 | 0.95 |
| four writers, against exchange-core for latency | 0.98 | 0.88 to 1.06 | 3 of 8 | 0.92 |
| one writer, against exchange-core default | 0.26 | 0.25 to 0.27 | 0 of 8 | 0.039 |
| one writer, against exchange-core for latency | 0.25 | 0.23 to 0.28 | 0 of 8 | 0.039 |

lobster finished none of the eight: every one has more than twenty
thousand books and it ran out of memory on each. With eight days 0.039
is the smallest p there is.

Four writers and `exchange-core` are level here, and that is a tie and
not a lead. Day by day four writers go from 1.09 times in March to
0.87 in September and October, as the markets in a day go from 25,000
to 54,000. It is the narrowing the years showed above, six months
further on: the more a day holds, the more the book's kept history
weighs, and the lead of March is gone by autumn.

### Polymarket's second exchange

`TimeSeventeen/Polymarket-v2` (CC BY-NC 4.0, gated: its terms were
accepted to read it) is the successor of the dataset this section
began with, by the same hand and in the same two layers, for the
exchange contracts Polymarket moved to in April 2026. The largest day
of each month from April to December 2026 was taken from each layer,
by the size of its file: 18 days, 29.7 million fills, 52.9 million
asks. Five rounds with the first thrown away.

| all 18 days, 52.9M asks | seconds | asks a second |
|---|---|---|
| laicai, order book alone | 3.7 | 14,346,000 |
| laicai market, settled, four writers | 21.1 | 2,513,000 |
| exchange-core, configured for latency | 26.1 | 2,031,000 |
| exchange-core, its default configuration | 26.2 | 2,017,000 |
| laicai market, settled, one writer | 81.5 | 649,000 |
| orderbook-rs | 83.4 | 635,000 |

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against lobster, 16 days | 18.8 | 16.2 to 23.2 | 16 of 16 | 0.00009 |
| order book alone, against orderbook-rs | 22.6 | 21.7 to 23.3 | 18 of 18 | 0.00005 |
| four writers, against exchange-core default | 1.25 | 1.15 to 1.38 | 17 of 18 | 0.0002 |
| four writers, against exchange-core for latency | 1.24 | 1.11 to 1.39 | 15 of 18 | 0.002 |
| one writer, against exchange-core default | 0.32 | 0.29 to 0.37 | 0 of 18 | 0.00005 |
| one writer, against exchange-core for latency | 0.32 | 0.29 to 0.36 | 0 of 18 | 0.00005 |

lobster ran out of memory on two of the days; on the 16 it finished it
took 58.2 seconds.

Here four writers are ahead again, a quarter faster, with an interval
clear of a tie, and behind on one day, 1 December, the latest of the
two-outcome layer. These
are the same months of the same exchange as the eight days just above,
where the two were level, and 23 May and 17 June are in both. The
difference is what a day holds. This dataset's two-outcome layer has
18,000 to 34,000 markets in a day and is cut at nothing; the other
party's record has every market, 25,000 to 54,000 of them. On the
smaller day four writers lead by a fifth, on the larger by nothing. So
the two records do not disagree: they are two points on the one line
this page keeps finding.

### Hyperliquid's fills

`Hydromancer/hyperliquid-reservoir` (CC BY 4.0) is every fill on
Hyperliquid: its own perpetuals, nine more venues built on it, and its
spot pairs, each fill with the account on both sides. The busiest day
of each month was taken from each of the eleven, 101 days from 2025 and
2026, 112 million fills, 177 million asks. A day much past ten million
asks is cut there, as above; two were. Rows that do not come as a
maker and a taker of one trade were left out, 21,246 of them. And some
orders here met more than a thousand others, where laicai's market
stops one order: each goes in as two or more orders, 27 more orders in
all, to every engine,
so no engine is spared the work and laicai's limit is not hidden by it.
Four rounds with the first thrown away.

| all 101 days, 177.0M asks | seconds | asks a second |
|---|---|---|
| laicai, order book alone | 12.7 | 13,936,000 |
| exchange-core, its default configuration | 98.3 | 1,800,000 |
| laicai market, settled, four writers | 105.9 | 1,671,000 |
| exchange-core, configured for latency | 114.8 | 1,542,000 |
| orderbook-rs | 253.4 | 698,000 |
| laicai market, settled, one writer | 267.3 | 662,000 |

| times as fast as | all days together | 95% interval | days won | p, Holm |
|---|---|---|---|---|
| order book alone, against orderbook-rs | 20.0 | 19.5 to 20.4 | 101 of 101 | 1.3e-17 |
| four writers, against exchange-core default | 0.93 | 0.84 to 1.07 | 76 of 101 | 8.3e-13 |
| four writers, against exchange-core for latency | 1.08 | 0.96 to 1.29 | 84 of 101 | 7.0e-14 |
| one writer, against exchange-core default | 0.37 | 0.33 to 0.43 | 63 of 101 | 0.0009 |
| one writer, against exchange-core for latency | 0.43 | 0.38 to 0.52 | 69 of 101 | 1.6e-06 |

lobster was run once on each day and allowed three minutes for it,
because on these prices it is slow: Hyperliquid's prices are spread
over a wide grid, and lobster keeps a place for every step of it. It
finished 90 days, 86.7 million asks, in 1,396 seconds, where the order
book alone took 6.0: 233 times, and never less than ten on any day. It
did not finish the other eleven, each of 5.7 million asks or more, in
its three minutes; the order book did all eleven in 6.7 seconds. One
run is not a median, and at this distance it does not need to be.

The settled rows need the same reading as before, and more of it. The
small p beside 0.93 is the test counting days, and most days are small
days that a cold Java engine loses. By the time taken, which is what
anyone would pay for, four writers and `exchange-core` are level: both
intervals hold a tie. And the level hides two halves.

| venue | days | asks | four writers against exchange-core default | one writer against it |
|---|---|---|---|---|
| Hyperliquid's own perpetuals | 14 | 96.9 million | 0.71 | 0.28 |
| xyz | 14 | 53.9 million | 0.82 | 0.31 |
| spot | 14 | 9.8 million | 2.10 | 1.14 |
| cash | 7 | 9.0 million | 1.62 | 0.68 |
| io | 5 | 3.5 million | 2.09 | 1.21 |
| the six smaller venues | 47 | 3.9 million | 4.3 to 7.8 | 2.6 to 4.5 |

On the two venues that are 85 asks in every 100, `exchange-core` is
ahead, by two fifths on Hyperliquid's own perpetuals. Two things meet
there. The days are the largest, and the kept history weighs most on
the largest days, as everywhere above. And the trading sits in a few
contracts: four writers share the work by instrument, and when
bitcoin and ether are most of a day, one writer has most of the day
and the other three wait. Kalshi's and Polymarket's thousands of
markets spread; these do not. The order book alone is twenty times
`orderbook-rs` over the record, 17 to 21 times on each venue, and never
less than 14 on a day.

### What the five records say together

| record | asks | order book alone, against lobster | against orderbook-rs | four writers, against exchange-core default | one writer against it |
|---|---|---|---|---|---|
| Hyperliquid, orders as sent | 66.0 million | 12.4 | 20.3 | 1.39 | 0.72 |
| Kalshi, trades | 17.2 million | 19.5 | 23.4 | 1.24 | 0.32 |
| Polymarket, another party's record | 55.0 million | did not finish | 25.8 | 1.00 | 0.26 |
| Polymarket's second exchange | 52.9 million | 18.8 | 22.6 | 1.25 | 0.32 |
| Hyperliquid, fills | 177.0 million | 233, on the 90 days it finished | 20.0 | 0.93 | 0.37 |

The order book is the plain result: never less than 12 times either
of the two other Rust books over a record, and ahead on every day and
session of the 197 that either of them finished, on flows as unlike as
a market maker's cancellations and an election night's takers. lobster
did not finish 24 of them at all. (Those two were the only rivals then. [Since raced
against five more](#seventy-five-sessions-nobody-had-raced), it leads the next by
much less.)

The settled market is a narrower one, and it is the same on every
record. It does more than `exchange-core` does, since every order's
money is held in a ledger that keeps its history, and on four cores it
is ahead where orders mostly rest and are cancelled and on Polymarket
while a day has fewer than about thirty thousand markets, level on
the other fills, and behind on the very largest days and where a few contracts carry
the trading. One writer is behind throughout. Two things would move
it: a history that is not all kept in memory, which is not done, and
writers shared by something better than the instrument's number,
which was done after these races and is measured on four of
Hyperliquid's days in the section after this one. The tables here are
of the market as it was before that.

The measurements are in `bench/race-market-l4.jsonl`,
`bench/race-market-kalshi.jsonl`, `bench/race-market-onchain.jsonl`,
`bench/race-market-v2.jsonl`, `bench/race-market-hl.jsonl` and
`bench/race-market-hl-lobster.jsonl`: times, counts and digests, and no
row of any dataset. Four are licensed CC BY 4.0 and are credited here
to those who made them: the authors of "An Open Book", Hydromancer,
TrevorJS and ieshuaganocry. The fifth, by TimeSeventeen, is licensed
for use that is not commercial, as its predecessor is. A wallet is a
number here and its address is written nowhere.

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

### Starting from the schedule

The trained agents above lost to TWAP, so the next question was whether a
learner that starts as TWAP comes to beat it. A game replays to the byte,
which allows something PPO cannot do: at a moment of a game that TWAP
plays, every other choice is tried from that very moment, TWAP playing on
after it, and the endings are compared. 9,600 games of the training days
were replayed that way, at four moments each. TWAP's own choice came out
at exactly $0.00 more than itself at all 38,400 moments, which is the
check that a replay is exact. Networks learn from what an agent sees what
each choice is worth, and the agent is TWAP, except where they say another
choice is worth $2 more. Last, agent and schedule play the same games of
the tuning days, six a market, and the agent is kept only if it is surely
better there; where it is not, the schedule plays.

The rules were again written down first, and seven settings were tried on
the tuning days. The same twenty days were then opened **a second time**,
because the source has no others; that is weaker than days nobody had
looked at. Ten seeds, dollars a game:

| | execution | against TWAP |
|---|---:|---|
| TWAP | -19.72 | |
| PPO from nothing, as above | -23.43 | -3.70 (-6.06 to -1.70) |
| from the schedule, every seed's agent | -20.51 | -0.78 (-2.20 to 0.63), p 0.29 |
| from the schedule, what the gate let through | **-19.84** | **-0.11** (-0.67 to 0.26), p 0.73 |

**It does not beat the schedule.** The row to read is every seed's agent:
$0.78 a game behind TWAP, with an interval that holds zero. The last row
is a tie largely by construction: nine of the ten agents were ahead of
TWAP on the tuning days, by $0.77 over all ten, but only two passed the
gate, so the other eight entries of that row are TWAP itself. Of the two
that passed, one was $0.17 ahead on the twenty days and the other $1.29
behind. The gate judged on the same three days the margin had been chosen
on, ten agents each had their try at it, and it resamples markets where
what pays differs from day to day; it let through more than it should
have.

Against the learner before it, on the same games, every seed's agent is
$2.92 a game ahead of the PPO networks (0.43 to 5.47), on 15 of the 20
days, and $10.88 ahead of doing nothing where they were $7.96. Its seeds
differ by $0.75 where theirs differed by $2.82, and its worst seed loses
$21.41 a game where theirs lost $31.11. The comparison with PPO was not
written down beforehand; `scripts/race-gym/teach.py table` prints it. All
ten were fitted to the same replays, so their seeds differ by less than
seeds that each play their own games. On 10 April, the one day no agent
had been scored on, the ten were $5.28 behind TWAP and the gated row
$1.07; one day decides nothing.

**On the tuning days, and so not a result:** PPO that was first taught
the schedule tied or lost to it there (four tries, between +$4.5 with an
interval far wider than that and -$1.00), and leaving the schedule for
every choice worth $0.25 more lost $0.88 a game where a margin of $2 was
$2.05 ahead. What was tried there is listed in
[the decision](decisions/0048-an-agent-starts-as-a-rule.md#what-was-tried-on-the-tuning-days).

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

The measurements are in [`bench/race-gym.jsonl`](bench/race-gym.jsonl),
[`bench/learn-gym.jsonl`](bench/learn-gym.jsonl) and
[`bench/teach-gym.jsonl`](bench/teach-gym.jsonl), and how to repeat them is
in [`scripts/race-gym`](../scripts/race-gym/README.md). None of the
recorded days is in this repository.

## A slow market, and whether it can be caught

When Bitcoin moves on Binance, the quotes of Polymarket's five-minute
Bitcoin markets are wrong until somebody changes them.
[OpenMarket](https://arxiv.org/abs/2607.26245) measured a median of 347 ms
in the spring of 2026, among the 28% of moves that were answered at all. It
claims no profit. Could somebody with laicai have taken that? **On the
recorded days up to 13 December, in a replay, yes. Since 18 December, no.**

| | 17 Oct to 8 Nov, 10 to 13 Dec | 14 to 18 Dec, 15:00 UTC | 18 Dec, 16:00 UTC, to 28 Dec |
|---|---:|---:|---:|
| Recorded days | 27 | 5 | 11 |
| Quotes answered, median | 272 ms | 75 ms | 39 ms |
| Order matched after | 160 ms | 160 ms | 110 ms |
| Orders sent | 1,892 | 1,572 | 1,689 |
| Cents an order, by the quotes 30 s later | **+5.13** (3.8 to 6.5) | +0.16 (−0.1 to 0.4) | **−0.26** (−0.7 to 0.2) |
| Cents an order, by how the round ended | **+4.53** (3.4 to 5.7) | +0.56 | **−0.68** (−2.1 to 0.3) |
| Days up | 26 of 27 | 3 of 5 | 3 of 11 |
| The same orders a minute late | −1.94 | −1.73 | −1.99 |
| The test | passed | cannot pass | failed |

Cents are for a share, after the taker's fee, and an order that bought
nothing counts as zero. Ranges are 95%, from `judge.py`, with days as the
unit. The record has no days from 9 November to 9 December. Five days
cannot pass the bar whatever they hold, so the middle column decides
nothing; it is there because the change is in it.

**Method.** The [test](../scripts/lag/PROTOCOL.md) was committed before any
result was seen: which days, which moves, the delays, the fee and the bar.
What was changed afterwards is listed at its end. An order is sent when a
move of five basis points in a second has reached the recording machine,
at the ask that machine had last heard, for what was shown there and at
most 100 shares. It is met with the book as it stood at the venue once the
order had travelled and the venue's hold was over, 150 ms and then 100. To
pass, a period needed p below 0.01 after correcting for three periods, a
gain that held to the end of the round, and a control that gained nothing.

**No delay is short enough.** Matched at the very moment the move arrived,
which no hold allows, an order since 18 December makes 0.35 cents (−0.2 to
1.1), which luck explains. A machine in London hears Binance some 15 to 20
ms sooner than the recorder did. That is worth nothing here: 90 ms gives
−0.24. The delays are also a little kind to the order, by about the 10 ms a
quote takes to reach the recorder; 140 ms gives −0.27 since the 18th and
260 ms gave +4.48 before.

**A better rule did not help.** One was fitted on 17 October to 8 November:
what a share is worth, from Bitcoin's distance to where the round opened
and the time left, bought when that is above the ask, the fee and half a
cent. It was written down and then run on December once. On 10 to 13
December it made 3.25 cents an order on all four days, which is too few
days to pass. From the 14th to the 18th it made nothing. Since then it lost
1.5 cents an order, on every one of eleven days.

**Were the old prices real?** Other people's trades say so
(`scripts/lag/trades.py`, an extra look that was not in the test). In the
first period whoever bought at the old price or better between 150 ms and a
second after a move was, all of them together, $1.73 ahead for each move
(1.08 to 2.47), on 24 of 27 days. The replay gives one buyer alone $2.96, so
it finds more than anybody was seen to take, and what a newcomer would have
got is less than it says. From the 14th to the 18th the buyers were at
−$0.02 (−0.47 to 0.38). Since then they are at $0.84, on 5 days of 11, and
the range is −1.00 to 2.54.

**Matches that never settled** were not what closed the window. A match on
Polymarket settles on a chain a little later and can come back. If only
winners come back, the first period still ends 3.22 cents ahead with 8.5% of
them lost, the worst day in [a study of such
matches](https://arxiv.org/abs/2606.16852), and 0.82 ahead with 24.3%, its
worst hour. At 0.04%, where the study puts the average after Polymarket
changed its wallets in May, none of some 700 winners is due back. In the
book such a match is a reservation that is let go, and no balance moves.

**Twice, by two programs.** `laicai lag` keeps each order in a ledger, in
whole numbers. `judge.py` is a separate program with floating point. On 41
days (all but 18 December, which the periods divide) they send the same
orders, buy the same number and end with the same money to the cent:
$4,785.70 in the first period at 160 ms. They did not at first. The Python
had turned away eighteen orders because 1 − 0.9 is a little less than 0.1.

### What this does not show

- **No order was sent.** That Polymarket would have accepted and filled ours
  is assumed from its rules and the record.
- **Nobody reacts.** Makers who are hit again and again quote wider. The
  gain of the first period is at most what the first dollars would have made.
- **The end of a round is read from its last quotes,** above 90 cents or
  below 10 in the last twenty seconds, and not from the oracle that pays.
  Rounds that ended in between are left out of that row.
- **Why it closed is not shown.** Polymarket started a new engine on the day
  it did, and moved these markets to it four days later.
- **One kind of market, one recorder, eleven days.** A window can open again,
  and `laicai lag` will say so of any day somebody records.

All figures are in [`bench/lag.txt`](bench/lag.txt), both programs', and
[`scripts/lag`](../scripts/lag/README.md) says how to repeat them.

![A window that closed. Until 13 December the quotes answered a move of Bitcoin after a median of 272 ms and an order sent at each move was 5.1 cents a share ahead after fees. Since 18 December they answer after 39 ms and the same order is 0.3 cents behind.](bench/lag-window.svg)

### What else was tried on the days since

If taking stale quotes no longer pays, does anything? A second
[test](../scripts/edge/PROTOCOL.md) was written down first: explore on 14 to
22 December, freeze whatever looks good, run it once on 23 to 28 December,
and believe it only after ten days that had not been recorded yet. Nothing
got as far as being frozen, so the later days are still unopened.

| Tried on 14 to 22 December | Rules | Best of them | Days up |
|---|---:|---|---:|
| Resting at the best price, withdrawn when Binance moves | 5 | −2.85 cents a share | 0 of 9 |
| The same with half, a tenth or nobody ahead in the queue | 8 | −0.52, with nobody ahead | 0 of 9 |
| Selling only the cheap share, at 3, 5 or 10 cents | 8 | −1.10; +0.07 with nobody ahead | 2 and 6 of 9 |
| Buying the dearer share at 80 to 99 cents, 2 to 240 s before the end | 20 | from −16 to +6, the extremes on a handful of fills | 9 of 9 once, on 51 fills |
| Everybody's taker trades, by price, time left and size | 50 buckets | behind after the fee in all but a few | |

A resting order of 20 shares joins behind everything shown at its price and
moves up only when somebody trades there, which is the worst that can
happen to it. With nobody ahead, which is better than anybody gets, it
still loses half a cent a share, and the maker's rebate of a fifth of the
fee gives back 0.3. The rows that are ahead are small and were picked from
twenty; none would survive being counted as one of twenty.

What the trades themselves say is plainer. Over the nine days takers and
makers were about level before the fee, within a few tenths of a cent a
share in most prices and minutes, and takers paid from 0.1 to 1.7 cents in
fees. So the average taker lost about the fee, makers together kept little
more than the rebate, and the fee was the one steady winner. Small takers
were ahead of large ones, which is why a small resting order does worse
than makers do together. Somebody with a better place in the queue or a
better forecast than these rules may well be ahead; this record cannot show
who.

The same limits hold as above, and one more: a replay cannot know how many
of the orders ahead were cancelled, so the truth for a resting order lies
between the first two rows. Every rule that was tried is in
[`bench/edge.txt`](bench/edge.txt).

### And on every other market

The five-minute markets are one corner. A third
[test](../scripts/odds/PROTOCOL.md), again written down first, took every
trade in every market of Polymarket that has since been decided, from a
[public record](https://huggingface.co/datasets/TimeSeventeen/Polymarket-v2)
of 269 days: explore on 3 April to 30 September, freeze at most five rules,
and run them once on October and November.

The months of exploring hold 395 million trades in 983,297 markets. Somebody
who bought at the price shown, at any price from 1 to 99 cents, was within
a cent and a half a share of even, and over all of them 0.02 behind. Sports,
crypto, politics and the rest look the same, and so do markets an hour, a
day or a week from their close. One thing stood out: in markets more than a
week from their close the dear share was a little too cheap and the cheap
one too dear, by one to two cents. Five rules were frozen on that.

| Frozen rule | April to September | October and November | Weeks up |
|---|---:|---:|---:|
| Buy at 90 to 98 cents, more than a month out | +2.33 (0.5 to 3.5) | +0.67 (−7.8 to 5.2) | 8 of 9 |
| Sell at 2 to 10 cents, more than a month out | +2.15 (0.1 to 3.6) | −2.80 (−18.3 to 5.7) | 7 of 9 |
| Buy at 90 to 98 cents, more than a week out | +1.31 (−0.6 to 2.6) | +0.26 (−2.8 to 2.7) | 6 of 9 |
| Sell at 2 to 10 cents, more than a week out | +1.87 (−0.3 to 3.1) | −1.86 (−10.1 to 3.6) | 7 of 9 |
| Buy at 90 to 98 cents, a week to a month out | +0.90 (−1.4 to 2.5) | +0.09 (−2.9 to 2.3) | 4 of 9 |

Cents a share, and the range that 99 of 100 redrawings of the markets give.
None passes, and none comes near: the chance of doing as well by luck is
about a half for each. The second and fourth rows show why. Selling the
cheap share wins a little in most weeks and then one market that was not
supposed to happen does, and takes more than the weeks gave. That is the
trade and there is no free form of it.

![Prices that are fair. At every price from 1 to 99 cents, people who bought at the price shown were within a cent and a half a share of even. Five rules chosen on those months made 0.9 to 2.3 cents a share there, and on October and November none can be told from nothing.](bench/odds-fair.svg)

What this cannot show. It counts a trade at the price somebody else got,
for at most 100 shares, as if ours had been there instead; a resting order
of ours would have stood behind theirs. A trade in October in a market more
than a month from its close counts only if the market was decided by 28
December, which is early, and markets decided early are not like the rest.
December itself, where two of the rules look splendid, is exactly that
sample and decides nothing. The record's older days carry no time of
decision, and it has no file for 29 October. Its licence allows no
commercial use, so only sums are kept here:
[`docs/bench/odds.txt`](bench/odds.txt).

Taken with the two tests above, that is the lag trade, 41 rules on the
five-minute markets and these five, and the one that paid stopped paying
on 14 December. Nothing here
says no trade pays. It says that none we could write down beforehand and
check on days it had not seen did.

### Agents trained on it

A fixed rule is one way to trade a slow market. The last
[test](../scripts/lag/GYM.md), written down before any network was trained,
let agents learn their own in `laicai gym`. For this a recorded day can now
carry a price from outside the market, and an agent sees Binance's price
beside the order book. A game is half a minute from a sharp move of
Bitcoin: 20 shares either way, a choice every 40 ms, the venue's fee, the
venue's hold on an order before it reaches the book, and whatever is held
at the end sold back into the book. Four networks were trained by PPO from
nothing and four were first taught the rule and then trained on, once on
the old engine's days and once on the new one's, 6 million steps each. The
days they were judged on were played once.

| Dollars a game, where Bitcoin had moved | old engine, 10 to 13 December | new engine, 23 to 28 December |
|---|---:|---:|
| does nothing | 0.00 | **0.00** |
| the rule of `laicai lag` | +0.59 (0.48 to 0.69) | −0.09 (−0.16 to −0.01) |
| PPO from nothing, 4 networks | −0.63 (−1.00 to −0.22) | −0.16 (−0.36 to 0.01) |
| PPO taught the rule, 4 networks | **+1.08** (0.66 to 1.50) | −0.34 (−0.48 to −0.20) |
| the taught networks against the rule | +0.49 (0.18 to 0.80) | −0.25 (−0.33 to −0.18) |
| days the taught networks were up | 4 of 4 | 0 of 6 |

Ranges are 95%, from drawing days and networks again together; 1,299 games
on the old engine's days and 1,665 on the new one's.

**Where there was a trade, a taught agent found more of it than the rule.**
On four December days of the old engine that no agent had seen, the rule
made 59 cents a game and 7.0 cents a share, close to what `laicai lag` had
counted for it on the same days by other means (5.7 to 10.4 cents a share
a day there, 6.1 to 8.8 here). The networks that started from the rule
made $1.08 a game: they trade in four games of five where the rule trades
in two, for 5.6 cents a share. Networks that started from nothing lost
money on every day. Four days decide little, and these are days of a
market that has since changed.

**On the engine that runs now, nothing learned is ahead.** The rule loses,
both kinds of network lose more, on every one of the six days, and the
two networks that came out best had all but stopped trading: one traded
nothing at all, the other 1,167 shares in 1,665 games for 3 cents a game.

**The gate did its work and was too strict once.** A network was to play
on the judged days only if it had been ahead of doing nothing on the tuning
days. On the new engine it let none of the eight through, which was right.
On the old engine it let through two of the four taught networks, because
the tuning week held few moves and two of them ended it a few dollars
down; what it let through made $0.54 a game (0.00 to 1.11), no better than
the rule.

![Agents in a slow market. old engine, the rule: +0.59; old engine, PPO from nothing, 4 networks: -0.63; old engine, PPO taught the rule, 4 networks: +1.08; new engine, the rule: -0.09; new engine, PPO from nothing, 4 networks: -0.16; new engine, PPO taught the rule, 4 networks: -0.34.](bench/gym-lag.svg)

What this cannot show, beyond what the replay above cannot: an agent
decides every 40 ms and not at once. The book further than ten cents from
the price is left out. On the old engine a fifth to a quarter of what was
traded finds nobody in the rebuilt book, because the record heard of
trades late, so an agent that waits is filled less often there than it
would have been. The quiet games lie a minute from a move and are not
quiet: the rule made 11 cents a game in them on the old engine. Numbers:
[`docs/bench/gym-lag.txt`](bench/gym-lag.txt).

## One strategy that held

**Follow the buyers.** Once a week, of the fifty most traded coins on
Binance's futures, own the ten that buyers had been taking from the offer
most over seven days, and be short the ten they took least. The rule, its
costs and the bar were [pushed](../scripts/strategies/PROTOCOL.md) before any
day after 2022 was read. From 2023 to 2026 it made 99% a year after costs, at
a Sharpe ratio of 1.50. (Yearly figures in this section are daily results
added up, without compounding.) It is one of 26 that were judged together,
and with all 26 tries allowed for, luck does as well 2.4% of the time.

![Ten thousand dollars that followed the buyers. Prices came from Binance through a record on Hugging Face. Every Sunday the strategy owned the ten coins bought hardest and bet against the ten bought least. laicai kept the account. 10,000 dollars became 219,113; the same money kept in Bitcoin became 29,741, and coins drawn by lot left 5,963 in the middle case. It fell by 46% on the way. Four other programs, NautilusTrader, vectorbt, bt and backtrader, came to between 219,002 and 219,114.](bench/strategies-story.svg)

Most of the gain came late: at the end of 2024, after two years, the 10,000
dollars were 17,992, and the same money in Bitcoin was far ahead. Bitcoin is
shown bought once, without costs. The account pays all of its own, and begins
with what the rule had chosen the Sunday before. Its deepest fall, 46%, ran
from 11 June to 7 September 2026.

![Follow the buyers. Every week, own the ten coins buyers were taking most and be short the ten they took least, 2023 to 2026. A dollar became 13 to 62 dollars, on whichever weekday it traded. Of 7,000 accounts that drew their coins by lot, 4 ended with as much.](bench/strategies-winner.svg)

**Luck, asked again.** For each weekday, 1,000 accounts drew their coins by
lot from the same fifty on the same days. They were paid the same funding and
charged no costs, and the rule paid its own. Of the 7,000, 4 ended with as
much as the rule and 10 had as good a Sharpe ratio, nearly all on Tuesdays,
its worst day. The lot in the middle lost half of its money, and 1,364 were
closed for want of margin.

**It is not a comfortable thing to own.** On its seven weekdays it ended with
13 to 62 times what it began with, and fell by 38 to 59% on the way.

| | A year | Sharpe | |
|---|---:|---:|---|
| As tested, on Sundays | +99% | 1.50 | deepest fall 46% |
| A seventh on each weekday | +108% | 1.87 | |
| At 30 basis points a side instead of 10 | +73% | 1.10 | |
| At 50 | +47% | 0.71 | 2024 lost 61% |
| Without its five best and five worst coins | +64% | 1.09 | 2026 is at −23% |
| Without ten and ten | +45% | 0.80 | 2026 is at −30% |

Five of the 317 coins it held gave more than half of what it made. In 2024
the Sunday account lost 18%. The fiftieth coin turns over some 31 million
dollars a day, so this is for small money.

### What laicai adds to it

laicai did not find these coins. The rule did. What laicai adds is an answer
to three questions a backtest usually leaves open: what the rule really came
to, whether the account was alive all the way, and whether the record of it
can be believed.

![What laicai adds to it. The Sunday account began with 10,000 dollars: prices gave 101,604, funding 140,387, fees took 32,879, and it ended with 219,113. Without funding it would read 56,485. Borrowing up to 1.5 times, all seven weekday accounts live; at 4 times none does. laicai closes 21 of 49 accounts; vectorbt closes none, though 10 of them had been below nothing.](bench/strategies-edge.svg)

**What it came to.** `laicai replay` keeps the account in the ledger, and
every gain, fee and funding payment is a booking. Funding passes
between those who own a contract and those who are short of it, and this
rule was paid more than it paid: a quarter of what its days add up to.
Leave it out and the seven accounts end with 3.8 to 22 times what they began
with, not 13 to 62. Three open programs were given the same closes and weights as they come,
which is without it. ([Taught to count it](#beside-four-other-programs),
they agree with laicai there too.)

| Sundays, 10,000 dollars to begin with | Funding counted | Without |
|---|---:|---:|
| **laicai** `replay` | **219,113** | 56,485 |
| [vectorbt](https://github.com/polakowo/vectorbt) 1.2.3 | | 56,486 |
| [backtrader](https://github.com/mementum/backtrader) 1.9.78 | | 56,486 |
| [bt](https://github.com/pmorissette/bt) 1.4.1 | | 56,512 |

**How far it can be pushed.** The margin is a reservation, and when the book
has no room for it the account is closed. Holding up to 1.5 times the account
on each side, all seven live. At 2 times the Monday account is closed, on 14
June 2026, and at 4 times all seven are. Of 49 such accounts laicai closes 21.
vectorbt, as it comes, closes none, and 10 of them had been below nothing. It
places no orders for an account while it is there, but it keeps what the
account holds, and if prices come back it carries on. The Monday account at
2.5 times was 23 times its money in debt on 14 June 2026, and is reported to
end with 61 times what it began with. bt and backtrader, on Sundays only,
stay above nothing up to 4 times and end below it at 5. In laicai the margin
can be set to nought, and an account with nothing left is closed all the same.
While the accounts live, laicai and vectorbt agree within 0.04%.

Two of the 21 lost more than they had, both on Mondays: 409,794 dollars more
at 2 times and 746,837 at 3. laicai's book ends at nothing there, because an
account cannot pay what it has not got, and `replay` says the rest as
`unpaid`. A venue may ask for it.

A closed account is not always an empty one. The margin is asked for at the
close of each day, and what is left after the sale is kept. With `--worst`,
at the worst moment of each day and everything against the account at once,
one of the seven is closed even without borrowing.

**Whether to believe it.** The account was worked out a second time in
Python, with nothing of laicai's but the tape. In whole numbers, with the
same rounding, it is the ledger's to the millionth of a dollar at the end of
every one of 1,455 days on all seven weekdays. With fifty decimal places and
no rounding it is never more than 35 cents away, in accounts that end with up
to 622,327 dollars. The Sunday journal holds 58,048 postings, and `laicai
check-journal` runs through them again. One bit was flipped in it at 300
random places, one at a time, and it refused all 300. That shows damage. It
does not show who wrote a journal: whoever makes one up from a false tape gets
one that checks.

### Beside four other programs

![The same strategy in five programs. With funding, ten thousand dollars became 219,113 in laicai, 219,112 in NautilusTrader, 219,114 in vectorbt and backtrader and 219,002 in bt. laicai has funding and the closing of an account built in, NautilusTrader in its newer engine, and the other three needed our add-ons for funding. Only laicai was found to have a journal that refuses a flipped bit. One account took vectorbt 0.09 seconds once compiled, laicai 0.13, bt 1.21, NautilusTrader 5.74 and backtrader 6.46. NautilusTrader and backtrader send live orders, laicai does not.](bench/strategies-rivals.svg)

**Five programs, one answer.** None of the other four counts this funding in
the engine we timed, and each can be taught to in a few lines, which we wrote
(`rival_times.py`, `rival_nautilus.py`). Then all of them say what laicai says:

| Sunday account, funding counted | Ends with, dollars | One account | 100 accounts, no funding |
|---|---:|---:|---:|
| **laicai** `replay` | **219,112.51** | 0.13 s | **12.0 s** |
| vectorbt 1.2.3, our order function, compiled | 219,113.87 | **0.09 s** | 14.3 s |
| bt 1.4.1, funding as coupons | 219,002.07 | 1.21 s | |
| NautilusTrader 1.231, standard engine, our module | 219,112.35 | 5.74 s | |
| backtrader 1.9.78, funding as added cash | 219,113.87 | 6.46 s | |

**vectorbt is the quicker one on a single account,** once it has compiled for
5 seconds. laicai is a whole process that reads its tape as text, and the
others start from arrays or objects in memory. Its tape here holds the prices of
the coins that are held; given every coin of the market, 355 a day, it takes 0.22 s. A hundred
accounts one after another are close to a tie: 12.0 s against 14.3 for
vectorbt's ready-made Rust engine and 18.5 at best for its Numba one. Beside
the other three laicai is 9 to 50 times as fast.

**What laicai has that had to be added, or was not there:**

- *Funding.* It is a column of the tape, and each payment is a booking. Only
  NautilusTrader's newer engine has it too.
- *A margin that cannot be forgotten.* laicai closes an account that cannot
  hold it, always, and says what was lost beyond it. NautilusTrader's newer
  engine does if told to. The other three carry on: vectorbt's curve does show
  an account below nothing, and no warning comes with it.
- *A record that can be checked.* `laicai check-journal` refuses a journal
  with one bit flipped. We found nothing like it in the other four.

**What they have that laicai has not.** NautilusTrader and backtrader send live
orders, fill them inside the day and know many more kinds of them. vectorbt
draws and compares. `laicai replay` does none of that.

**NautilusTrader comes closest.** Its newer engine was given 2026 alone, on
seven weekdays at seven levels of borrowing, with the same margin of 5%. Of 49
accounts both programs kept 26 and both closed 21; two more were closed by
NautilusTrader only. Of the 26, 23 are never more than 4 cents apart, two 12
and 31 dollars, and one 31,735: there NautilusTrader sold most of the account
on the worst day and went on. Of the 21, 7 were closed on different days, and
what is left differs widely, because it sells coin after coin where laicai
sells all at once, and our strategy there buys again a week later where laicai
has stopped. On Thursdays at 4 times it so ended with 370,559 dollars and laicai
with 8,736. Neither is wrong; they are two ways to go on from the same
trouble.

**Not every rival was run.** QuantConnect's LEAN has models for funding on
crypto futures and for margin calls, and Freqtrade keeps each position's margin
apart, by its documents, so it could not hold this as one account. Neither was
tried. So this does not say that laicai is ahead of everything, or of these
four in everything.

### What laicai decided

The test ranked another strategy first. Coins that rose for four weeks made
more (+123% a year against +99%), at a better Sharpe ratio (1.53 against 1.50)
and with less luck in it (0.007 against 0.024). In the ledger its account is
closed on three of seven weekdays, on 8 September 2025, and this one's on none.
That is why this section is about the second.

laicai was not the only way to see it. The first sign was a sum in Python that
made no sense, 28,562% a year, and `laicai replay` was written to find out why.
vectorbt shows heavy losses on those three days as well, ending with 42, 38 and
5% of the money, and does not say that the account had been below nothing
(`others.py`, [output](bench/strategies/rivals-first.txt)).

### What this does not show

- **Tomorrow.** All of this is about days that are over. `forward.json` holds
  the rule, spread over the weekdays, and its bar, for 30 December 2026 to 31
  December 2027. That is the only test nobody could have bent.
- **That it can be traded.** No order was sent, and closes are taken as prices
  one could have had. A coin that trebles in a day has no such price for
  anybody in a hurry.
- **That it was chosen blind.** The days were kept back and the rules were
  not: whoever picks from the literature in 2026 knows some of what 2023 to
  2025 were like. The protocol lists what had been read. The weekdays, lots
  and leverage were thought of after the pass.
- **That it was the only one tried.** Twenty-five rules were, from carry and
  momentum to earnings, and fourteen of them in one book. One other passed,
  coins that rose for four weeks, and its account is closed on 8 September
  2025 if it trades on a Wednesday, Thursday or Friday. The other 24 did not
  pass. [All 26 rows](bench/strategies/held-out.txt) and what was mended
  after the run are kept, because a winner means little without the number
  of tries.

## Debts around loops

How fast is the most that can be cancelled around loops found, and is it
worth finding? `laicai net` against the two open solvers most people would
reach for: Google's OR-tools 9.15 (min-cost flow, a cost-scaling method)
and LEMON 1.3.1 (network simplex and cost scaling).

**Debts that were not debts.** USDT and USDC payments on Ethereum, each
read as if the payer owed it to the payee. Nobody would have saved the
money below. This measures the shape of a real payment graph and nothing
else; two records of real debts [come after it](#two-records-of-real-debts).
Neither is the invoices of a town's businesses, which nobody publishes as
far as we could find, and those may look different again.

**Method.** The rules were written before there was a solver of ours.
Twenty days were drawn by a seeded generator from January 2024 to October
2025 and fetched after our search and every rival's settings were frozen.
From each day come three graphs: the day, a stretch of a quarter of its
payments in a row and one of a twenty-fourth, called six hours and an hour
here although by the clock they are longer or shorter. Payments
between the same two accounts in the same direction are added up first,
for everybody. The rivals run with the pivot rules and methods that were
fastest on three other days, asked both for the most cancelled and for
the least left. Ten rounds a graph, taking turns, from arrays in memory to
the flow on every debt, one thread, four shared cores of an Intel Xeon at
2.3 GHz. All programs found the same total on all sixty graphs, and all of
laicai's answers passed the checker.

A graph's figure is the median of *whichever rival was fastest on that
graph* over laicai's median. The intervals are 98.33%, for three
comparisons, over days.

| | an hour | six hours | a day |
|---|---:|---:|---:|
| Debts, in the middle | 9,152 | 48,898 | 180,225 |
| laicai | 1.14 ms | 8.97 ms | 57.2 ms |
| LEMON, network simplex, best rule | 2.75 ms | 33.6 ms | 669 ms |
| LEMON, cost scaling | 8.98 ms | 74.0 ms | 491 ms |
| OR-tools | 9.91 ms | 97.7 ms | 701 ms |
| **Fastest rival over laicai** | **2.09** | **3.78** | **8.51** |
| 98.33% interval | 1.88 to 2.33 | 3.47 to 4.12 | 7.68 to 9.30 |
| Graphs laicai lost | 0 of 20 | 0 of 20 | 0 of 20 |
| Checking the proof | 0.07 ms | 0.64 ms | 3.08 ms |

Raced a second time, on the code of 0.2.0, and these are its figures. The first
run had 2.16, 3.77 and 8.53.

**Where laicai loses.** Much of that lead is a step the others leave to
their caller: debts on no loop cannot be cancelled, and laicai drops them
first. Hand the others only the part on loops, with that work done for
them and not counted, and the network simplex is faster on small graphs:

| Given only what is on loops | an hour | six hours | a day |
|---|---:|---:|---:|
| Fastest rival over laicai | **0.58** | **0.76** | 1.72 |
| 98.33% interval | 0.51 to 0.65 | 0.71 to 0.91 | 1.36 to 2.00 |
| Graphs laicai lost | 20 of 20 | 18 of 20 | 0 of 20 |

At those sizes it is a difference of a third of a millisecond, or one and
a half. Somebody who writes C++ and cuts the graph down themselves should
take LEMON for them.

**What it cancels.** The share of everything owed, in the middle of the
twenty days, and what it takes to book it (`run.py worth`):

| | an hour | six hours | a day |
|---|---:|---:|---:|
| Doing nothing | 0% | 0% | 0% |
| Each pair by itself | 18.4% | 22.2% | 27.6% |
| Around loops | **24.1%** | **43.3%** | **61.9%** |
| The same, if everybody who owes more than they are owed brings a tenth of the difference | 36.4% | 54.3% | 69.5% |
| Cash that takes, of everything owed | 3.9% | 2.1% | 1.3% |
| Transfers in one clearing | 2,524 | 21,200 | 109,114 |

The shares swing from day to day: loops cancel between 46% and 85% of a
day, and between 4% and 60% of an hour.

**A chain holds 70,000 transfers, and a clearing may be several.** All
forty of the shorter graphs fit one chain, and five of the twenty whole
days. Until [0049](decisions/0049-a-large-clearing-is-several-fair-ones.md)
the other fifteen were refused. Now a clearing is split into whole loops,
and every chain of it leaves the book fair (`run.py chains`):

| The twenty days | |
|---|---:|
| Booked, as one chain only | 5 |
| Booked, in chains of whole loops | **20** |
| Chains a day | 2 in the middle, 1 to 5 |
| More transfers than one chain would be, for the fifteen | 2% to 10% |
| Splitting | 18 ms in the middle, 57 ms at most |

The quarter of 18 October 2025, 87,142 debts among 66,968 parties, went
through the binary from files: 0.4 s to take in, 0.5 s to propose, 1.1 s
to approve, sign 14,000 statements and book, each a run of its own that
reads the journal again. The largest of the days, 8 October 2025 with
382,310 debts among 260,997 parties, takes five chains: 1.7 s to take in,
2.4 s to propose and 10.0 s to approve and book, which cancels 43.7 of
56.5 billion dollars. Most of the ten seconds is working the split out
again for each chain.

The rivals in the race are solvers and book nothing, so there is nobody
to compare the booking with. The Cycles protocol settles such loops on a
blockchain; we have not run it.

### Two records of real debts

Fetched after the race and no part of its test (`obligations.py`, then
`run.py real`; the rivals, their settings and the ten rounds are the same).

**What banks in one country are owed by another**, from the Bank for
International Settlements, second quarter of 2026: 211 countries, 2,988
debts, 42.8 trillion dollars. These are totals between countries. No two
banks could cancel them, so the shares say how the debts lie and not what
anybody would save.

**The XRP Ledger**: all 4.2 million open trust lines of one ledger of 25
December 2026, where whoever issued a balance owes it to whoever holds it.
The twelve currency codes with the most lines, 34,191 to 207,494 debts
each. Two issuers' USD are added up as if they were one thing, which can
only make more loops.

| | banks, by country | XRP Ledger, each of twelve |
|---|---:|---:|
| Each pair by itself | 47.7% | under 0.01% |
| Around loops | **56.7%** | **under 0.01%** |
| Fastest rival over laicai, whole graph | 1.24 | 1.09 to 1.80 |
| The same, given only what is on loops | **0.46** | **0.55, 0.84**, 1.03 |

**On the XRP Ledger netting is worth nothing.** A few issuers owe
everybody and hardly anybody owes them, so nine of the twelve have no loop
at all, and the other three (BTC, CNY and USD) next to none. The same will
be true wherever customers hold balances with one house. Netting needs
parties who both owe and are owed. Among the banks most of the gain is
already there pair by pair; loops add nine points.

laicai was the fastest on all thirteen whole graphs, by less than on the
payments, and slower on three of the four that have loops once somebody
has cut them down. Those take a few thousandths of a millisecond on the
XRP Ledger, and 0.12 against 0.05 ms for the banks. (The banks were run again for 0.2.0,
the XRP Ledger was not.)

How the ledger was read was written down first, and changed once, after
the graphs' sizes were seen and before anything was netted: some issuers
hand out up to 10^29 of a thing, and scaling such totals into range
rounded nearly every ordinary debt in four currencies to nothing. Lines
above a trillion units are left out (322 in the twelve).

## A payment day

How much less money does a house take if payments can wait for each other,
and how long do they wait? First `laicai pay` by itself, then [beside three
other programs](#the-payment-day-raced).

**The payments.** USDT and USDC on Ethereum, on twenty days drawn by a
seeded generator from January 2024 to October 2025. The rules were written
first; two other days were looked at while the house was built. A house is
the 10, 100 or 400 accounts that paid and were paid the most that day, and
its payments are those among them. Nobody here waited or had to: the payers
had the money. What is measured is what the same payments take in a house
where they can wait. They are not a bank's payments, and a bank's may look
different.

**The money.** The *least* is what everybody has to bring for the whole day
to settle in one instant. The *most* is what it takes for no payment to
wait. Between them, everybody brings the least and a share of the
difference. `laicai pay --plan` runs the day at each level.

A house of 400 parties, 10,073 to 93,681 payments a day; the middle day of
twenty, with the lowest and highest in brackets:

| Share of the difference | Money used, of the most | The average dollar waited | Payments that settled at once |
|---:|---:|---:|---:|
| 0% | 73% (38 to 82) | 117 min (58 to 293) | 48% (33 to 65) |
| 10% | 75% (40 to 83) | 97 min (49 to 251) | 62% (45 to 76) |
| 25% | 78% (41 to 86) | 72 min (45 to 205) | 75% (56 to 83) |
| 50% | 82% (44 to 90) | 39 min (24 to 125) | 86% (78 to 91) |
| 75% | 88% (46 to 93) | 28 min (9 to 101) | 94% (90 to 96) |
| 90% | 91% (53 to 96) | 22 min (6 to 96) | 97% (94 to 98) |
| 100% | 100% | 0 | 100% |

At every level on every day, all of it had settled by the end. With 100
parties the least is 76% of the most and the wait 97 minutes; with 10 it is
84% and 21 minutes, and on some of those days there is nothing to save.

**Is it the letting go together, or only the waiting?** The same line, the
same money, but each payment made by itself when its payer has enough. With
the least money 32% of the value (7 to 72) never settles in a house of 400,
and 40% (2 to 83) in one of 100. With half the difference on top it is still
13% and 15%.

**How fast.** In memory, on one of four shared cores of an Intel Xeon at 2.1
GHz, the middle day of twenty:

| | 10 parties | 100 | 400 |
|---|---:|---:|---:|
| Payments in the day | 503 | 9,664 | 24,994 |
| Which of a whole day's payments can settle, with half the least money | 0.01 ms | 0.21 ms | 0.97 ms |
| Proving it | 0.01 ms | 0.50 ms | 1.58 ms |
| The day one payment at a time, with the least money, payments a second | 318,242 | 116,601 | 27,936 |
| The same with half the difference on top | 435,782 | 426,821 | 343,144 |

One at a time, every payment is booked in double entry and whatever it sets
free is worked out, proved and booked before the next. On the day that was
hardest for it, the house with the least money did 5,617 a second, and the
slowest single payment of all took 5.6 ms. These are single runs of each day
on a shared machine. Through the binary each line is flushed to a cloud disk
before it is answered, and so is a mark of how far the house came: one day of 5,939
lines took 0.75 s, the median of five runs.

`scripts/real/payday.py` fetches the days and repeats all of it; every day's
figures are in [`bench/payday.json`](bench/payday.json). No address is.

### The payment day, raced

Three open programs untie payments that wait for each other:
[unjam](https://github.com/Fipsicipsi/unjam) (Rust),
[tidelock](https://github.com/iMaNno7/tidelock) (Go) and
[gridlock](https://github.com/vantacorehq/gridlock) (Rust). They got the same
payments and the same money on the same twenty days. Every program that got
through a day gave the same answer for every payment: whether it settled, and
with which one. No program wrote to a disk.

The rules were committed before the race. laicai alone had been timed on these
days before, for the table above. After the race a review found that our driver
asked unjam more often than it had to. It was mended, and laicai, unjam and
tidelock ran all of it again; these are the second figures.

**One question.** A whole day's payments wait, everybody has half of the
least, and what can settle together does. Milliseconds, the middle day, with
the lowest and highest:

| | 10 parties | 100 | 400 |
|---|---:|---:|---:|
| laicai | 0.010 (0.001 to 0.041) | 0.289 (0.116 to 1.323) | 1.021 (0.386 to 7.838) |
| unjam | 0.021 (0.003 to 0.039) | 0.441 (0.135 to 2.008) | 1.440 (0.653 to 6.751) |
| of which its search | 0.010 | 0.252 | 0.877 |
| tidelock | 0.482 (0.012 to 1.265) | 14.0 (4.0 to 72.2) | 42.8 (13.9 to 176.7) |
| of which its search | 0.058 | 1.029 | 4.973 |
| gridlock | 8.144 on 12 days | gave up | gave up |
| laicai with its proof | 0.022 (0.002 to 0.075) | 0.911 (0.278 to 4.416) | 2.560 (0.961 to 18.824) |

laicai was faster than unjam on 49 of the 60. That is with what unjam does
before it searches, which is to build its own copy of the payments. Its search
alone took less time than laicai's whole answer on 44 of the 60. laicai's proof
is work the others do not do, and with it laicai is behind unjam on 52. tidelock
takes payments in one by one and cannot be asked this question alone, so its
search is the fairer row to look at.

**A day, one payment after another.** After each payment, whatever can settle
does. Here laicai's time includes double entry, a journal in memory and the
proof of every release. Payments a second, the middle day:

| Money | Parties | laicai | unjam | tidelock | gridlock | laicai beside whichever other was fastest that day |
|---|---:|---:|---:|---:|---:|---|
| The least | 10 | 310,627 | 749,006 | 618,286 | 202,315 | 0.43 times as fast (0.05 to 0.71), ahead on 0 of 20 |
| The least | 100 | 118,644 | 52,141 | 57,390 | through no day | 1.50 times as fast (0.67 to 2.48), ahead on 19 of 20 |
| The least | 400 | 27,595 | 7,636 | 10,566 on 18 days | through no day | 2.80 times as fast (1.20 to 5.15), ahead on 20 of 20 |
| Half the difference on top | 10 | 491,970 | 1,896,904 | 904,243 | 456,427 | 0.25 times as fast (0.05 to 0.55), ahead on 0 of 20 |
| Half the difference on top | 100 | 427,681 | 230,757 | 209,427 | 14,612 on 8 days | 1.49 times as fast (0.97 to 2.21), ahead on 19 of 20 |
| Half the difference on top | 400 | 365,569 | 34,615 | 83,942 | through no day | 4.00 times as fast (2.25 to 6.21), ahead on 20 of 20 |

In a house of ten laicai lost every day to both unjam and tidelock, and with
half the difference on top about half of the days to gridlock too. There is
little to search for there, and laicai books and proves where the others keep a
balance. From a hundred parties on, the search is what costs, and laicai does
it only among the payments that can have been set free.

The slowest single payment of a day is not where laicai leads either. With the
least money unjam's was shorter on 20, 19 and 13 of the twenty days with 10, 100
and 400 parties, and with half the difference on top on 20, 18 and 4.

unjam answers one question and keeps nothing for the next, so it was not made
to be asked again and again; a small keeper of ours holds the balances and the
queue for it. tidelock lets its user choose how often it searches. Here it was
after every payment, because less often is another question with another answer.
gridlock looks for the settlement worth the most by trying, and stops after a
million steps.

A program had 30 seconds for a day. tidelock ran out of them twice, with 400
parties. Each day is the median of three runs, or one if it took more than five
seconds. The machine is the shared one of the table above. Nothing here says
how fast any of them is when it has to survive a loss of power. laicai and
tidelock can write a journal to the disk; it was left out for both. The rules
and drivers are in [`scripts/race-paying`](../scripts/race-paying/README.md),
and every run is in [`bench/race-paying.json`](bench/race-paying.json).

## Five costs that grew with the office

Everything above times the core. This times what stands around it, before
and after [0057](decisions/0057-the-edges-are-made-as-fast-as-the-core.md),
whose predictions were written before the results.

**The data.** The SEC's Form N-PORT for the second quarter of 2025, every
fund a client: once all of it that has a CUSIP and counts in shares (4,000
funds, 45,466 securities, 546,744 holdings), once 1,000 funds (11,348
securities, 133,093 holdings). The prices that arrive while the server runs
are those of the third quarter. The orders are
Hyperliquid's fills turned into orders, from the four days described above
(`Hydromancer/hyperliquid-reservoir`, CC BY 4.0): 20,000 in the busiest
market of each day, and 100,000 over 190 markets. A fill always trades, so
nobody here cancels, and no order waits long.

**The method.** `main` at 812fd2f against this change, both as the binary a
person runs, over HTTP or on a file of orders, on a four-core cloud machine.
Thirteen rounds, nine for the inbox and three for the large office, each
build once a round in an order drawn at random. The first round is thrown
away, except of the three. Medians; the interval is a bootstrap of the ratio
of medians; the test is Mann-Whitney's with Holm's correction over all
rows that had enough rounds. Every answer, and for the markets the digest
of every book, had to be the same from both builds.

| | Before | After | Times as fast (95%) |
|---|---:|---:|---:|
| Open the office of 1,000 clients | 4.16 s | 1.18 s | 3.5 (3.5 to 3.6) |
| Open it again from its journal | 5.13 s | 1.40 s | 3.7 (3.6 to 4.0) |
| A file of 11,439 prices arrives | 367 ms | 26.8 ms | 13.7 (13.4 to 14.7) |
| `performance`, asked again | 2.26 ms | 0.30 ms | 7.6 (7.0 to 8.4) |
| `propose_booking` | 0.84 ms | 0.39 ms | 2.2 (2.0 to 2.4) |
| Market, 20,000 orders, November 2025 | 1.44 s | 0.166 s | 8.7 (8.4 to 8.9) |
| Market, 20,000 orders, January 2026 | 1.42 s | 0.163 s | 8.7 (8.3 to 9.1) |
| Market, 20,000 orders, March 2026 | 1.48 s | 0.168 s | 8.8 (8.5 to 8.9) |
| Market, 20,000 orders, December 2026 | 1.46 s | 0.176 s | 8.3 (8.0 to 8.7) |
| 190 markets, 100,000 orders | 3.10 s | 1.30 s | 2.4 (2.3 to 2.4) |
| Market, 1,500 orders, a flush made to take 4 ms | 6.47 s | 0.053 s | 121 (119 to 123) |
| `nav` a second, 3,000 files in the inbox, 16 callers | 346 | 3,776 | 10.9 (10.8 to 11.0) |
| its 99th percentile | 58.6 ms | 8.4 ms | 7.0 (5.9 to 7.8) |

Each of these has a corrected p below 0.005. The large office, three rounds
and so no test:

| | Before | After | Times as fast |
|---|---:|---:|---:|
| Open the office of 4,000 clients | 165 s | 5.3 s | 31 |
| A file of 19,444 prices arrives | 4,991 ms | 50.9 ms | 98 |
| `performance`, asked again | 9.50 ms | 0.30 ms | 32 |
| `propose_booking` | 1.96 ms | 0.40 ms | 4.9 |
| Reports for the year-end: one client, before; all 4,000, after | 149 s | 10.1 s | |

**What did not change.** `nav`, `exposure`, `custody` and `overview`, in both
offices, and an inbox with one file: no difference that the test could tell
from noise.

**What it is not.** This machine's flush takes 0.1 ms, which few disks that
keep their word do; the 4 ms were added by a shim that waits before each
one. The orders were all waiting in a file. A market whose orders come one at
a time gains nothing from sharing a flush. The timings are of the build
before the reviewer's findings were mended; the final one
was then held against the old one for two or three more rounds, with the same
answers and much the same ratios. The raw timings are in
[`bench/office-edges.jsonl`](bench/office-edges.jsonl).

## A crowd at the door

The table of many agents above has every client on its best behaviour. This
one is before and after
[0058](decisions/0058-nobody-at-the-door-keeps-the-others-out.md), which is
about the others.

**The method.** `0d45f82` against this change, as the release binary with the
example office, archive and journal on disk, on a four-core cloud machine
that the clients run on too. Both builds in every round, taking turns to go
first: seven rounds of two seconds for the first rows, three for the slow
disk and the neighbour, two for the rest. Medians, with the lowest and
highest round.

| | Before | After |
|---|---:|---:|
| `nav` a second, 1 connection | 2,851 (1,399 to 3,336) | 3,788 (1,523 to 4,675) |
| 64 connections | 6,784 (5,158 to 6,990) | 11,361 (7,752 to 11,820) |
| 256 connections | 7,062 (5,673 to 9,008) | 13,228 (9,135 to 16,611) |
| their median call | 37.4 ms | 21.1 ms |
| 1 connection, a flush made to take 4 ms | 202 | 205 |
| 64 connections, the same | 4,377 | 6,601 |
| 256 connections, the same | 5,843 | 9,115 |
| One agent's median call, another on 64 connections | 37.4 ms | 1.7 ms |
| another on 500 connections | 306 ms | 1.7 ms |
| its 99th percentile then | 321 ms | 6.2 ms |
| One agent's median call, beside 60 strangers who send 1 MB each | 79 ms | 5.7 ms |
| its 99th percentile then | 1,518 ms | 29 ms |
| the server's memory then, at its peak | 3,014 MB | 14 MB |
| Memory kept for each call | 384 bytes | 102 bytes |
| Of 64 calls in flight at `SIGTERM`, answered | 0 | 64 |
| Processor used with no file left to open | 100% of a core | none |

**What did not change.** The bytes of the answers, but for their receipts.
One agent alone with a disk that takes 4 ms: that is still the disk.

**What it is not.** The machine was shared and the rounds spread widely, as
the ranges say; the ratios held in every round, the levels did not. Neighbour
and strangers were played from the same four cores as the server, so part of
what one agent waits for is them. The raw timings are in
[`bench/server-edges.jsonl`](bench/server-edges.jsonl).

## Following money

`laicai trace` says how much of what one account received can have come from
another. No open program we found answers that with a proof, so there is no race
here, only laicai before and after it was made faster.

One day of USDT and USDC on Ethereum (3 June 2025, 463,957 payments among
199,854 accounts), 24 questions drawn by a seed, half of them between two of
the fifty busiest accounts. The day was not looked at while the code was written. Both
builds gave the same bytes.

| | before, median | after, median | times as fast, median | lowest to highest |
|---|---:|---:|---:|---:|
| two busy accounts | 1.49 s | 0.36 s | 3.7 | 1.4 to 8.1 |
| any two | 0.47 s | 0.33 s | 1.4 | 1.4 to 1.8 |

The whole program is timed, and most of what is left is reading the file. On
the day it was tuned on, the slowest question went from 21.3 s to 0.73 s, timed
once.
([`scripts/race/trace.py`](../scripts/race/trace.py),
[rounds](bench/race-trace.jsonl))

**Do groups and go-betweens find launderers? No better than counting.** IBM's
AMLworld, HI-Small, has 422,734 accounts, 6,357 of which launder. The lift is
how much more often an account of the kind launders than any account does.

| | accounts | lift | lift of as many accounts with the most partners |
|---|---:|---:|---:|
| in a group | 99,555 | 1.77 | **2.03** |
| go-between | 6,444 | 2.67 | **4.58** |

Whoever wants a list of suspects should count partners. `laicai groups` is for
seeing how a network hangs together. The payments are invented, and on real
ones it may be otherwise. ([`scripts/race/groups.py`](../scripts/race/groups.py),
[results](bench/groups-laundering.jsonl))

## Pairing a statement with a book

A hundred invented months, 300 lines each, for which the true pairs are known. Dates
are up to four days apart, and a third of the lines have lost the payee's name,
another third part of it. The others take one line after another and give it
the best that is free.

| Lines paired rightly | the same few amounts again and again | amounts that vary |
|---|---:|---:|
| **laicai**, all lines together | **59.2%** | **99.99%** |
| words first, then the nearest day | 27.1% | 96.85% |
| the nearest day first, then words | 14.3% | 96.85% |
| the nearest day | 10.5% | 96.85% |

With amounts that repeat, laicai was ahead of each of them in all hundred months. It
is still wrong about four lines in ten there, since nobody can tell two equal
amounts apart whose names are gone. That is what `sure` is for. With amounts
that vary, all the others miss is payments that went out together. Of the 8,143 lines it
called sure, 8,129 were right; with amounts that vary, all 27,648 were. We made up these months ourselves, and a bank's
statements will differ from them.
([`scripts/race/pairing.py`](../scripts/race/pairing.py),
[results](bench/race-pairing.jsonl))

## What is left after a clearing

The debts between the banks of 211 countries again, [as
above](#two-records-of-real-debts), each with a day of 2026 drawn by a seed,
since the record has none. `--oldest-first` cancelled the same sum, to the
cent, and the debts it cancelled were 168.6 days old on average, by money,
where the plain clearing's were 166.4. That is little: where most debts lie on
one loop only there is hardly a choice. It took 18 ms and the plain one 15.

What was left could be settled in 202 payments instead of 2,359. Fewer than
192 cannot do it, and whether 192 can nobody knows.

If one of the twenty largest debtors then paid nothing, the others lost 0.18
times as much as without the clearing (the middle case; from 0 to 0.94). None
lost more. No country is a party that fails, and nobody's cash is in the record.
([`scripts/race/circle_after.py`](../scripts/race/circle_after.py),
[results](bench/circle-after.jsonl))

## What these numbers are not

- **Two small machines.** A laptop, and for the race a shared virtual
  machine. Nothing here was measured on a server of its own or on a disk
  known to have power-loss protection. The shape should carry over; the
  values will not.
- **One process.** `laicai follow` keeps a checked copy after the fact,
  which costs the server nothing. Nothing here was measured with
  `--replicas`, where an answer also waits for other machines.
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
