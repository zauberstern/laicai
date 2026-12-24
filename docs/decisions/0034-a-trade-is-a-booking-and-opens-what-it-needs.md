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

3. **One booking of a security waits at a time.** What a sale releases
   and what a split makes are worked out when they are proposed. A
   review of the first draft found what follows if two wait together: a
   return of capital is reserved, the whole holding is sold, the return
   is declined, and its cost is left with no units. So a purchase, a
   sale or a split of a security is refused while another of them, or a
   return of capital, still waits. Dividends and other securities are
   not held up.

4. **A first purchase opens its accounts.** Until now only the office
   file created accounts, and a restart relied on it: every account in
   the book had to be one the file opened. A security bought for the
   first time needs a position and a cost account that no file names.
   They are created when the purchase is proposed and hold nothing until
   it is approved. A restart leaves them out when it compares the book
   with the office file, and tells them from openings by the book alone:
   an office opens a security with transfers numbered below every
   proposal's. A file that later lists the bought holding as an opening
   is refused, as any changed opening is. A cash account is never opened
   this way: a purchase at a bank where the client has no cash is
   refused for want of it.

5. **The exposure total is rounded once.** The simulator, taught to
   trade fractions of a fund, found `exposure` and `breakdown` a cent
   apart: one rounded each issuer and added, the other added and
   rounded. Both now add first.

6. **The units of a trade can be cited.** `evidence` takes `units` and
   `costs` as it takes an amount, and a trade read off a document
   without them goes to its reviewer saying so.

## What it cost

Two trades in one security cannot wait side by side. An office that
buys the same share for a client twice in a morning has the first
decided before the second is proposed.

A security the office file lists for a client, whose accounts exist and
through which nothing has ever moved, is taken for an opening that a
crash cut short. If it was in truth a purchase that lapsed, the file may
now open it; nothing is booked twice, since nothing was booked.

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
