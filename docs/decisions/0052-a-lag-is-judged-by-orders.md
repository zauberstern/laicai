# 0052: A lag is judged by the orders that would have caught it

Status: accepted (2026-12-29), and built.

Polymarket's quotes follow Binance, in one published measurement by a median
of 347 ms. It is tempting to read that as a window 347 ms wide that anything
faster can take. A median lag says nothing of the kind. It leaves out the
moves nobody answered, the fee, how long the venue holds an order, whether
anything was still for sale, and who else was there.

## What was decided

1. **The question is asked in orders.** `laicai lag` sends one for each move
   on a recorded day, at the price the machine had heard, and matches it with
   the book as it stood when the order would have been matched. What is
   reported is money for each order sent, also for those that bought nothing.
2. **The unit is a day.** Orders of one day share its weather. The verdict
   needs a gain that flipping the sign of whole days does not explain, both
   by the quotes shortly after and by how the rounds ended, and a control a
   minute later that gains nothing.
3. **A match is a promise and settlement is a booking.** Matches on
   Polymarket settle on a chain afterwards, and by one count two million
   came back in a year. The money of an order is reserved until its match
   settles, and a match that comes back frees it. This is the ledger's own
   two-phase transfer and needed nothing new.
4. **laicai sends no orders to a venue.** There is no key, no signer and no
   connection. The replay shows no gain since 14 December and a loss since
   the 18th, so a bot for it would have nothing to take.
5. **The test came first.** [`PROTOCOL.md`](../../scripts/lag/PROTOCOL.md) was
   committed before a result was seen. What changed later is at its end.

## What it costs

A recorded day does not react, so a "caught" is an upper bound on what a
newcomer would have made. A tape is text and a busy day of it is 700 MB; it
is read in two seconds.

## What would change it

A record of days on which `laicai lag` says "caught" again under the rules
the venue has then. The next step would be a few small real orders, sent by
a person who may trade there, to learn whether fills match the replay.
