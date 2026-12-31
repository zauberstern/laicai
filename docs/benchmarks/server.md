# The server

From question to signed receipt, alone, among many, and beside a crowd.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## What an agent waits for

![Latency of a whole call](../bench/latency.svg)

A whole call is a line of JSON in and a signed, receipted answer out,
through policy, look-through, minimisation, scrubbing, canonical JSON,
the Merkle log and an Ed25519 signature.

| Tool | median | 99th | 99.9th | worst of 200,000 |
|---|---:|---:|---:|---:|
| `nav` | 56 µs | 105 µs (96 to 106) | 160 µs (154 to 167) | 0.6 ms (0.4 to 0.9) |
| `exposure` | 61 µs | 125 µs (112 to 138) | 197 µs (169 to 203) | 2.2 ms (2.1 to 4.0) |
| `verify_claims` | 55 µs | 92 µs (88 to 152) | 139 µs (133 to 215) | 2.2 ms (1.9 to 2.4) |

The middle of three runs of `cargo run --release -p laicai-sim --example latency -- 200000`
on the code of 0.4.0, with the lowest and the highest beside it, on four shared cores in the cloud, 31
December 2026. The code of 0.3.0 took 51 µs for `nav` on the same machine, in three runs of 50,000 calls each that
took turns with this one, which took 54. On a faster machine of this kind the server took 40 µs on the same day,
without the [secret salts and links](#what-it-costs-that-a-stranger-can-check) that the log has now.

The worst calls are the operating system taking the core away, not
laicai. A long log costs a little: the median of the first 25,000 `nav` calls is 52 µs and that of the
last 25,000, with 175,000 calls in the log before them, 57.

![Where one call's time goes](../bench/call-parts.svg)

Most of a call is not arithmetic on the books. Signing the tree head
costs 19 µs and canonical JSON 9.1 µs. Evaluating the Cedar policy costs
127 µs the first time a session asks a question and 204 ns every time
after, because the decision for a given question is remembered for the
life of the session and of the policy. Checking a capability's signature
costs 75 µs and is paid once per session over stdio, once per request
over HTTP.

## Many agents, one server

![Requests per second over HTTP](../bench/load.svg)

| Agents | In memory | p99 | Synced to disk | p50 | p99 |
|---:|---:|---:|---:|---:|---:|
| 1 | 4,817 /s | 0.46 ms | 1,527 /s | 0.60 ms | 1.39 ms |
| 4 | 7,779 /s | 1.00 ms | 3,873 /s | 0.96 ms | 2.16 ms |
| 16 | 9,554 /s | 2.89 ms | 6,457 /s | 2.39 ms | 4.5 ms |
| 64 | 12,695 /s | 7.6 ms | 9,137 /s | 6.8 ms | 10.9 ms |
| 256 | 11,851 /s | 30.9 ms | 10,579 /s | 22.8 ms | 38.6 ms |

Four shared cores in the cloud, which the agents use too; five seconds for each row, one run, 31 December 2026.

**The disk is a fast one.** It acknowledges a sync in 0.1 ms. On a laptop
whose disk takes three milliseconds to be safe from a power cut, one agent got 329 answers a
second, and that was the disk. laicai does not let an answer leave before
the record of it is down, and no cleverness in the server changes that.

**The flush is shared.** The server answers everything that is waiting,
flushes once, and then releases the replies, so 64 agents or more get within a
seventh of what they would get with no disk at all. Before this was built, the
durable server on that laptop did about 340 requests a second with four agents.

One thread has the books, by design, and the agents sit on the same four cores, so the line
flattens from 64 agents on.

**When nobody waits for anybody.** All of the above has clients that ask again
once they are answered, which hides a pause. On four shared cores, in memory, such
sixteen clients get 7,886 answers a second, half within 1.95 ms and 99 in a hundred
within 3.61. With a call due 2,000 times a second whatever happens, measured
from when it was due, it is 0.76 and 1.49 ms. `laicai load --per-second` does this.
One run each, on a machine shared with strangers.

## 0.4.0 beside 0.3.0

The sections below measure one change at a time, each against the server just before it. An
update gets all of them at once, and they pull both ways: the books go on while the disk
syncs, and there is more in the log. So the two releases were raced as well, on
2026-12-31: the release binaries of 0.3.0 and of commit `759c24f`, with the example office, the archive and
the journal on disk, asked for `nav`, on a four-core cloud machine that
the clients run on too. Five rounds of a second each (eleven where it says so), in an order drawn at random. Answers a second, medians, and the median
of the rounds' ratios with the lowest and the highest
([rows](../bench/release-0.4.0.jsonl)).

| Who asks | Sync | 0.3.0 | 0.4.0 | |
|---|---|---:|---:|---|
| One client | as it is | 2,956 | 2,859 | 0.96 (0.87 to 1.08) |
| 8 clients of one agent | as it is | 7,315 | 7,027 | 0.97 (0.91 to 1.00) |
| 64 clients, eleven rounds | as it is | 10,620 | 11,527 | 1.09 (1.01 to 1.18) |
| 256 clients, eleven rounds | as it is | 12,901 | 16,934 | 1.08 (0.87 to 1.46) |
| **16 agents, 4 clients each** | as it is | 8,529 | 13,333 | **1.55** (1.42 to 1.59) |
| | 1 ms more | 7,511 | 9,351 | 1.24 (1.21 to 1.30) |
| | 5 ms more | 5,548 | 5,734 | 1.02 (0.98 to 1.05) |
| One client, two replicas | as it is | 959 | 1,083 | 1.17 (1.05 to 1.23) |
| | 5 ms more | 41 | 76 | **1.88** (1.83 to 1.90) |
| 64 clients, two replicas | as it is | 9,237 | 11,039 | 1.19 (1.10 to 1.23) |
| | 5 ms more | 2,062 | 3,449 | 1.66 (1.57 to 1.71) |

The rounds with 256 clients spread too far to say how much was won. A first run of five had 0.84 (0.77 to 1.07).

**A quiet server answers a little later.** One client that asks, reads and asks again
over one connection waited 0.53 ms for `nav` where it had waited 0.43 (thirteen rounds of 600 calls,
0.46 to 0.69 and 0.35 to 0.53). With a call due a hundred times a second it was 1.42 and 1.24 ms, and
with a thousand 0.78 and 0.81. A second thread has to wake up for the disk, and nobody is there to share it with.

## A crowd at the door

The table of many agents above has every client on its best behaviour. This
one is before and after
[0058](../decisions/0058-nobody-at-the-door-keeps-the-others-out.md), which is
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
[`bench/server-edges.jsonl`](../bench/server-edges.jsonl).

## What it costs that a stranger can check

Since [0075](../decisions/0075-bookings-are-tried-on-a-copy.md) and
[0076](../decisions/0076-an-entry-names-what-came-before.md) each entry of the log has
a secret salt and names what came before it, and an agent can try a booking. Raced on 2026-12-31:
main at `b1c04ba` against `2d5d8ac`, the binaries of both, with the archive and the
journal on disk, asked for `nav`, on a four-core cloud machine that the
clients run on too. Seven rounds of three seconds, in an order drawn at random. Medians, with the
lowest and the highest round.

The rules were [written down first](../bench/campaign/STRANGER.md), and so was what I
expected: 0 to 5% fewer answers. With one connection it is more than that.

| Answers a second | Before | After | |
|---|---:|---:|---:|
| The example office, 1 connection | 4,565 (3,932 to 4,887) | 4,241 (4,047 to 4,646) | -7% |
| 8 connections | 8,233 (7,764 to 8,352) | 7,801 (7,564 to 8,073) | -5% |
| 64 connections | 12,666 (12,329 to 13,154) | 12,078 (11,738 to 12,630) | -5% |
| 256 connections | 13,651 (12,470 to 14,267) | 13,053 (11,489 to 13,934) | -4% |
| A thousand real funds, 1 connection | 2,601 (2,352 to 2,743) | 2,462 (2,320 to 2,655) | -5% |
| 8 connections | 4,177 (3,891 to 4,219) | 4,034 (3,912 to 4,181) | -3% |
| 64 connections | 5,832 (5,648 to 5,938) | 5,599 (5,242 to 5,804) | -4% |

The funds are out of the SEC's Form N-PORT for the second quarter of 2025: every
fund a client, 270,696 holdings of 15,837 securities. The cash and the cost are invented.

- **The log** grows by 101 bytes more for each answer: 746 where it was 645, or 16%, on
  64 connections. For the first fund, whose answers are longer, it is 4%.
- **Opening** the thousand funds takes 1.2 s as before, and 1.5 s with ten thousand answers in the log,
  as before. The small office with as many opens in 74 ms where it took 62.
- **Trying a booking** with `what_if` takes as long as `nav`: 337 and 332 µs over one
  connection, and 478 for proposing it (fourteen rounds). In the office of a thousand funds 480, 494
  and 433 (seven). Rounds differ by more than these do.
- **The market** has its arithmetic in functions of their own now, so that it can be proved. The
  busiest market of three days of [Hyperliquid's fills](market-earlier.md#hyperliquids-fills), 24,000 to 25,000 orders a
  day, thirteen rounds: 173, 165 and 157 ms before and 171, 170 and 163
  after. The rounds overlap, and the answers are the same.

**A history** of all answers to one question, among ten times as many others, five
rounds:

| Answers | Log | Writing it | Checking it | File | Hashes |
|---:|---:|---:|---:|---:|---:|
| 100 | 1.2 MB | 25 ms | 4 ms | 0.11 MB | 438 |
| 1,000 | 11.2 MB | 164 ms | 30 ms | 1.11 MB | 4,190 |
| 10,000 | 115.1 MB | 2,172 ms | 297 ms | 11.12 MB | 42,867 |

Checking grows with the answers alone. Writing reads the whole log, and that is most of
its time.

**A whole call without the network**, the measurement [this page begins
with](#what-an-agent-waits-for), 200,000 calls, five rounds. This machine is
faster than the ones there, so read across and not down:

| Median | Before | After |
|---|---:|---:|
| `nav` | 48 µs (46 to 51) | 51 µs (48 to 53) |
| `exposure` | 52 µs (49 to 55) | 54 µs (52 to 57) |
| `verify_claims` | 42 µs (41 to 44) | 44 µs (42 to 45) |

`scripts/stranger_race.py` runs all but the calls without the network. The rows: [`bench/stranger.jsonl`](../bench/stranger.jsonl).

## While the disk syncs

Since [0065](../decisions/0065-the-books-go-on-while-the-disk-syncs.md) the books
go on answering during a sync, and since
[0072](../decisions/0072-the-freshness-map-is-hashed-once-for-each-head.md) there is less to
hash for each signature. This is the server without either (`4049601`) and with both (`e6b6dff`): the
release binary with the example office, archive and journal on disk, asked for
`nav`, on a four-core cloud machine that the clients run on too. Seven rounds of a
second each, in an order drawn at random; medians. The disk syncs in 0.1 ms, and the
slower ones are the same disk with a wait before each sync
([`scripts/threads/race.py`](../../scripts/threads/race.py),
[rows](../bench/campaign/threads-server.jsonl)).

Clients of one agent that ask again once they are answered:

| Sync | Clients | Answers a second | Typical answer, ms | Slowest in a hundred, ms |
|---|---:|---:|---:|---:|
| as it is | 1 | 3,515 → 3,446 | 0.26 → 0.26 | 0.69 → 0.84 |
| | 8 | 8,212 → 8,285 | 0.94 → 0.92 | 1.86 → 1.88 |
| | 64 | 14,376 → 16,419 | 4.40 → 3.81 | 6.49 → 6.11 |
| | 256 | 16,280 → 18,819 | 16.0 → 13.5 | 25.8 → 21.6 |
| 1 ms more | 1 | 579 → 566 | 1.67 → 1.72 | 3.42 → 3.50 |
| | 8 | 3,299 → 3,255 | 2.29 → 2.34 | 4.50 → 5.09 |
| | 64 | 10,566 → 11,761 | 5.94 → 5.28 | 8.99 → 8.40 |
| | 256 | 14,364 → 16,186 | 17.8 → 15.7 | 26.7 → 25.0 |
| 5 ms more | 1 | 168 → 168 | 5.79 → 5.81 | 11.1 → 11.1 |
| | 8 | 1,170 → 1,218 | 6.33 → 6.39 | 13.1 → 12.1 |
| | 64 | 6,223 → 6,573 | 10.1 → 9.51 | 18.8 → 17.6 |
| | 256 | 11,423 → 12,465 | 22.6 → 20.6 | 35.5 → 34.2 |

Several agents, of whom each has its own connections and asks again once it is
answered:

| Sync | Agents | Connections | Answers a second | Slowest in a hundred, ms |
|---|---:|---:|---:|---:|
| as it is | 8 | 8 | 8,290 → 8,239 | 1.97 → 2.06 |
| | 16 | 64 | 11,403 → 16,370 | 9.53 → 7.30 |
| 1 ms more | 8 | 8 | 3,385 → 3,609 | 4.52 → 3.76 |
| | 16 | 64 | 9,709 → 11,873 | 13.0 → 10.5 |
| 5 ms more | 8 | 8 | 1,194 → 1,252 | 13.0 → 12.0 |
| | 16 | 64 | 6,421 → 6,745 | 24.8 → 18.2 |

Requests that are due at a fixed rate from 256 connections, timed from when each was due:

| Sync | Due a second | Typical answer, ms | Slowest in a hundred, ms |
|---|---:|---:|---:|
| as it is | 2,000 | 0.69 → 0.72 | 2.14 → 2.35 |
| | 6,000 | 1.47 → 1.01 | 9.05 → 6.93 |
| | 9,000 | 1.82 → 2.29 | 12.2 → 8.23 |
| 1 ms more | 2,000 | 2.96 → 3.14 | 5.44 → 5.53 |
| | 6,000 | 4.26 → 3.53 | 14.6 → 10.2 |
| | 9,000 | 6.26 → 4.95 | 15.7 → 11.6 |
| 5 ms more | 2,000 | 10.1 → 10.6 | 17.2 → 18.2 |
| | 6,000 | 13.3 → 11.9 | 24.5 → 23.5 |
| | 9,000 | 17.6 → 12.6 | 34.2 → 24.0 |

**What it costs.** One client alone gets about as much as before, or a few percent less. It
has nobody to share a flush with, and a second thread to wait for. At a light load a typical answer
comes up to 6% later. At 9,000 a second on the disk as it is, the typical answer came 26% later and
the slowest in a hundred a third sooner. An [earlier race](../decisions/0065-the-books-go-on-while-the-disk-syncs.md) had
that typical answer 28% sooner, so it is not settled.

We ran this twice. The first time the rate also counted the seconds that some
connections took to be made, for both builds, and at times said half of what was
answered. That run is not shown.

## With other machines

With `--replicas` nobody is answered before most of the machines have the record.
The server used to wait for its own disk and then for theirs. Now a flush is sent
at once, and all the disks work at the same time
([0071](../decisions/0071-a-flush-goes-out-before-this-disk-has-it.md)). The same two builds
in the same race, with two replicas that run on the same four cores and disk:

| Sync | Clients | Answers a second | Typical answer, ms | Slowest in a hundred, ms |
|---|---:|---:|---:|---:|
| as it is | 1 | 1,270 → 1,665 | 0.71 → 0.56 | 1.69 → 1.21 |
| | 8 | 4,791 → 6,133 | 1.57 → 1.22 | 3.21 → 2.61 |
| | 64 | 11,065 → 12,492 | 5.55 → 4.82 | 9.00 → 11.9 |
| | 256 | 12,998 → 15,783 | 19.8 → 16.2 | 33.6 → 25.4 |
| 1 ms more | 1 | 173 → 296 | 5.63 → 3.27 | 8.41 → 5.68 |
| | 8 | 1,128 → 2,014 | 6.61 → 3.84 | 13.5 → 5.82 |
| | 64 | 5,862 → 8,822 | 10.6 → 7.09 | 25.6 → 11.7 |
| | 256 | 11,302 → 15,874 | 22.6 → 16.8 | 37.2 → 26.4 |
| 5 ms more | 1 | 42 → 80 | 22.2 → 11.5 | 92.7 → 82.0 |
| | 8 | 312 → 616 | 23.0 → 12.1 | 93.8 → 82.7 |
| | 64 | 2,122 → 3,727 | 27.4 → 15.7 | 119.3 → 95.0 |
| | 256 | 7,688 → 12,399 | 32.2 → 19.9 | 113.3 → 82.3 |

On a disk that takes its time, one client now waits half as long. On this
machine, with one very fast disk for all three, there are 13 to 31% more answers. With
64 clients the slowest in a hundred waited longer there, 11.9 ms and not 9.0.
There is no network in this. Between real machines each flush also takes the way there and
back, as it did before.

## An office of some size

![One client's calls as the office grows](../bench/scale.svg)

The demo office has three clients, which is no test of anything. So
`scripts/corpus.py` writes synthetic offices of any size from a seed,
and the same client is asked the same questions in three of them.

| Clients | Accounts | Office file | Opened in | `nav` | `exposure` | `transactions` |
|---:|---:|---:|---:|---:|---:|---:|
| 250 | 36,216 | 3.0 MB | 0.2 s | 422 µs | 396 µs | 277 µs |
| 1,000 | 145,201 | 4.9 MB | 0.4 s | 402 µs | 474 µs | 302 µs |
| 4,000 | 581,834 | 12.7 MB | 1.8 s | 448 µs | 497 µs | 309 µs |

Medians over HTTP with one agent, 31 December 2026. This client holds about thirty
positions, several of them funds of funds, over 4,250 instruments, so
the answers are four times the size of the demo's. What matters is that sixteen times the
office is the same call: another run gave 449, 441 and 436 µs for `nav`.

One agent alone pays for what many gain. With 1,000 clients in the office 0.3.0 took 345 µs for
`nav` on this machine and 0.4.0 took 450 (medians of five rounds in turn). A second thread now signs
and sends the answers, and waking it takes a tenth of a millisecond here.
The same machine was twice as fast at other hours, so compare columns, not days.

They were not flat the first time. See [what benchmarking
found](#what-benchmarking-found-that-was-not-a-number).

## Five costs that grew with the office

Everything above times the core. This times what stands around it, before
and after [0057](../decisions/0057-the-edges-are-made-as-fast-as-the-core.md),
whose predictions were written before the results.

**The data.** The SEC's Form N-PORT for the second quarter of 2025, every
fund a client: once all of it that has a CUSIP and counts in shares (4,000
funds, 45,466 securities, 546,744 holdings), once 1,000 funds (11,348
securities, 133,093 holdings). The prices that arrive while the server runs
are those of the third quarter. The orders are
Hyperliquid's fills turned into orders, from [four days](market-earlier.md#hyperliquids-fills)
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
[`bench/office-edges.jsonl`](../bench/office-edges.jsonl).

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
