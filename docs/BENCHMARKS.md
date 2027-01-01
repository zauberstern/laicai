# Benchmarks

One small program, nine races. Each part of laicai that has a rival met the best open
engine we could find in its field, on real data where there was any. It was ahead in
eight and level in the ninth.

This page is the scoreboard. Every row links to how it was done, how sure we are, and
the rounds laicai lost. If you would rather have [the
stories](https://zauberstern.github.io/laicai/stories.html), they are more fun.

![Times as fast as the best open engine in each of nine fields](bench/glance.svg)

| What was asked | Beside | laicai is | Where it loses |
|---|---|---|---|
| [Post real payments, each batch on the disk](benchmarks/ledger.md) | TigerBeetle, PostgreSQL, SQLite | 4.8 times as fast as the next of the servers, and 6.6 with twenty million payments. TigerBeetle ran as a single copy | SQLite reads a few balances sooner after a crash |
| [Match orders](benchmarks/market.md) | CppTrader and six more order books | 1.6 times as fast as the next, ahead on 75 of 75 sessions | [the public matching benchmark](benchmarks/market.md#the-public-benchmark-where-laicai-comes-last): last of four |
| [Match orders and settle every trade](benchmarks/market.md) | `exchange-core` 0.6.0 | level overall with its experimental pipeline (1.1 times) | Kalshi's order books: 0.7 times; [futures: 0.7](benchmarks/market.md#futures-raced-again) |
| [See through a client's funds](benchmarks/funds.md) | SQLite, DuckDB, PostgreSQL | 5.3 times as fast as the next | |
| [See through every fund at once](benchmarks/funds.md#funds-that-hold-each-other) | SciPy, DuckDB | 1.4 times as fast as the next | on one core SciPy is 6% sooner |
| [Cancel debts around loops](benchmarks/clearing.md) | OR-tools, LEMON | 2.2 to 9.0 times as fast as the next | small graphs already cut to their loops |
| [Settle payments that wait for each other](benchmarks/clearing.md#the-payment-day-raced) | tidelock, unjam, gridlock | 2.9 times as fast as the next, for 400 accounts | houses of ten accounts, and one question at a time (to unjam) |
| [Find loops and spreads in payments](benchmarks/payments.md) | IBM's Snap ML | 18 times as fast | |
| [Train a trading agent, without a GPU](benchmarks/gym.md) | JaxMARL-HFT | 20.7 times as fast | in the newest week its agents are [no better than a plain schedule](benchmarks/gym.md#ten-ideas-from-the-literature) |

Three things were measured without a rival:

- [The server](benchmarks/server.md): 56 µs from question to signed receipt at
  the median, and 16,934 answers a second for 256 connections in version 0.4.0, on four shared cores.
- [Following money and pairing statements](benchmarks/payments.md#following-money).
- [Trading, replayed](benchmarks/strategies.md): a slow market that closed, fair
  prices, and one strategy that held. No order was sent.

[Earlier races of the market](benchmarks/market-earlier.md) are kept, with what
was learned from them.

## How it was measured

**Machine.** Every engine in a race runs on the same machine, mostly four
shared cores in the cloud; each race names its own. So do the figures without a
rival, since 31 December 2026. A few older ones are from a laptop, and say so: Apple M2,
16 GiB, macOS 27.2. `rustc 1.100.1`, release profile, thin
LTO, one codegen unit, overflow checks left on in laicai's own code.

**Method.** Small parts are timed with Criterion, one second to warm up and
three to measure, and the median is given; a load test runs five seconds a
point. In a race, rounds are interleaved, engine after engine, and the first is
thrown away. Every engine is held to the same answers wherever a question has
one. Ratios have 95% bootstrap intervals, and p values are corrected for how
many were asked. Latency is read off the sorted list of every call, not an
average. Durable means `F_FULLFSYNC` on macOS and `fdatasync` on Linux before
anything is acknowledged.

**Reproduce.** Each race names its script. `scripts/bench.sh` runs what needs no
rival in about a quarter of an hour, and rewrites
[`bench/results.json`](bench/results.json) and the charts drawn from it. If a
sentence disagrees with a chart, the sentence is wrong.

## What these numbers are not

- **Small machines.** Shared virtual ones with four cores, and once a laptop. Nothing here was measured on a server of its own or on a disk
  known to have power-loss protection. The shape should carry over; the
  values will not.
- **One process.** `laicai follow` keeps a checked copy after the fact,
  which costs the server nothing. With `--replicas` an answer also waits for
  other machines. That was only measured with all of them on
  [one machine](benchmarks/server.md#with-other-machines), so without a network.
- **Synthetic offices.** No real custodian's data was used. The fund
  filings are real, and so are the payments in one of
  the two races, but those are payments between wallets and not a
  custodian's bookings. The latency and load figures use the small demo
  office, and the size sweep uses
  generated ones, which are tidier than real books.
- **Loopback.** The load test has no network in it.
