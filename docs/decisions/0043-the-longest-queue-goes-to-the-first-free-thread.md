# 0043: The longest queue goes to the first free thread

Status: accepted (2026-12-25), and built (`laicai_market::floor`,
`laicai market` with several venues).

Four writers beat `exchange-core` where a day is spread over thousands
of markets and lost to it on Hyperliquid's own perpetuals: 0.71 of its
work over fourteen days of a wider race, and 0.73 over the four days
raced again here. Instruments share nothing, so each can have any thread;
the race gave instrument `i` to writer `i mod 4`. On four Hyperliquid
days that put 33% to 42% of the orders on one writer, and a day is as
long as its longest share.

## What the days look like

| day | orders | the busiest instrument | the busiest of four writers |
|---|---|---|---|
| 2025-11 | 7.4 million | 19.5% | 41.8% |
| 2026-01 | 5.4 million | 21.0% | 32.6% |
| 2026-03 | 4.1 million | 23.3% | 35.4% |
| 2026-12 | 10.0 million | 22.8% | 34.3% |

No instrument is more than a quarter of a day, so nothing about these
days stops four threads from having a quarter each.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Deal instruments out by yesterday's load | No work while the day runs | Wrong on the day something happens, which is the day that matters | No |
| Split one instrument: match on one thread, settle on others, as `exchange-core` and LMAX do | The only thing that helps once one instrument is more than a thread's share | Helps nothing here, where none is. The book would take a trade in pieces on several threads, and K1 and K2 rest on its taking a chain whole | Not now |
| A queue for each instrument, and threads that take from each other's (Blumofe and Leiserson; ZygOS does it while keeping each connection's requests in sequence) | No thread ever waits for a round to end | Queues, locks and wake-ups. What it could win is what rounds waste, which is under 6% of the threads' time at 65,536 orders a round, counted in orders | No |
| **Take the orders that are waiting as a round, sort them by instrument, and give the longest pile to the first free thread, then the next longest** | One function, no state between rounds. Graham (1969): never over 4/3 - 1/(3m) of the shortest time there could be | An order may wait for its round to end | **Yes** |

A thread that prefers the instruments it had last was tried as well, for
the sake of what its cache still holds. In a few short runs it was no
faster, and it was left out.

## The half nobody was looking for

One thread, which has nobody to share with, is 1.42 times as fast by
rounds. It
does all of an instrument's orders of the round before it turns to the
next, so the accounts, the index and the queue it needs are already in
the cache. Larus and Parkes called it cohort scheduling (2002).

## What a round costs

The first order of a round is answered with the last. A longer round is
faster and answers later, so the length is a choice, and the race states
it: 65,536 orders, which is how many `exchange-core` keeps in flight in
its configuration for throughput, and again with 16,384, which is what
its default configuration keeps. Rounds are made of what is already
waiting. Nothing waits for a round to fill, and an order that comes alone
is a round of one.

`laicai market` writes each order to the disk before it answers, which
costs more than any cache saves, and takes at most 1,024 at once. With
one venue it takes one at a time, as it always did. If the process dies
in the middle of a round, orders of that round may have happened without
an answer; before, it could be one order. Sent again, each says its key
was used and for which order, and the journal has its trades.

*Since [0057](0057-the-edges-are-made-as-fast-as-the-core.md) the orders
of a round share a flush, and one venue takes rounds too.*

*Since [0062](0062-the-matcher-runs-ahead-of-the-ledger.md) one instrument can
have two threads.*

## What holds it

An instrument's orders are worked in the sequence they came, by one
thread at a time, so its book, its journal and its answers cannot depend
on how many threads there were. That is K10 in
[`../INVARIANTS.md`](../INVARIANTS.md), and it is tested on the function
with random work, on markets against the same markets alone, and through
the binary, journal byte for journal byte.

## What would change this

More cores. A thread's fair share on eight cores is 12.5%, and here one
instrument is twice that: past four or five threads the busiest
instrument is the day, and only splitting it, or a faster book, helps.
A trader's cash in one instrument is still not their cash in another; one
balance across instruments would end the independence all of this rests
on, and is its own decision.

## Read for this

- R. L. Graham, *Bounds on Multiprocessing Timing Anomalies*, SIAM
  Journal on Applied Mathematics, 1969.
- R. D. Blumofe and C. E. Leiserson, *Scheduling Multithreaded
  Computations by Work Stealing*, Journal of the ACM, 1999.
- J. R. Larus and M. Parkes, *Using Cohort Scheduling to Enhance Server
  Performance*, USENIX Annual Technical Conference, 2002.
- R. Taft and others, *E-Store: Fine-Grained Elastic Partitioning for
  Distributed Transaction Processing Systems*, PVLDB, 2014: the same
  trouble, a few hot rows on one partition, in databases.
- G. Prekas, M. Kogias and E. Bugnion, *ZygOS: Achieving Low Tail Latency
  for Microsecond-scale Networked Tasks*, SOSP 2017.
