# 0062: The matcher runs ahead of the ledger

Status: accepted (2026-12-30), and built (`laicai_market::tandem`,
`laicai_book::turns`). It takes back a "not now" of
[0043](0043-the-longest-queue-goes-to-the-first-free-thread.md).

On futures one instrument is most of the day, and laicai gave it one thread.
`exchange-core` 0.6.0 splits the work of one instrument and was 1.8 times as
fast. The plan was to match on one thread and book on another.

## What a measurement said first

An order for the S&P future took about 670 nanoseconds: 45 to match, 390 in the
ledger, the rest between them. So a second thread alone could win 1.7 times at
the most. And 44% of the ledger's time was one line of code, the one that
puts a new transfer's id into the index. A hash sends each id to a far corner of
64 MB, and the book waits for that memory.

## Decision

**Ids that come in turn stay out of the index.** A market numbers its transfers
upwards, and a client its orders. Theirs go to the end of a list, and are looked
for backwards from there. An id that comes out of turn goes to the index as
before, and so do the first thousand of a book, and those of a client whose
number shares a list with an earlier one's. There are 1,021 lists. This helps
every book, on one thread too.

**The matcher runs ahead, with what is certain.** `Tandem` stands in for the
books. A command that the ledger cannot refuse goes to the other thread, and
the market takes the next order. For any other the books come home, and judge
it before anything else happens. Certain means: the key is new, the trader
covers the order without counting what may still come in, no total comes
near what can be counted, and nobody but the market writes the book. After
any other command, a withdrawal say, the books stay at home until the round
is over.

**The ledger still judges everything.** Should it refuse something that was
certain, `in_tandem` panics. So whoever calls it tells nobody an answer before
it returns.

The longest desks of a round get a second thread each, out of those the caller
allowed, if the round should end sooner that way. Two threads count as doing a
desk in two thirds of the time.

## What it bought

Nanoseconds an order, the fastest of three or four runs each:

| | before | ids in turn | and two threads |
|---|---:|---:|---:|
| S&P | 556 | 410 | 272 |
| gold | 430 | 314 | 229 |
| micro Nasdaq | 540 | 391 | 253 |
| Kalshi, one series | 296 | 252 | |
| Polymarket, a day | 456 | 436 | |
| payments with random ids | 257 | 254 | |

[Raced again](../benchmarks/market.md#futures-raced-again), laicai has 0.90 of
the speed of `exchange-core`'s fastest set-up on futures, where it had 0.56. A third race, on
a slower machine, gave 0.72; there the old code took 1.58 times as long as the new.

## What was tried and is not here

- Rolling back when the ledger refuses, by rebuilding the market from the book.
  Not needed once only what is certain goes ahead.
- Sending each command as it is, in memory of its own. Each cache line takes
  about 55 nanoseconds from core to core, and that ate the whole gain. They
  now lie side by side, a thousand at a time.
- Packing a transfer into one cache line for the way, fetching the rows of a
  whole load before booking it, and emptier index tables. None helped.

## What it costs

- A list entry is 16 bytes where the index takes 9 to 26, depending on how
  full it is.
- A trader whose money is all in orders is asked after at home, and then that
  market goes no faster than on one thread.
- `laicai market` does not use the second thread. It waits for the disk every
  256 commands and reads and writes JSON, about 8 microseconds an order, so
  there would be little to gain; we have not measured it. It is for whoever has
  the market in a program.

## What holds it

The one-thread market is the judge. Random histories of up to 6,000 orders, with
traders from penniless to never short, go through both, and answers, book and
waiting orders must be the same. Nine defects were planted. Seven were caught,
and two tests were written for the others: a key from an earlier round, and
totals too large to count. Two reviewers who had not seen the work then read
it, and one ran 1.2 million more orders through both without a difference. They
found eight defects at the edges, four of them where somebody else writes to
the market's book. Each has a test now.

## What would change our minds

A trader with one balance over all instruments. Then no market knows alone
what is certain.
