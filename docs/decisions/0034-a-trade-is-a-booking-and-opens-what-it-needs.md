# 0034: A trade is a booking like any other, and opens the accounts it needs

Status: accepted (2026-12-24), and built.

laicai could book a dividend on a holding and could not book the
purchase that made the holding. `propose_booking` now takes a `purchase`
and a `sale`. This is what had to be decided to make that true.

## What was decided

1. **A trade goes the way every booking goes.** An agent proposes it,
   the gate checks it, the book reserves it, a person approves it. While
   it waits, the cash of a purchase and the units of a sale are spoken
   for: a second proposal cannot use them. Nothing about the trade is
   believed from the agent but its figures; what the units sold had cost
   is read from the book.

2. **Cost is the average, for the client and not for the bank.** A sale
   releases cost in the proportion of units sold to units held at every
   custodian together, rounded half to even, and the sale of the last
   unit takes whatever cost is left. So no cost outlives its units, and
   moving a holding between banks will not change a later gain. The
   bank's charges are part of the cost of a purchase and come off the
   proceeds of a sale.

3. **A first purchase opens its accounts.** Until now only the office
   file created accounts, and a restart relied on it: every account in
   the book had to be one the file opened. A security bought for the
   first time needs a position and a cost account that no file names.
   They are created when the purchase is proposed, hold nothing until it
   is approved, and are left out when a restart compares the book with
   the office file. A cash account is never opened this way: a purchase
   at a bank where the client has no cash is refused for want of it.

4. **The exposure total is rounded once.** The simulator, taught to
   trade fractions of a fund, found `exposure` and `breakdown` a cent
   apart: one rounded each issuer and added, the other added and
   rounded. Both now add first.

## What it cost

The restart's test of whether a journal belongs to this office is
weaker by the accounts it no longer counts. It still has the client's
cash accounts and every transfer that opened a holding, and a journal
from another office differs in those.

Average cost is one method among several. An office that must report
first-in-first-out lots cannot do so from this book, since the book
keeps one cost per security and not one per purchase.

## What would change it

A jurisdiction or a client that requires lots. Each purchase would then
need a cost account of its own, and a sale would name the lots it takes.
The chart has room in the account's sub-number, and the gate's rule is in
one function.

A trade in a currency other than the security's needs an exchange rate
that someone vouches for, which is what dated prices are for
([the plan](../design/0003-what-comes-next.md), stage 5).
