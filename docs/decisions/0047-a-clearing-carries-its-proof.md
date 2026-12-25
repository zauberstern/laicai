# 0047: A clearing carries its proof, and is one booking

Status: accepted (2026-12-25), and built. The limit of one chain went
with [0049](0049-a-large-clearing-is-several-fair-ones.md).

Debts between companies, desks or funds of one family run in loops. What
is on a loop can be cancelled with nobody paying anything. A person who
is to approve that, and forty parties who are to accept it, need a reason
to believe three things: that nobody loses by it, that nothing was left
on the table, and that it will not be half done.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Net only between two parties | Simple; what most offices do | On twenty days of real payments it cancels 28% of a day, and loops cancel 62% | No |
| Net everybody against one central party | Clears everything but the net positions | Changes who owes whom. The central party has to be good for all of it, and somebody has to be it | No. It is another product |
| Take loops one at a time until none is left | Easy to explain | Depends on the order, and is not the most | No |
| OR-tools or LEMON behind a checker | Written and tested by others | C++ in a binary that forbids unsafe code; two to eight times slower on whole graphs, faster on small ones already cut down to their loops | Was the way out if ours had not been faster |
| **Our own search, believed by nobody, and a small checker** | Exact, deterministic, safe Rust, and any later search can take its place | A search to look after | **Yes** |
| An incremental search, that repairs the last answer | Less work when little has changed | A whole day of payments, 180,000 debts, is solved in 56 ms from nothing. A person then has to read it | Not now |

## How it is held

The search returns a level for every party with its answer. A debt with
something left open climbs at least one level from debtor to creditor;
one with something cancelled climbs at most one. That is linear
programming duality, and it is a proof: `verify` checks it in one pass
over the debts, and shares with the search only the test that the
question makes sense. It is run when a
clearing is proposed and again when it is approved, and a clearing that
fails it is never booked. So a mistake in the search can lose us a
proposal and cannot move money.

The booking is one linked chain on two accounts a party, *owes* and
*owed*. The book's own guards on those accounts refuse a chain that sets
off more than was settled, and both accounts of everybody have to stand
at nought afterwards, which is checked on a copy of the book before the
clearing is written and at every start.

It lives in `gate` and not in a crate of its own. An agent proposes it,
the policy is asked and a person approves it, which is what `gate` is
about, and `book` stays oblivious to what a reservation is for.

Who proposed and who approved, and every party's statement, is in the
signed log. The approval is written first and the chain after it. A
journal that is one clearing behind the log is brought up to it at the
next start; a journal with a clearing the log does not know is refused.

## What it costs

- One clearing has to fit one frame of the journal, which is 70,000
  transfers. Of the twenty days raced, five fit whole; every graph of six
  hours did. A larger one is not proposed.
- The search is fast on graphs like the ones it was raced on and not on
  every graph. On a long chain made to hurt it, with a debt from every
  link to one creditor, its time grows with the square of the debts:
  120,000 of them took 20 seconds.
- A debt changed between proposal and approval means proposing again. A
  smaller clearing might still be right for the new debts, but nobody
  would have proven it the most.
- The most is the most *money*. If two clearings cancel as much, which one
  is taken is decided by the search, always the same way, and not by any
  idea of who deserves it more. Each party is in either case worth what it
  was.

## What would change this

Circles that change by a debt at a time and want to be cleared at once
would bring the incremental search back. Debts that differ in who may
settle them, or are worth more to cancel than others, need a price per
debt: the levels still prove the answer, and the search would have to
learn lengths other than one. A frame limit reached in practice would ask
for a clearing in several chains, each fair by itself, which the
decomposition into loops allows.
