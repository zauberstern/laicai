# 0033: An open order is an open reservation

Status: accepted (2026-12-24), and built.

laicai kept books for agents that read and propose. It could not let two
parties trade. The first plan for trading ruled an exchange out, on the
grounds that cells refuse transfers between clients. That was a mistake
about where an exchange sits: a venue is one cell and its traders are
accounts in it. Nothing has to cross.

What an exchange needs beyond a ledger is an order book, and the hard
part of an order book is not matching. It is being right after a crash.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| An order book in memory, a ledger beside it, and a log of orders to rebuild from | How most matching engines are built. Matching never waits for the ledger | Two records of who is owed what. Every crash has to prove them equal, and the proof is a reconciliation job | No |
| Write the order book to its own file after each order | Simple to read back | The same two records, now with two flushes that can land apart | No |
| Journal the orders, and replay them through the matching code on restart | One record. What LMAX and others do (Thompson et al., *Disruptor*, 2011) | The journal is then only as good as the matching code that reads it: change a rule and old journals replay differently. The book's journal would no longer be enough to check the book | No |
| **An order that waits is a reservation in the book, and nothing else** | One record, and it is the one the book already journals, checks and recovers. `check-journal` checks a market's journal without knowing what a market is | Matching waits for the book. An order filled in part costs a second reservation | **Yes** |
| Check the trader's balance before building the chain | An early, cheap no | A second judge of funds, which can disagree with the first. The book says no just as well | No |
| Give the trader with the older order priority when they would trade with themselves, and cancel that one | Some venues do | The order that was waiting was there first and others have seen it. Stopping the newer one changes nothing anyone relied on | No |

## What was built

`laicai-market`, on `core` and `book` alone.

1. **`orders.rs`** is the order book as arithmetic: bids and offers in
   two ordered maps, and `plan`, which says what an arriving order would
   do and changes nothing. It knows no account and no amount of money.
2. **`venue.rs`** turns a plan into one linked chain of transfers and
   hands it to the book. A buyer's reservation is price times quantity in
   cash, a seller's is the quantity in units. The reservation carries the
   order's number and price. A trader's key for an order is the
   identifier of its first reservation, so the book's own rule that an
   identifier is used once is what makes an order sent twice happen once.
3. **`Venue::rebuild`** reads the order book back from the open
   reservations, and `Venue::check` holds the two to each other and
   escrow to exactly what the waiting orders put up.
4. **`laicai market`** opens a venue from a file, takes orders one to a
   line, and answers each on one line after it is in the journal.

An order's number is the book's timestamp for it, and the binary passes
no clock, so numbers are the book's count of what it has done. They rise
and are not consecutive.

## How it was checked

A second, plainly written model of a market (a list of orders and four
numbers a trader) is walked beside the real one through all 406,900
histories of up to four asks by two traders, and through random longer
ones, comparing every answer, every balance and the queue. A journal of
a busy day is cut at every byte, and the market read back from each cut is
the market as it stood after the last whole command.

Ten defects were then planted one at a time, and each made a test fail:
trading with oneself; an order that was only to wait, trading; an order
that was to leave, waiting; the taker paying its own price; the maker
paid at the taker's price; a part-filled order not reserved again, on
either side; anyone cancelling; a key not looked up; and a chain left
unlinked.

A reviewer who had not written it then found five things at the edges,
none in the matching: an opening that could be refused in part and taken
for whole by the next run; a reservation that lapses, or is numbered for
a moment that has not come, read back as an order; a field named twice
in a file; a venue with no deposits, which has no date; and a trade dated
before the venue opened. Each has a test that failed first.

How fast it is was not measured in this change. One order is one flush
today, which bounds it at whatever the disk does; sharing a flush between
orders is the server's job and comes with the server. *(It came without
it: [0057](0057-the-edges-are-made-as-fast-as-the-core.md).)*
