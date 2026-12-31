# The market

An order book, and a market that settles in the ledger, on orders of real
venues.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## Futures, raced again

When `exchange-core` 0.6.0 came out, it settled futures 1.8 times as fast as laicai.
Since then laicai [matches on one thread and books on another](../decisions/0062-the-matcher-runs-ahead-of-the-ledger.md),
and the ledger waits less for memory. The ten sessions of futures, 44.1 million
orders, have now been raced three times. laicai's speed as a multiple of
`exchange-core`'s, with a 95% interval:

| `exchange-core` 0.6.0 | before | first try after, another machine | **31 December 2026** | won | with 65,536 orders in hand |
|---|---:|---:|---:|---:|---:|
| new pipeline, for latency | 0.56 | 0.90 | **0.72** (0.67 to 0.79) | 0 of 10 | 0.85 (0.76 to 1.00) |
| new pipeline, default | 0.61 | 1.25 | **0.92** (0.84 to 1.01) | 4 of 10 | 1.08 (0.93 to 1.30) |
| for latency | 1.17 | 1.70 | 1.74 (1.59 to 1.92) | 10 of 10 | 2.05 (1.78 to 2.43) |
| as it comes | 0.89 | 1.36 | 1.26 (1.16 to 1.38) | 10 of 10 | 1.48 (1.29 to 1.78) |

**laicai still loses on futures: its rival's fastest set-up is 1.4 times as fast.** The race
in the middle said 1.1, on a day when `exchange-core` ran 13% to 59% slower than
before. We go by the last, which had all 75 sessions in it.

What we changed is worth more than the two columns show. Our old code, on this
same machine on the same day, took 1.58 times as long as the new on futures (1.46 to
1.69), and won none of the ten.

We chose what to improve by looking at three of these ten sessions. The rows of
the race in the middle: [`bench/race-market-futures.jsonl`](../bench/race-market-futures.jsonl).

## The public benchmark, where laicai comes last

The paper [The World's Fastest Matching Engine](https://arxiv.org/abs/2606.01183)
keeps its engine to itself and publishes the test: five made-up scenarios of one
instrument, a C interface for whoever wants to enter, and a hash of the right
answers. We gave it laicai's order book, unchanged. No money moves in this one.

**The answers are right:** every scenario's hash, the 192 looks into the book
that its audit takes on the way, and 125 more runs on 25 other seeds.

**The speed is the last of four.** Ten rounds in turn on two cores of a rented
Xeon at 2.3 GHz, each engine built for that processor; millions of messages a second,
the middle of ten. The benchmark ranks by the slowest scenario:

| | static | normal | swing 25 | swing 40 | flash crash | slowest |
|---|---:|---:|---:|---:|---:|---:|
| lcv3 (C++) | 11.99 | 9.39 | 9.18 | 9.01 | 9.66 | **9.01** |
| llc993 (Rust) | 8.62 | 7.37 | 7.28 | 7.46 | 7.67 | **7.28** |
| CppTrader (C++) | 6.90 | 6.59 | 6.51 | 6.78 | 7.06 | **6.51** |
| laicai | 7.96 | 6.74 | 7.02 | 6.48 | 6.95 | **6.48** |

CppTrader and laicai are level.

**A faster queue helps us, and everybody else.** A good part of each message's
time, two fifths or more, is not the book's at all. It goes into the benchmark's own queue, through which an engine hands
its answers over, and an engine may bring its own. We wrote one, in which the two
threads never write to the same counter, and put it under all four. Three
rounds on another day and a slower machine, at 2.1 GHz; the slowest scenario, in
millions a second:

| | the benchmark's queue | ours |
|---|---:|---:|
| lcv3 (C++) | 5.47 | **9.68** |
| llc993 (Rust) | 4.65 | **8.63** |
| CppTrader (C++) | 4.50 | **7.45** |
| laicai | 4.03 | **6.82** |

Every one of them is 1.7 to 1.9 times as fast with it, and laicai is still last. So the
queue was never why. Whoever enters this benchmark is welcome to
[take it](../../scripts/race-market/challenge/queue/src/lib.rs).

Below, laicai is 1.6 times as fast as CppTrader on real orders, and here level
with it. The orders here are made up and the answers go out one at a time; which of
the two makes the difference we have not found out, so both results stand.

Four changes were tried to do better: orders found by a table instead of a hash map,
prices in blocks of 32, a wider field for the side, and reading a cancelled
order later. The best was worth 0.4% on a real day of futures where a change has
to be worth 1% to stay, so none did.

The runs are in [`bench/race-market-challenge.jsonl`](../bench/race-market-challenge.jsonl)
and, with our queue, [`race-market-challenge-queue.jsonl`](../bench/race-market-challenge-queue.jsonl),
the entry in [`scripts/race-market/challenge`](../../scripts/race-market/README.md#the-public-benchmark).

A third thread for one instrument won 1.16 and 1.26 times in a trial that had
every advantage, and [was not built](../decisions/0067-an-instrument-has-two-threads-at-the-most.md).

## Seventy-five sessions nobody had raced

![The order book against the fastest of seven others, and the settled market against exchange-core 0.6.0](../bench/race-market-fresh.svg)

[The race on six records](#a-market-on-six-records-of-real-trading) had two weak spots. Its order books were measured against two Rust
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

They were raced on 30 December 2026, and again on the 31st with the code of
commit b29b59b, after laicai had learned a few things. The second time, on a
slower machine of the same kind (2.1 GHz, before 2.3), gives the figures below.

**Matching alone.** The tables give laicai's lead: how many times as long the other
engine took.

| | all together | 95% interval | sessions laicai won | closest session | the first time |
|---|---:|---:|---:|---:|---:|
| CppTrader (C++), tuned for this machine | **1.58** | 1.50 to 1.65 | 75 of 75 | 1.12 | 1.60 |
| CppTrader, as its makers build it | 1.79 | 1.72 to 1.86 | 75 of 75 | 1.29 | 1.80 |
| Liquibook (C++) | 2.55 | 2.32 to 2.77 | 75 of 75 | 1.91 | 2.63 |
| matchcore (Rust) | 2.78 | 2.48 to 3.17 | 75 of 75 | 1.65 | 2.77 |
| CoralME (Java) | 4.53 | 3.92 to 5.36 | 75 of 75 | 2.40 | 4.35 |
| orderbook (Go) | not raced again | | | | 25.9 |
| orderbook-rs (Rust) | not raced again | | | | 36.3 |
| lobster (Rust) | not raced again | | | | 83.6 |

laicai did 27.4 million orders a second over all of them (24.0 the first time), on one core and as it
is released, for any x86-64. CppTrader got the instructions of this very processor
and link-time optimisation. After Holm's correction p is below 10⁻¹² for each. The
last three were so far behind the first time,
by 26 to 84 times, that we did not race them again.

**Matching, and settling every trade.** laicai has four threads and 16,384 orders in
hand, as in the race on six records.

| | asks | exchange-core 0.6.0, new pipeline, for latency | new pipeline, default | as it comes | for latency |
|---|---:|---:|---:|---:|---:|
| CME futures | 44.1M | **0.72** | **0.92** | 1.26 | 1.74 |
| Kalshi, whole order books | 53.9M | **0.72** | 1.08 | 1.34 | 1.98 |
| Hyperliquid, perpetuals | 28.4M | **0.72** | **0.98** | 1.58 | 1.99 |
| Hyperliquid, stocks and commodities | 23.1M | 1.15 | 1.60 | 2.32 | 2.91 |
| Hyperliquid, spot | 2.6M | 5.62 | 3.32 | 7.90 | 6.98 |
| Hyperliquid, outcomes | 15.4M | 3.59 | 2.86 | 5.67 | 6.16 |
| Polymarket | 61.5M | 1.44 | 1.97 | 2.22 | 2.50 |
| **All together** | 228.9M | **1.08** (0.93 to 1.28) | 1.39 (1.20 to 1.62) | 1.86 (1.63 to 2.16) | 2.32 (2.12 to 2.59) |
| Sessions laicai won | | 53 of 75 | 63 of 75 | 74 of 75 | 75 of 75 |
| The first time, all together | | 0.92 (0.79 to 1.11) | 1.07 (0.91 to 1.27) | 1.48 (1.28 to 1.76) | 1.77 (1.54 to 2.07) |

Bold in the rows of markets is where laicai lost. **With its new pipeline exchange-core is
still level with laicai over the whole, and 1.4 times as fast where one or two
instruments make the day:** futures, Kalshi and Hyperliquid's perpetuals. The first
time that was 1.6 to 1.8 times. On Polymarket, and on Hyperliquid's
spot and outcomes, where many trade at once, laicai is ahead by 1.4 to 3.3 times
of whichever way of setting it up was faster. Taking 65,536 orders at a time puts it ahead
over the whole, by 1.27 times (1.07 to 1.53), still not on those three, and the first
orders of a round wait longer.
Its transfers are all kept, as before, and exchange-core keeps balances.

**How much of that is ours?** Another machine can favour one engine over another. So
the old code of commit e2d1676 ran on this one too, over all 75 sessions, the
same afternoon and by itself. It settled at 0.81 times the speed of the new pipeline (0.69
to 0.97) and took 1.33 times as long as the new code (1.26 to 1.41), on every one of
the 75. The order book alone took 1.10 times as long (1.06 to 1.15). So the gain is
the code's, and this machine if anything suits exchange-core better.

A Java engine has a tenth of the session to warm up on, untimed. That is least on
the short sessions, and spot and outcomes are mostly short.

**What had been expected,** written down before the first time. That laicai's order book would lead
CppTrader by 1.2 to 1.6 times: it did, by 1.60. That CppTrader would be level or
ahead on some gold sessions: it never was. That laicai's settled market would lose by
about a third where one or two instruments trade: it lost by nearly half. That it
would win by about half where thousands do: on Polymarket by 1.37 times, so less.

**The rules,** also first. Five rounds for the order books, three for the slow
ones, one for lobster, which needs a minute for a day of Hyperliquid. The settled
markets had three rounds, and two for sessions over about five million orders. The first
round is thrown away where there are several. A session's time is the median, and
sessions are added up. No session was left out. Days of fills are cut at ten million orders
and futures sessions at five. Of Kalshi's series only bitcoin was cut, at fifteen; the
longest, ether, has 18.6 million.

**Three things went wrong the first time and were raced again.** Hyperliquid's outcome record has
shares that changed hands for nothing, at a price of zero. Those are no orders and went out. An order on
Kalshi's football session met more than a thousand others, which laicai's market
refuses, so it goes in as two for everybody. And CoralME ran out of the 6 GB we
give Java on five days of Polymarket. It got 12 for those, both times.

**What it does not show.** Kalshi's orders are rebuilt from sizes at prices, and
Hyperliquid's and Polymarket's from fills, where every order trades. Only the
futures are orders as they were sent, with invented traders. Nothing was written to
a disk. Commercial engines cannot be had. Polymarket's third exchange has a record
that asks for its terms to be accepted, which nobody here had done.

The rows are in [`bench/race-market-again.jsonl`](../bench/race-market-again.jsonl),
the old code in [`race-market-before.jsonl`](../bench/race-market-before.jsonl) and the
first time in [`race-market-fresh.jsonl`](../bench/race-market-fresh.jsonl),
and [`fresh.py`](../../scripts/race-market/fresh.py) makes the tables and the picture.
Where the data comes from, and which engines were left out:
[`scripts/race-market`](../../scripts/race-market/README.md). What made the order book
faster: [0060](../decisions/0060-the-best-price-is-kept-at-hand.md).

## A market, on six records of real trading

![Six records of real trading](../bench/race-market-six.svg)

[Earlier races](market-earlier.md) follow the market as it was built, one
record and one improvement at a time. Here all six were raced again with the code of 0.2.0 and `exchange-core` 0.5.3: 268 days and sessions,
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

The runs are in [`bench/campaign`](../bench/campaign). `scripts/race-market/six.py
docs/bench/campaign docs/bench/race-market-six.svg` makes the tables and the
picture from them, and `across.py` the tests.

## When an account could not pay

When a trader's account is empty and nobody takes the position over, the venue
takes it out of the winners' positions. Hyperliquid™ publishes every such cut,
every fill, and on some days what everybody held and was worth. Three events cut
500,000 dollars or more within two days after such a snapshot. We gave
`laicai deleverage` the same accounts and the same number of units to cut:

| | XPL, 2 April 2026 | Crude oil, 1 March 2026 | South Korea fund, 15 December 2026 |
|---|---:|---:|---:|
| Cut, in dollars | 16.2 million | 3.1 million | 0.6 million |
| Accounts on the winning side | 839 | 428 | 222 |
| **Touched** by the venue | 657 | 157 | 4 |
| by leverage | 476 | 149 | 4 |
| evenly | 839 | 428 | |
| **Highest leverage left** by the venue | 1.05 | 185 | 15.9 |
| by leverage | 0.11 | 3.93 | 12.7 |
| evenly | 99.0 | 16.5 | |
| **Not paid** a day later, at the worst: venue | $0 | $2,779 | the price went the other way |
| by leverage, and evenly | $0 | $0 | |

By leverage, fewer accounts gave something up in two events and as many in the
third, and those that were left stood safer in all three. **It is a comparison of
two rules on one estimate, and no audit of the venue.** What people held is exact.
What they were worth is a day or two old, brought forward by this contract only,
and money set aside for one contract is not known; the venue knew both. An
account the venue left at 185 times its worth by our estimate may have had more.
53 accounts whose worth we could not tell are left out, with 0.8% of the first
event's cut. Next to 3.1 million dollars the $2,779 is little, and three events
prove nothing about the next.

The rules were written before the first event was run and are in
[`scripts/real/deleverage.py`](../../scripts/real/deleverage.py), which fetches
the days and repeats it; [the figures](../bench/deleverage.json). The data is
Hydromancer's `hyperliquid-reservoir`, CC BY 4.0. No address is kept.
