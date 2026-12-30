# 0049: A large clearing is several chains, each of whole loops

Status: accepted (2026-12-25), and built.

A clearing was one chain, and a chain is one frame of the journal: 70,000
transfers. Of twenty real days of payments read as debts, fifteen cleared
to more than that and were refused
([0047](0047-a-clearing-carries-its-proof.md)). Where clearing is run for
real it is run on everything at once. Slovenia's public service has
cleared its companies' invoices on one day a month since the early
1990s, and 14,000 companies took part in 2012. A clearing that only works
while the circle is small is a demonstration.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| A longer frame in the journal | Nothing here would change | Every reader of every journal pays for the largest thing anybody ever writes, and there is always a larger clearing | No |
| Clear the strongly connected parts one by one | Each is fair by itself, and no debt is in two | On real graphs nearly everything that cancels is in one giant part | No |
| Cut the list of transfers wherever it gets long | Trivial | A book between two such chains has taken from some what it has not yet given others. A crash there leaves it wrong | No |
| Record the chains in the journal as one group that takes effect together | Whole or not at all, as before | A new kind of record in the journal for every reader to know, to save a state that is already fair | No |
| **Split the clearing into whole loops and fill chains with them** | A loop moves nobody, so neither does a chain of loops. The book is fair after each | A debt on loops in two chains is settled twice in part, which is more transfers | **Yes** |

## How it is held

What a clearing cancels is a circulation, and cash that somebody brings
runs through the circle to whoever is paid; with the world outside as one
more party that is a circulation too. A circulation is a sum of loops
(Ahuja, Magnanti and Orlin, *Network Flows*, theorem 3.5), and
`netting::split` takes them off one at a time along a walk, as the proof
does. A clearing that fits one chain as it is stays one, and nobody
walks. Otherwise it puts the loops into parts of no more than 70,000 transfers, counting a
transfer to settle what a part cancels of a debt, one more to reserve what
is left, and one for every party to set its sides off.

A part is a clearing by itself: every party is let off in it exactly what
it lets others off and pays. The chains are booked in sequence. After any
of them nobody is worth more or less than before, both sides of everybody
stand at nought, and what is left of a debt has its number and its date.
The same clearing is always split the same way, so nothing about the
chains has to be written down beside the approval: a run that dies
between two of them is taken up by the next, which sees how many the book
has and books the others.

The proof is of the whole and not of a part. A person approves the whole;
a part is only how it is written. What the debts have to be before each
chain follows from the proposal and the chains before it, and a chain is
not built on anything else. So a debt that changes after the first chain
stops the clearing there, where it is fair, and it does not go on from
debts it was never worked out for.

The first chain has the ids a clearing always had, so a journal written
before this decision reads as it did. A later chain has the clearing's
digest plus its own number in its ids, and counts its transfers from one:
only a clearing's very first transfer is number nought, which is how the
book counts clearings. A clearing is at most 256 chains, 17.9 million
transfers.

A loop is weighed as if it were booked alone, where what it leaves of a
debt has to be reserved again. So in a clearing of several chains, one
loop through more than 23,333 parties that cancels only a part of each
debt is not booked, and such a clearing is not proposed, although other
loops might have completed those debts in the same chain. None of the
real days has a loop of a tenth of that.

## What it costs

- Whole or not at all is now true of a chain and not of a clearing. In
  between the book is fair and the clearing is unfinished. Nothing else
  can be proposed or approved meanwhile, and every run of `laicai net`
  finishes it before it does anything else.
- More transfers. The fifteen real days that need more than one chain
  take two to five, and 2% to 10% more transfers than one chain would.
- Splitting walks every loop: 13 to 104 ms for those days, on top of 56 ms
  to solve one. The approval works the split out again for every chain,
  which is what makes a day of 382,310 debts take ten seconds to approve
  and book.
- The walk is as long as all loops together, and that can be the number
  of loops times the number of parties. A ring of 20,000 parties closed by
  20,000 debts of one, made to hurt it, takes 2.1 seconds to split where
  the real days take a twentieth of one. It ends, and it is slow, as the
  search is on the graph made to hurt that
  ([0047](0047-a-clearing-carries-its-proof.md)). A circle that takes
  debts from strangers should bound what it takes.
- Which loops go into which chain is decided by the walk, always the same
  way, and means nothing. A reader of the journal should not look for a
  reason in it.

## What stands between this and a real circle

Read with the question of what those who run clearings had to solve that
laicai has not. In the order it would bite:

1. **Who says a debt is owed.** A file of debts is taken on the word of
   whoever holds the token. In Slovenia the debtor reports what it owes; in
   the Cycles protocol the debtor signs each obligation and the creditor
   says how it wants to be paid (Cycles, 2025). A debt that
   only its creditor claims is how fraud would start. This needs parties
   with keys of their own, which is a change to who holds capabilities,
   and so a decision for people.
2. **Whether set-off binds.** Cancelling a debt against one owed to
   somebody else is not set-off between two parties in law. Those who do
   it have every member sign a cover contract first (Informal Systems cite
   the UNIDROIT Principles, chapter 8), and insolvency limits it. laicai
   can keep the signed statement of each party; it cannot make it binding.
3. **Who takes part.** Fleischman, Dini and Littera (2020) find that
   clearing alone removes about a quarter of what a network owes itself
   and about half with a little credit, and that it needs something like
   two in five companies of an economy to take part. Slovenia has 1% of
   its companies in ordinary years. On Italian invoices of one month, a
   tenth of the debt lies on loops. On the XRP Ledger almost none does
   ([benchmarks](../benchmarks/clearing.md#two-records-of-real-debts)). A family's
   own companies and funds, which owe each other all the time and all take
   part, are where this pays first.
4. **Which debt goes first.** The most money is cancelled; among equal
   answers the search decides. People would want the oldest invoice, or
   the one that is overdue, to go first. The levels still prove such an
   answer, and the search would need a price for each debt.
5. **What the others may see.** A party's statement shows only its own
   debts, but whoever runs the clearing sees all of them. Bottazzi, Ngo
   and Tsutsumi (2024) run a network simplex under multi-party
   computation, and report that privacy is paid for with a worse answer.

## What would change this

A journal that can take a group of frames as one would make a clearing
whole or not at all again, and this decision would shrink to a limit
nobody reaches.

## Sources

- R. K. Ahuja, T. L. Magnanti, J. B. Orlin, *Network Flows* (1993),
  section 3.5.
- T. Fleischman, P. Dini, G. Littera,
  [Liquidity-Saving through Obligation-Clearing and Mutual Credit](https://www.mdpi.com/1911-8074/13/12/295),
  *Journal of Risk and Financial Management* 13 (2020).
- [Cycles Protocol: A Peer-to-Peer Electronic Clearing System](https://arxiv.org/abs/2507.22309) (2025).
- E. Bottazzi, C. N. Ngo, M. Tsutsumi,
  [Multilateral Trade Credit Set-off in MPC via Graph Anonymization and Network Simplex](https://eprint.iacr.org/2024/2037) (2024).
- M. D'Errico, T. Roukny,
  [Compressing Over-the-Counter Markets](https://arxiv.org/abs/1705.07155) (2017),
  for what netting does to derivatives and where it needs new
  counterparties.
- Informal Systems, [Collaborative Finance: questions and answers](https://cofi.informal.systems/FAQ).
