# 0038: An order that trades pays what it meets directly

Status: accepted (2026-12-24), and built. It takes back one row of
[0033](0033-an-open-order-is-an-open-reservation.md): the market now does
look at the trader's balance before it builds the chain.

Raced on a real day of trades, where every order meets another, the
settled market with four writers could not be told from `exchange-core`,
and with one writer did a quarter of its work. A profile put two thirds
of the time in the book, and the book's time follows the number of
transfers. An order that met one other cost five: reserve the whole
order, post that reservation in part to the one it met, post that one's
reservation to the taker, and reserve what was left of each again.

The first of those five does nothing anyone can see. The order's money
is held and, in the same chain, let go.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Leave the chain alone and make the book faster per transfer | Nothing about the market changes | Tried first. Keeping the take-back list and the chain between orders took a fifth off. The transfers are still there | Done as well |
| Post the maker's reservation straight to the taker | One transfer a fill | A post cannot name another account. TigerBeetle has the same rule for the same reason: what was promised to escrow is what is posted | No |
| Keep balances in the market and write the ledger afterwards | What `exchange-core` does, and why it is fast | Two records of who is owed what, which 0033 refused | No |
| **When the order trades and the trader can cover all of it, skip its reservation: pay each maker directly, and reserve only what is left** | Three transfers for a fill where there were five, and 2n+1 for n fills where there were 3n+2 | The market has to know the trader can cover the order, which the reservation used to prove. That is a second judge of funds, and 0033 said no to one | **Yes** |
| The same, without asking whether the trader can cover it | No second judge | A buyer at 60 who meets an offer at 40 would be let in with 40. The order promised 60. What an order may do would depend on what it happened to meet | No |

## What the second judge may decide

Only the shape of the chain. `covered` does the book's own sums on the
trader's account and on escrow: what is held and what is posted against
what was paid in, with the same overflow rules. If it says yes, the
order pays directly. If it says no, or the order meets nothing, the old
chain is built and the book refuses or accepts it as it always did. So
every refusal a trader sees is still the book's, with the book's reason.

What it costs is that the two could come to disagree. If `covered` said
yes where the book would have said no, an order would trade that should
have been refused. Three things hold it:

1. `Venue::holding_first()` is the old market, kept. A property test
   walks random histories through both, on one clock, and compares
   every answer, what every trader has and holds, and every queue.
   Escrow's running totals are not compared: less passes through it now.
2. The model from 0033 knows nothing of either chain and is still walked
   beside the market through all 406,900 short histories.
3. Six defects were planted one at a time, and each made a test fail:
   every order taken as covered; what is already held left out of the
   sum; the taker paying its own price; escrow keeping the last fill;
   the trader's key not on the first transfer; what is left of the order
   not reserved.

The trader's key is still the identifier of the chain's first transfer,
which is now a payment when the order trades. An order sent twice is
still refused by the book's rule that an identifier is used once.
`rebuild` reads only open reservations, as before, so a restart sees the
same market.

## What it bought

On the two days of the Polymarket-v1 race, thirteen rounds each, four
writers went from level with `exchange-core` to 1.17 and 1.21 times its
default configuration and 1.32 and 1.27 times its latency configuration,
each significant after Holm's correction. One writer went from a quarter
of `exchange-core` to a third, and still loses. The tables are in
[`../BENCHMARKS.md`](../BENCHMARKS.md).

## What would change this

A flow where few orders trade on arrival gains nothing: those orders
take the old chain. If the book grows a transfer that moves a
reservation to a third account, the maker's side falls from two
transfers to one and this page should be read again. One writer is
bounded by the history the book keeps for every transfer, which
`exchange-core` does not keep; closing that gap is a question about the
book, not about the market.
