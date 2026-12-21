# Benchmarks

Numbers without a method are rumours, so the method comes first, and the
numbers that flatter least come before the ones that flatter most.

**Machine.** One laptop: Apple M2, four fast cores and four slow ones,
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

Everything further down this page is laicai timed against a stopwatch.
This section is laicai timed against DuckDB, SQLite and PostgreSQL, on
data none of us made up. `scripts/real/bench.sh` downloads it, runs all
of it in about an hour and rewrites [`bench/real.json`](bench/real.json).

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

![Durable transfers a second](bench/real-ledger.svg)

**The ledger.** PaySim, a public set of 6,362,604 mobile-money transfers
between 9,073,900 accounts. Each ledger takes them 8,190 at a time and
may not acknowledge a batch until it would survive the power going out.
A transfer is a row that can be found again and two balances moved.
laicai posts 143,000 a second, PostgreSQL 51,000 and SQLite 18,000, and
nine thousand balances sampled afterwards are the same in all three.

laicai was the least steady of the three. Its five rounds ran from 31 to
50 seconds on a machine that was also being used, which is why the
interval on its lead over PostgreSQL is as wide as 2.4 to 4.0. Its
slowest batch in a hundred took 284 ms against PostgreSQL's 295 ms, and
that is a tie (p = 0.42).

| | laicai | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|
| One client, median | 282 µs | 4.87 ms · ×17.30 (16.86 to 17.58) | 2.30 ms · ×8.17 (8.06 to 8.22) | 9.40 ms · ×33.40 (32.43 to 34.03) |
| One client, 99th percentile | 1.05 ms | 7.17 ms · ×6.86 (5.72 to 8.69) | 8.76 ms · ×8.37 (8.26 to 8.59) | 36.1 ms · ×34.51 (33.66 to 35.80) |
| Flatten the quarter | 1.30 s | 802 ms · ×0.62 (0.60 to 0.72) | 9.83 s · ×7.55 (7.30 to 7.65) | 14.8 s · ×11.34 (11.03 to 11.57) |
| Post 6.36 M transfers | 142,797 /s |  | 18,114 /s · ×7.88 (5.83 to 11.34) | 51,294 /s · ×2.78 (2.40 to 4.00) |
| Slowest batch in a hundred | 284 ms |  | 2.25 s · ×7.94 (6.28 to 17.43) | 295 ms · ×1.04 (0.85 to 2.61) |

Medians over the measured rounds, ten for look-through and five for the
ledger. A ratio is the other engine's time over laicai's, with the 95%
interval of that ratio from ten thousand bootstrap resamples of the
rounds. Apart from the tie just named, every comparison separates
completely: no round of one engine overlaps any round of the other,
which for ten rounds a side is p = 0.00001 on a Mann-Whitney test and
for five is p = 0.008.

**Kept fair.** Every engine reads the same integers: weights are parts
per billion before any of them opens a file. Each database gets the
query a careful engineer would write, a recursive common table
expression into an indexed table and then a prepared statement per
client; DuckDB runs on every core and PostgreSQL has two gigabytes of
shared buffers. Rounds are interleaved, engine after engine, so that
whatever else the machine was doing fell on all of them, and the first
round is thrown away. Durable means `F_FULLFSYNC` before a batch is
acknowledged, for all three ledgers. The answers are compared, and a
fast wrong one would have been thrown out.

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

The batch size is TigerBeetle's, so the numbers are comparable in kind.
They are not comparable in value: TigerBeetle replicates across machines
and these are one thread on one laptop. Ten thousand accounts, every
transfer checked against the balance rules.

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

- **One machine, and a laptop.** Nothing here was measured on a server,
  on Linux, or on a disk with power-loss protection. The shape should
  carry over; the values will not.
- **One process.** `laicai follow` keeps a checked copy after the fact,
  which costs the server nothing; there is no synchronous replication,
  so there is none of its cost in these figures.
- **Synthetic offices.** No real custodian's data was used. The fund
  filings and the payments in the first section are real; the latency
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
