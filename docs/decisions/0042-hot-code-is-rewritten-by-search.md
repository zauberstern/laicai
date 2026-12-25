# 0042: Hot code is rewritten by search, and a judge decides

Status: accepted (2026-12-25), and built.

With one writer, the market that settles every trade does under half of
what `exchange-core` does ([BENCHMARKS](../BENCHMARKS.md)). Two thirds of
its time is in the book, spread so evenly that no one change stands out.
Speed is also easy to be wrong about. Most of what looks faster on paper is
not, and a gain of 2% cannot be seen in a race that is run twice.

So writing the changes and judging them were separated. A language model
(Claude Sonnet) wrote patches. A program that it could neither see nor
change, `scripts/faster.py`, kept or refused them. What was kept became
the code that the next round started from, and the next round was told
what every patch before it had earned. That is an evolutionary search
over source code. No model was trained.

## What a patch has to survive

1. It stays in four files, and away from tests, public signatures and the
   functions that check a book or put one back together. The journal is
   in none of the four.
2. Every command to the book, every answer and the book at the end hash to
   the same value as before, over 3,000 made-up histories of a market,
   3,000 of a book by itself, and 300,000 real requests
   (`scripts/race-market/src/bin/same.rs`).
3. A short race makes it look at least 0.7% faster.
4. Tests, clippy and rustfmt pass.
5. It is no more than 3% slower in a market with 100,000 prices and as many
   traders. This rule was added in round 3; see below.
6. In 360 groups of old, new, new, old on a real day, it is at least 1%
   faster at the lower end of an interval that allows for 120 tries, and
   in each of two builds whose functions and loops are laid out differently.

These rules, all but the fifth, were written down before the first patch was
judged. Code raced against itself came out at 0.0%.

## What came of it

95 patches in three rounds. The rules stopped 5 and the short race 24. Of
the 66 left, the best of each round went on to the long race.

| | on the day searched, 9 March | on a day kept away, 10 April |
|---|---|---|
| Round 1: a reservation is looked up once and an id hashed once | 3.8% | 4.3% |
| Round 2: an account is found in a small table first, a command of one transfer skips the set-up for many, a new order's number is not looked up | 10.9% | 10.6% |
| Round 3: a new transfer's id is not looked up, and a failed chain is taken back from what it left instead of from a list | 6.0% | 5.3% |
| Round 3: the index of transfers grows faster while small | 2.6% | **-0.3%, taken out** |
| The three together | | **21.6%** (at least 21.4%) |

Whole days give the same trades as before: 10 April, 11.9 million
requests, went from 5.1 to 4.2 seconds, and 9 March from 13.1 to 10.9. Peak memory fell by 1 to 2%.

## Where the judge was wrong

The best-looking patch of round 3, 11% faster, kept a side's prices in a
sorted array instead of a tree. The recorded days have at most 999 prices.
With 10,000 it was 12 times slower, and with 200,000 a hundred times, so
anyone could have stalled a market by leaving orders about. The rules of
the day would have kept it. It was found by reading it and trying it. The fifth rule holds that
now, and a reviewer's long queue at one price was added to it.

The hidden day earned its keep too: it refused a patch that every rule had
let through.

## What it costs

The small table of accounts made a book of a million of them 5% slower,
because most lookups found another account there and went on to the
index. A reviewer measured it; the judge had not. So the table is given
up past 16,384 accounts, and a market of more than about eight thousand
traders does without that part of the gain. A book of a million accounts
now takes a batch about 5% faster than before and a failed chain 10%.
Reading one account alone takes a nanosecond or two longer in a small
book. These corrections were made by hand, after the search.
The small tables also cost a book some 50 KB however little is in it.
With the corrections the code is 21.0% faster on 10 April (at least 20.8%) and 22.1%
on 9 March.

## What this does not say

One kind of flow, one writer, in memory, on one rented machine. A machine
the search never used has not confirmed it yet: `scripts/faster.py compare`
does that. A server call spends its time elsewhere and is as fast as it
was.
