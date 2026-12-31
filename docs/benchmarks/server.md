# The server

From question to signed receipt, alone, among many, and beside a crowd.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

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

![Latency of a whole call](../bench/latency.svg)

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

![Where one call's time goes](../bench/call-parts.svg)

Most of a call is not arithmetic on the books. Signing the tree head
costs 11 µs and canonical JSON 8.5 µs. Evaluating the Cedar policy costs
21 µs the first time a session asks a question and 71 ns every time
after, because the decision for a given question is remembered for the
life of the session and of the policy. Checking a capability's signature
costs 31 µs and is paid once per session over stdio, once per request
over HTTP.

## Many agents, one server

![Requests per second over HTTP](../bench/load.svg)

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

## While the disk syncs

Since [0064](../decisions/0064-the-books-go-on-while-the-disk-syncs.md) the books
go on answering during a sync. This is 0.3.0 against that change, both as the
release binary with the example office, archive and journal on disk, asked for
`nav`, on a four-core cloud machine that the clients run on too. Seven rounds of a
second each, in an order drawn at random; medians. The disk syncs in 0.1 ms, and the
slower ones are the same disk with a wait before each sync.

Clients of one agent that ask again once they are answered:

| Sync | Clients | Answers a second | Slowest in a hundred, ms |
|---|---:|---:|---:|
| as it is | 1 | 4,709 → 4,477 | 0.39 → 0.41 |
| | 8 | 9,914 → 9,961 | 1.40 → 1.34 |
| | 64 | 15,623 → 16,756 | 5.60 → 5.42 |
| | 256 | 16,509 → 17,889 | 20.4 → 19.4 |
| 1 ms more | 1 | 736 → 721 | 1.62 → 1.71 |
| | 8 | 4,081 → 4,133 | 3.60 → 3.45 |
| | 64 | 12,377 → 13,221 | 6.69 → 6.44 |
| | 256 | 15,596 → 17,162 | 20.7 → 19.7 |
| 5 ms more | 1 | 181 → 181 | 10.8 → 10.7 |
| | 8 | 1,273 → 1,299 | 11.7 → 11.6 |
| | 64 | 6,876 → 7,046 | 15.4 → 15.3 |
| | 256 | 12,358 → 13,518 | 26.5 → 24.7 |

Several agents, of whom each has its own connections and asks again once it is
answered. Sixteen agents on the slowest disk are the one case that got worse:

| Sync | Agents | Connections | Answers a second | Slowest in a hundred, ms |
|---|---:|---:|---:|---:|
| as it is | 16 | 64 | 11,942 → 14,418 | 7.68 → 7.07 |
| 1 ms more | 8 | 8 | 3,144 → 3,638 | 4.24 → 3.87 |
| | 16 | 64 | 9,339 → 12,782 | 10.4 → 7.27 |
| 5 ms more | 8 | 8 | 942 → 1,261 | 12.6 → 12.0 |
| | 16 | 64 | 6,600 → 5,816 | 15.7 → 18.2 |

With requests that are due at a fixed rate, the table is in the
[decision](../decisions/0064-the-books-go-on-while-the-disk-syncs.md#what-it-bought):
at 9,000 a second a typical answer comes about a fifth sooner, and at 2,000 it
comes 4 to 9% later. The rows: [`bench/threads.jsonl`](../bench/threads.jsonl).

## An office of some size

![One client's calls as the office grows](../bench/scale.svg)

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
