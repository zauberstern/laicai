# 0046: A transfer in memory is one cache line

Status: accepted (2026-12-25), and built.

With four writers the settled market beat `exchange-core` on most days and
lost the two days of 2026 that have the most markets for their size,
12,376 and 13,221
([BENCHMARKS](../benchmarks/market-earlier.md#when-a-day-has-thousands-of-markets)). An
order cost 0.7 µs with one writer on a day of 1,665 markets and 3.2 µs on
one of 13,221.

Counting said why. The instructions of an order hardly change with the
day, and the cache misses do. A market is a book of its own, two orders in
five are in another market than the one before, and by then most of that
book has left the cache. So a trade costs the cache lines it touches. A
transfer was about 150 bytes and its movement 96 more, with an index entry
for each; a new book set up two indexes of 256 parts; and the first rows
were copied each time they outgrew their room.

## What changed

1. **A transfer and its movement are one row of 64 bytes.** Nearly all of
   the rest was said elsewhere: an account's identifier and ledger are on
   the account, a movement repeats its transfer, and what settles a
   reservation has the reservation's accounts. A row names its accounts by
   their row numbers. A transfer that has more to say has a second line
   for it: a reservation that lapses, a movement with `user_data`, an
   amount beyond 64 bits. The market makes none of those. The gate's
   reservations and what posts them are all of that kind.
2. **A book that has done little is small.** Rows come in blocks that
   double from 16 to 4,096 and never move. An index is one table until it
   has 8,192 places and only then 256 of them.
3. **The small tables of [0042](0042-hot-code-is-rewritten-by-search.md)
   are made when they pay:** the one for accounts at 256 accounts, the one
   for transfers at 1,024.

The history is all there. `Book::transfer`, `postings` and the others put
the whole struct together again and hand it over by value.
`every_field_of_a_transfer_comes_back` holds that under
[D10](../invariants/books.md), and files on disk are the same to the byte.

The first version kept a copy of the whole transfer beside the row of any
that did not fit. A reviewer saw that this is every reservation the gate
makes, and that they took 8% more memory than before. With the second line
half a million of them and their posts take 149 MB where they took 225, in
about the same time.

On 300,000 orders of 12 April, callgrind with a last cache of 8 MB counts
2.3 million read misses where there were 6.6, 1.3 million write misses for
5.5, and a sixth fewer instructions.

## What was not taken

| Option | For | Against | Taken |
|---|---|---|---|
| Keep no history, or drop it as it ages | What `exchange-core` does | Then it is not a ledger | No |
| Fields in columns, as the pages on disk have them | Less to read when a scan wants few fields | A transfer is written whole, so each column is a line of its own to dirty | No |
| Move cold books out of memory | Smaller still | The cold books are the ones in use here, each a little | No |
| Larger memory pages | No change to the code | Tried through glibc: no gain here | No |
| Orders of a round sorted by market | Fewer changes of book | A change to who does the work and not to the book; [0043](0043-the-longest-queue-goes-to-the-first-free-thread.md) does it, and the two add up: together four threads are 1.55 times `exchange-core` in its default configuration | There |

## What it costs

- **Reading all of a book's history in memory is slower**, because a row
  has to look its accounts up. With 2 million transfers and 100,000
  accounts: `postings` from beginning to end takes 57 to 82 ms where it took
  12, `check` 1.2 s for 0.55, and the balance of every account as of a day
  1.2 s for 0.48. Writing them takes 0.7 s where it took 0.9.
- **A book that pages its history to disk keeps 48 bytes more for each
  transfer** until it is written, to spell the accounts out. Without them
  the thread that writes the pages looked every account up again and took
  40% longer. With them it writes as fast as before.
- `laicai-book`'s reads give values where they gave references, and that is
  a change for whoever calls them.

## What this does not say

One rented machine, in memory, nothing flushed to a disk. The five
days raced for this decision were chosen because laicai was slow on them;
all 71 have since been [raced again](../benchmarks/market-earlier.md#all-71-days-again),
together with the floor of 0043. One thread still does three fifths of
what `exchange-core` does on the days of 2026: it writes three transfers
for a trade and keeps them.
