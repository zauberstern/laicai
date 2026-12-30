# 0005 · Money as a graph, held against eleven books

*Status: a critique and a design, and all of it is built. What the engine
under it promises is in
[decision 0059](../decisions/0059-one-flow-answers-with-its-proof.md), how
the order book keeps its prices in
[0060](../decisions/0060-the-best-price-is-kept-at-hand.md).*

laicai kept payments, debts, holdings and orders, each of which is a graph,
and asked very little of them as graphs. This page holds it against eleven
books, says what was missing, and designs the twenty changes that were
worth most. A twenty-first and a faster order book came out of the reading
at the end.

## What was read, and how closely

| Book | Read |
|---|---|
| Jungnickel, *Graphs, Networks and Algorithms* (2nd ed.) | Chapters 3 to 15: every definition, theorem and algorithm, not the proofs. Not chapters 1 and 2 |
| Needham and Hodler, *Graph Algorithms* (2019) | Chapters 5 and 6 nearly whole, the rest skimmed |
| Dwivedi and Singh, *Structural Pattern Recognition using Graph Matching* | Chapters 3 and 4 in part, 7 to 9 by paragraph, 5 and 6 in outline |
| Roughgarden, *Algorithms Illuminated*, part 2 (2018) | Skimmed: most of it is in laicai already |
| Erciyes, *Algebraic Graph Algorithms* | Skimmed |
| Zheng, *Accelerating Graph Algorithms* | Skimmed. It is about graphics processors |
| Zhou and Bai, *Low-latency Communication* | The introduction and chapters 8 to 10, skimmed. It is about coding for radio |
| Eguia Moraza, *Rust High Performance* (2018) | Skimmed: most of its advice is about an older compiler |
| Gregg, *Systems Performance* (2nd ed.) | The method lists and chapter 12, on benchmarks |
| Nygard, *Release It!* (2nd ed.) | The rules that close each chapter, and what stands behind those laicai broke |
| Turner and Wunnicke, *Managing the Risks of Payment Systems* (2003) | Chapter 8 with its checklists, and the parts on wire transfers and mistaken orders |

Beside them: Eisenberg and Noe on [who fails with
whom](https://doi.org/10.1287/mnsc.47.2.236.9835) (2001), and Gale's theorem
of 1957 on supply and demand, which Jungnickel gives in section 7.7.

## The critique

**What stood up.** A clearing cancels the most and proves it with a level for
each party, which is the potential of Jungnickel's chapter 10. Loops, spreads
and gatherings were found in a stream of payments faster than by the
published programs. Rings of funds were solved exactly. The journal is
crash-tested, inputs are bounded, and calls to vendors have time limits, as
Nygard asks.

**What did not.**

| The books ask | laicai had |
|---|---|
| How much of this money can have come from there? (max flow, min cut) | Nothing. A payment could be shown to complete a shape, not to carry a sum |
| Which figure would a court use? | Nothing |
| Find a pattern I draw myself (subgraph matching) | Three shapes, built in |
| Who belongs together, and who holds them together? (cores, cut vertices) | Nothing |
| Which line of one list is which of the other? (assignment) | Each line took the nearest that was free, or a person did it |
| Is it the only best answer? | Never said |
| Where must the money be on the day, and why can it not be? (supply and demand) | A sum per client, not per account and day |
| Which debts go first, if several choices cancel as much? | Whichever the search met |
| What is left after the clearing? How few payments settle it? | It stayed as it was, debt by debt |
| One party fails. Who else? (contagion) | It could be closed out. Nobody was told who falls next |
| Do the rates agree with each other? (negative cycles) | Each was read by itself |
| Who controls whom through others? Which one fund is behind a third of it? | Look-through went to the issuers and did not say through whom |
| Wrong beneficiary, wrong amount, the same order twice: the three mistakes the law of payment orders knows | The amount was held to the notice and the account to the one on file. The name was not compared, and nobody noticed a second payment |
| How much can leak before somebody looks? (steady state, bulkheads) | A tool a vendor was allowed was a way out with no limit |
| Why is it not twice as fast? Did it even happen? (benchmark checklist) | Load figures without intervals, from clients that waited for each other. A table that said nothing came near laicai's order book, which had been raced against two others |

The last line is the one that hurt. See [below](#what-it-came-to).

## One engine

Six of the questions are one question: send so much through a network, each
way with a limit and a price, as cheaply as possible. `laicai_lens::flow`
answers it in whole numbers. What it returns is a flow and a level for every
place, and `verify` reads both in one pass and accepts nothing that is not the
best. So neither tracing, nor pairing, nor paying bills has to be believed.
The clearing keeps its own solver, which is made for loops.

A question that has no answer gets its reason from the same proof: the levels
split the network where the money cannot get across, and what lies on the
near side are the bills that nobody can pay.

## The twenty

**Following money**

1. **`trace`: the least and the most** that can have come from one account to
   another, in the order the payments were made. The most is given with the
   payments that it cannot get past.
2. **First in, first out,** the rule many courts use, as a third figure, and
   the shortest way the money can have gone.
3. **Watched accounts.** The office lists accounts that were frozen or warned
   of. Whoever approves a payment sees how much of it can have come from one.
4. **`shapes --pattern`:** draw a pattern in a file and have it found in a
   stream.
5. **Groups** of accounts that keep each other busy (k-cores).
6. **Go-betweens,** without whom two parts would have nothing to do with each
   other (cut vertices).

**Statements and bills**

7. **`pair`: a statement against the book, all lines weighed together.** A
   pair is called sure only if it rests on no guess.
8. **One line that is several,** given only if one set of lines adds up to it.
9. **The account holder's name** on a notice beside the name on file, as
   European banks now compare them.
10. **`fund`: which account pays which bill,** on which day, for the least.
11. **What stands in the way** if it cannot be done: those bills, what they
    need, and what can reach them.

**Debts**

12. **The oldest first** (`net --oldest-first`), without cancelling a cent
    less.
13. **Settling the rest** in the fewest payments (`net --settle`).
14. **If somebody fails** (`net --if-fails`): who cannot pay then, and what is
    lost.

**Holdings**

15. **Rates that contradict each other,** found by `check-office`.
16. **`owners`:** who controls whom, through any number of others.
17. **`leans`:** how much of a client's money is behind one fund.

**The server**

18. **Load figures one can lean on:** calls that come when they are due
    whether or not the last was answered, and an interval for each quantile.
19. **`bytes_a_day`:** how much a vendor's server is sent for one client before a person has
    read it.
20. **Tracing made quick:** it looks only where money can flow.

## And two more

21. **Paid already?** Whoever approves a call sees each payment of the same
    amount to the same holding, booked or waiting. A
    reminder of a call reads like another call.

**A faster order book.** The best price is kept by itself instead of in the
tree with the others, and an order is matched in one walk instead of a walk
to plan it and a walk to do it.

## Set aside

| | Why not |
|---|---|
| Ranking accounts (PageRank and its kin) | A score that nobody can check. The reviewer needs the payments, not a number |
| Communities by label propagation or modularity | The answer depends on the order of the input |
| Inexact matching of patterns, by edit distance | It finds what is similar, and someone has to say how similar. A second pattern says it better |
| Learned embeddings | A model's opinion where a proof can be had |
| Shortest paths, spanning trees, colourings, Euler tours | Nothing laicai is asked has that form. The shortest way is in `trace` |
| Fees that do not grow with the amount, in `fund` | Then it is a hard problem, and the plan could not be proved cheapest in time |
| The fewest payments for any number of parties | Hard as well. Exact for up to twenty that remain after equal and opposite sums are paired off, and a bound beyond |
| Graphics processors, sparse matrices | The graphs of an office fit in a cache, and those of a market arrive one payment at a time |
| Coding theory for short messages | laicai has no radio |
| Fat link-time optimisation, tuned memory allocation | Tried or read about: nothing, or a dependency for a few percent |
| Prices of the order book in one array with their places noted | Tried: a tenth faster on futures and slower on prediction markets |
| A circuit breaker for vendors | A vendor that fails is asked once per call with a time limit, and delays only who called it. A breaker would add a state to explain |
| A warning when an amount is unusual for a payee | The amount is held to the notice and to what was committed. What is usual for a fund that calls when it buys is not known |
| One limit for several parties that belong together, in `pay` | Then there is no one greatest set of payments to let go, see [0004](0004-moving-money.md) |

## What it does not do

- `trace` says what can have happened, never what did. Between the least and
  the most the payments themselves do not tell.
- Groups and go-betweens describe a network and accuse nobody. On payments
  whose launderers are known they find them no better than counting partners
  does.
- A sure pair is one that no other pairing of as many lines goes without, or that
  has words in common that no other line it could be has. If a bank writes a wrong amount, a
  sure pair can be wrong.
- `fund` believes the balances and days it is told.
- Who fails with whom is worked out from debts in this circle and just enough money
  for each party to pay while the others do, and what is given on top. What they owe elsewhere it cannot know.
- The twenty-first change sees what the client's own books have. A call paid
  by somebody else is not there.

## What it came to

- **Pairing a statement with a book** is the clearest gain: 59% of the lines found on
  the made-up books, where the best simple rule finds 27%.
- **Tracing** answers in the median 3.7 times as fast on busy accounts since the graph
  is cut down first.
- **Groups were a disappointment.** On payments whose launderers are known they
  are worse than counting an account's partners. They stay as a description, and
  say so.
- **The order book** is 1.2 to 2.6 times as fast as before, and ahead of seven
  others on all 75 sessions of a new race. The race also ended two claims: the
  next order book is 1.6 times slower and not 21, and `exchange-core` 0.6.0 with
  its new pipeline settles as fast as laicai, and futures 1.8 times as fast.

The measurements: [BENCHMARKS](../benchmarks/payments.md#following-money), and
[the race](../benchmarks/market.md#seventy-five-sessions-nobody-had-raced).

**What comes next** is that gap on futures. Nearly all of the time of an order there
goes to the ledger, on the one thread that has the instrument. Matching on one
thread and booking on another is the change to try.
