# Two phases

Card payments have worked this way for decades: the terminal *authorises*
an amount (the money is held, not moved), and later the merchant
*captures* it, or the hold quietly expires. Payment people call it
provisional and final settlement.

laicai's book does the same, in the shape
[TigerBeetle](https://docs.tigerbeetle.com/coding/two-phase-transfers/)
made popular:

1. **Pending.** A transfer reserves the amount. It counts against the
   available balance immediately, so two reservations cannot both spend
   the same euro, but nothing has moved.
2. **Post** moves the reserved amount (or less, never more).
   **Void** releases it. If neither happens before the timeout, the
   reservation **lapses** by itself.

This is what lets an agent propose without posting. Everything an agent
asks for becomes a pending reservation. The ledger is honest about it
(the money is spoken for), and a person decides whether it becomes real.

It also tells a trading account when it is over. `laicai replay` holds the
margin of a strategy's positions as a reservation, and on the day the book has
no room for it the account is closed. No rule about margin calls is needed,
and none can be forgotten. One strategy that ranked first in a test of 26
[ended this way](../benchmarks/strategies.md#what-laicai-decided).

## Chains

A dividend is two movements (net cash to the account, withheld tax to the
tax liability) that must happen together or not at all. Transfers can be
*linked*: if any one in the chain fails, none of them happen. A batch may
not end in the middle of a chain.

## When does a reservation lapse?

Every event in a batch gets its own timestamp, so a deadline could fall
between two transfers of the same batch. laicai checks deadlines only at
batch boundaries, which every replica of the book will agree on. A
property test found the version that did not.
