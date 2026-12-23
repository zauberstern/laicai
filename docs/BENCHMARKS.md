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
and the two charts here.

**This replaces an unfair comparison.** An earlier version of this page
said laicai posted transfers 2.8 times as fast as PostgreSQL and 7.9
times as fast as SQLite. The two databases were driven from Python and
laicai from Rust, and TigerBeetle was not there. Those figures are
withdrawn. Every engine is now driven by one Rust program through its
native client.

![Transfers a second, each batch on the disk](bench/race-post.svg)

| | laicai | TigerBeetle | TigerBeetle, 4 clients | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| A million accounts, full batches | 587,322 /s | 241,568 /s · ×2.43 (2.08 to 2.91) | 235,139 /s · ×2.5 (2.14 to 2.8) | 187,872 /s · ×3.13 (2.65 to 3.61) | 105,176 /s · ×5.58 (4.78 to 6.26) |
| Ten thousand accounts, full batches | 1,454,524 /s | 908,961 /s · ×1.6 (1.37 to 1.69) | 894,828 /s · ×1.63 (1.35 to 1.69) | 1,396,814 /s · ×1.04 (0.95 to 1.06), tie | 332,511 /s · ×4.37 (3.98 to 4.44) |
| Batches of a hundred | 631,189 /s | 179,975 /s · ×3.51 (3.17 to 4.24) | 205,314 /s · ×3.07 (2.78 to 3.72) | 335,251 /s · ×1.88 (1.6 to 2.41) | 122,100 /s · ×5.17 (4.67 to 5.56) |
| One transfer at a time | 14,000 /s | 4,149 /s · ×3.37 (3.18 to 3.62) | 4,400 /s · ×3.18 (3 to 3.58) | 13,524 /s · ×1.04 (1 to 1.1), tie | 6,211 /s · ×2.25 (2.11 to 2.35) |
| Slowest full batch in a hundred, a million accounts | 60 ms | 50 ms · ×0.83 (0.76 to 0.97) | 182 ms · ×3.02 (2.74 to 3.42) | 57 ms · ×0.94 (0.8 to 1.07), tie | 140 ms · ×2.33 (2.11 to 2.64) |
| The same, ten thousand accounts | 48 ms | 18 ms · ×0.38 (0.35 to 0.4) | 68 ms · ×1.41 (1.23 to 1.51) | 8.7 ms · ×0.18 (0.17 to 0.19) | 33 ms · ×0.7 (0.64 to 0.81) |
| Killed, and answering again | 3.7 s | 12 s · ×3.1 (2.78 to 3.45) | 15 s · ×4.12 (3.2 to 5.35) | 4.7 ms · ×0.0013 (0.001 to 0.0014) | 6.3 s · ×1.69 (1.52 to 1.9) |
| On the disk after two million transfers | 258 MB | 3,486 MB | 3,562 MB | 84 MB | 1,189 MB |

Medians of five rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. "Tie" means the rounds overlap too much to tell them
apart (p > 0.05). Batch times with four clients include waiting behind
the other three.

**Read this before the ratios.** They do not say laicai is a better
database than TigerBeetle, because the two are not doing the same work.

- laicai is a library in the client's own process. TigerBeetle and
  PostgreSQL are servers, so each batch crosses a socket.
- TigerBeetle writes a replicated log and then its storage, with indexes,
  on pages it can evict. Run as one replica, it pays for that design and
  gets none of the replication. laicai writes one journal and keeps
  everything else in memory, so its book must fit there.
- The SQLite and PostgreSQL ledgers do less per transfer. They write each
  account once per batch, with its changes added up, keep 64-bit amounts
  and check no limits. laicai and TigerBeetle check every transfer in
  turn. That is why SQLite does so well on a book of few accounts.
- TigerBeetle is built for servers with fast disks and more cores than
  this machine's four, which it shares here with the client.

**Where laicai loses.**

- *Restart.* SQLite answers in 4.7 ms, laicai in 3.7 s. laicai
  replays its whole history, so its figure grows with every transfer ever
  posted. SQLite only recovers the end of its write-ahead log.
- *Pauses.* With ten thousand accounts, laicai's slowest batch in a
  hundred takes 48 ms, against 8.7 ms for SQLite, 18 ms for TigerBeetle and
  33 ms for PostgreSQL. The slow batches are the ones in which the
  table of transfers doubles: they fall at 458,752, 917,504 and 1,835,008
  transfers in every round. The last of those took about 200 ms, and the
  next will take about twice that.
- *No lead on a hot book.* With ten thousand accounts SQLite
  posts full batches as fast as laicai, and single transfers too.

Restart and pauses have one cause: settled history lives in memory. The
race was run that way. `serve --history` keeps it on disk instead, which
is [measured below](#ten-times-the-history).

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
67 µs, so the disk, or the host in front of it, acknowledges far
sooner than the laptop's in the rest of this page. On a slower disk the
flush takes a larger share and single transfers draw together. SIGKILL
tests a crash of the program and not a power cut. The transfers are
invented, from a fixed seed. `run.py --file` posts a file instead, and
`scripts/race/paysim.sql` prepares the public PaySim set for it. Versions:
TigerBeetle 0.18.2, SQLite 3.55.0, PostgreSQL 16.16.

## Ten times the history

`scripts/race/growth.py` posts two million transfers between a million
accounts and then twenty million, once with everything in memory and once
with settled history on disk ([decision
0017](decisions/0017-settled-history-lives-on-disk.md)). It rewrites
[`bench/growth.json`](bench/growth.json).

| | In memory, 2 M | 20 M | On disk, 2 M | 20 M |
|---|---:|---:|---:|---:|
| Killed, and answering again | 3.7 s | 34 s | 0.78 s | 0.80 s |
| Slowest batch | 180 ms | 1,470 ms | 30 ms | 64 ms |
| Slowest batch in a hundred | 60 ms | 21 ms | 29 ms | 32 ms |
| Memory | 1.1 GB | 7.6 GB | 0.45 GB | 0.48 GB |
| Transfers a second | 585,000 | 570,000 | 542,000 | 522,000 |
| On the disk, journal included | 0.26 GB | 2.3 GB | 1.4 GB | 9.8 GB |

Medians of three rounds, on the machine of the race. With history on disk,
restart and memory no longer follow it. The slowest batch still does a
little: it doubled, where the decision allowed half as much again. The
price is four times the disk space at twenty million transfers, because
each is kept in the journal, by identifier and under both of its accounts,
and about 8% of the speed.

This is the book alone. A server also audits its signed log at a restart,
all of it, and that still grows with every answer given.

## What an agent waits for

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
  filings in the first section are real; the transfers in the race are
  not; the latency
  and load figures use the small demo office, and the size sweep uses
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
