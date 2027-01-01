# The market, earlier races

What was measured on the way, in the order it happened.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## The market on a real day of orders

*These figures are from the builds they name. [The current ones](market.md)
have a page of their own.*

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
[`scripts/race-market/README.md`](../../scripts/race-market/README.md) says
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
[`bench/race-market.jsonl`](../bench/race-market.jsonl). The rounds were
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
([below](server.md#five-costs-that-grew-with-the-office)). Not every
engine: the commercial ones are out of reach, and Liquibook came [later](market.md#seventy-five-sessions-nobody-had-raced). Not real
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
([0038](../decisions/0038-an-order-that-trades-pays-directly.md)). The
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
[`bench/race-market-v1.jsonl`](../bench/race-market-v1.jsonl) and
[`bench/race-market-v1-wide.jsonl`](../bench/race-market-v1-wide.jsonl):
times, counts and a digest of the trades for each run, and no row of the
dataset.

The dataset is licensed for use that is not commercial (CC BY-NC 4.0).
None of it is in this repository, and a wallet is a number here and its
address is written nowhere.

### When a day has thousands of markets

The two days of 2026 that four writers lose above have 12,376 and
13,221 markets. A profile said why: an order there runs about as many instructions as
on a small day and waits far longer for memory. Now a transfer in the book
is one cache line and a book that has done little is small
([0046](../decisions/0046-a-transfer-is-one-cache-line.md)).

Those two days, the two largest of the 71, and one small one. Seven rounds with the first
thrown away, the engines in turn, nothing else running, and every engine
agreed on every trade. "Before" is main without this change and without
the search of [0042](../decisions/0042-hot-code-is-rewritten-by-search.md),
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
[`bench/race-market-rows.jsonl`](../bench/race-market-rows.jsonl), and the
thirty more rounds in
[`bench/race-market-rows-small.jsonl`](../bench/race-market-rows-small.jsonl).

#### With the orders taken in rounds

Those writers each had their own instruments. With the floor of
[0043](../decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md),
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
[`bench/race-market-rows-floor.jsonl`](../bench/race-market-rows-floor.jsonl).

#### All 71 days again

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
since](market.md#a-market-on-six-records-of-real-trading). The measurements are in
[`bench/race-market-v1-floor.jsonl`](../bench/race-market-v1-floor.jsonl).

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
against five more](market.md#seventy-five-sessions-nobody-had-raced), it leads the next by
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
([0043](../decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md)).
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
[`bench/race-market-floor.jsonl`](../bench/race-market-floor.jsonl),
[`bench/race-market-floor-one.jsonl`](../bench/race-market-floor-one.jsonl) and
[`bench/race-market-floor-0042.jsonl`](../bench/race-market-floor-0042.jsonl).
