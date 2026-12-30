# 0060: The best price is kept at hand

Status: accepted (2026-12-30). Changes how `laicai-market` keeps its prices
([0042](0042-hot-code-is-rewritten-by-search.md) says how such a change is
judged). No answer changes.

The order book had been raced against two other libraries and was ahead by
twelve times and more, and this project said that nothing came near it. A
checklist in Gregg's *Systems Performance* asks of every benchmark: why not
double? Raced against CppTrader on order flow from the futures exchange in Chicago,
the lead
shrank to a fraction of that. The two rivals had been slow ones.

## What was slow

Every price lay in one sorted tree, the best one too, though nearly every order
asks for that one. And an order that trades was matched twice: once to plan, so that
the ledger could be asked whether its trader can pay, and once to do it. When the
book is used without a ledger nobody is asked.

## What was decided

**The best price of each side is kept beside the tree and not in it.** When it
is used up, the next is taken out of the tree. A better one that arrives puts it back.

**Without a ledger an order is matched in one walk** (`take_into`). It must
leave what a plan and its doing would have left, and a property test holds
the two together over any run of orders. The market with a ledger still plans
first.

**The orders have a place of their own in memory,** apart from the rest of the
market. The judge had refused the change twice as 4% slower where one instrument has
most orders. The cause was none of it: 64 bytes nobody uses, added to the old
code, made that 5% slower too. The other fields had moved in memory.

## What came of it

Ten of the sessions that were raced later, one of each kind, the order book of
the commit before and the one after, in turn, the median of six rounds:

| | times as fast as before |
|---|---:|
| S&P, micro Nasdaq, gold and micro gold futures | 1.34, 1.27, 1.24, 1.34 |
| Kalshi, every change at every price | 1.18 |
| Polymarket, two days of fills | 1.73, 2.38 |
| Hyperliquid's fills: perpetuals, stocks, outcomes | 2.22, 2.64, 1.86 |

An order that trades gains most, and in a record of fills every one does. Part
of it is that the caller hands in the place where the trades are written, and
none is made anew for each order.

The whole market with its ledger gains 2.4% on a day of micro gold (at least
2.0%, says the judge): most of its time is the ledger's. In the made-up market
where one instrument has most of the orders it is still 2.4% slower than
before, which the judge allows.

**Set aside:** all prices of a side in one array with their places noted. A
tenth faster still on futures, and slower on Polymarket and Hyperliquid, where
thousands of books hold a few prices each.
