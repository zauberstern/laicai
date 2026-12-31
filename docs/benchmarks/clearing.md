# Debts and payments that wait

Cancelling debts around loops, and settling a day with little money.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## Debts around loops

How fast is the most that can be cancelled around loops found, and is it
worth finding? `laicai net` against the two open solvers most people would
reach for: Google's OR-tools 9.15 (min-cost flow, a cost-scaling method)
and LEMON 1.3.1 (network simplex and cost scaling).

**Debts that were not debts.** USDT and USDC payments on Ethereum, each
read as if the payer owed it to the payee. Nobody would have saved the
money below. This measures the shape of a real payment graph and nothing
else; two records of real debts [come after it](#two-records-of-real-debts).
Neither is the invoices of a town's businesses, which nobody publishes as
far as we could find, and those may look different again.

**Method.** The rules were written before there was a solver of ours.
Twenty days were drawn by a seeded generator from January 2024 to October
2025 and fetched after our search and every rival's settings were frozen.
From each day come three graphs: the day, a stretch of a quarter of its
payments in a row and one of a twenty-fourth, called six hours and an hour
here although by the clock they are longer or shorter. Payments
between the same two accounts in the same direction are added up first,
for everybody. The rivals run with the pivot rules and methods that were
fastest on three other days, asked both for the most cancelled and for
the least left. Ten rounds a graph, taking turns, from arrays in memory to
the flow on every debt, one thread, four shared cores of an Intel Xeon at
2.1 GHz. All programs found the same total on all sixty graphs, and all of
laicai's answers passed the checker.

A graph's figure is the median of *whichever rival was fastest on that
graph* over laicai's median. The intervals are 98.33%, for three
comparisons, over days.

| | an hour | six hours | a day |
|---|---:|---:|---:|
| Debts, in the middle | 9,152 | 48,898 | 180,225 |
| laicai | 1.40 ms | 10.8 ms | 70.9 ms |
| LEMON, network simplex, best rule | 3.34 ms | 42.1 ms | 874 ms |
| LEMON, cost scaling | 11.4 ms | 100 ms | 666 ms |
| OR-tools | 11.9 ms | 128 ms | 895 ms |
| **Fastest rival over laicai** | **2.19** | **4.09** | **8.97** |
| 98.33% interval | 1.84 to 2.36 | 3.43 to 4.22 | 8.45 to 9.84 |
| Graphs laicai lost | 0 of 20 | 0 of 20 | 0 of 20 |
| Checking the proof | 0.10 ms | 0.83 ms | 4.16 ms |

These are the figures of a third race, on 31 December 2026 with commit b29b59b, on
a slower machine. The first had 2.16, 3.77 and 8.53, and the second, on the code of
0.2.0, 2.09, 3.78 and 8.51. The runs of the third are in
[`bench/race-netting.jsonl`](../bench/race-netting.jsonl).

**Where laicai loses.** Much of that lead is a step the others leave to
their caller: debts on no loop cannot be cancelled, and laicai drops them
first. Hand the others only the part on loops, with that work done for
them and not counted, and the network simplex is faster on small graphs:

| Given only what is on loops | an hour | six hours | a day |
|---|---:|---:|---:|
| Fastest rival over laicai | **0.59** | **0.76** | 1.72 |
| 98.33% interval | 0.52 to 0.64 | 0.72 to 0.94 | 1.39 to 1.98 |
| Graphs laicai lost | 20 of 20 | 17 of 20 | 0 of 20 |

At those sizes it is a difference of a third of a millisecond, or one and
a half. Somebody who writes C++ and cuts the graph down themselves should
take LEMON for them.

**What it cancels.** The share of everything owed, in the middle of the
twenty days, and what it takes to book it (`run.py worth`):

| | an hour | six hours | a day |
|---|---:|---:|---:|
| Doing nothing | 0% | 0% | 0% |
| Each pair by itself | 18.4% | 22.2% | 27.6% |
| Around loops | **24.1%** | **43.3%** | **61.9%** |
| The same, if everybody who owes more than they are owed brings a tenth of the difference | 36.4% | 54.3% | 69.5% |
| Cash that takes, of everything owed | 3.9% | 2.1% | 1.3% |
| Transfers in one clearing | 2,524 | 21,200 | 109,114 |

The shares swing from day to day: loops cancel between 46% and 85% of a
day, and between 4% and 60% of an hour.

**A chain holds 70,000 transfers, and a clearing may be several.** All
forty of the shorter graphs fit one chain, and five of the twenty whole
days. Until [0049](../decisions/0049-a-large-clearing-is-several-fair-ones.md)
the other fifteen were refused. Now a clearing is split into whole loops,
and every chain of it leaves the book fair (`run.py chains`):

| The twenty days | |
|---|---:|
| Booked, as one chain only | 5 |
| Booked, in chains of whole loops | **20** |
| Chains a day | 2 in the middle, 1 to 5 |
| More transfers than one chain would be, for the fifteen | 2% to 10% |
| Splitting | 18 ms in the middle, 57 ms at most |

The quarter of 18 October 2025, 87,142 debts among 66,968 parties, went
through the binary from files: 0.4 s to take in, 0.5 s to propose, 1.1 s
to approve, sign 14,000 statements and book, each a run of its own that
reads the journal again. The largest of the days, 8 October 2025 with
382,310 debts among 260,997 parties, takes five chains: 1.7 s to take in,
2.4 s to propose and 10.0 s to approve and book, which cancels 43.7 of
56.5 billion dollars. Most of the ten seconds is working the split out
again for each chain.

The rivals in the race are solvers and book nothing, so there is nobody
to compare the booking with. The Cycles protocol settles such loops on a
blockchain; we have not run it.

### Two records of real debts

Fetched after the race and no part of its test (`obligations.py`, then
`run.py real`; the rivals, their settings and the ten rounds are the same).

**What banks in one country are owed by another**, from the Bank for
International Settlements, second quarter of 2026: 211 countries, 2,988
debts, 42.8 trillion dollars. These are totals between countries. No two
banks could cancel them, so the shares say how the debts lie and not what
anybody would save.

**The XRP Ledger**: all 4.2 million open trust lines of one ledger of 25
December 2026, where whoever issued a balance owes it to whoever holds it.
The twelve currency codes with the most lines, 34,191 to 207,494 debts
each. Two issuers' USD are added up as if they were one thing, which can
only make more loops.

| | banks, by country | XRP Ledger, each of twelve |
|---|---:|---:|
| Each pair by itself | 47.7% | under 0.01% |
| Around loops | **56.7%** | **under 0.01%** |
| Fastest rival over laicai, whole graph | 1.31 | 1.09 to 1.80 |
| The same, given only what is on loops | **0.51** | **0.55, 0.84**, 1.03 |

**On the XRP Ledger netting is worth nothing.** A few issuers owe
everybody and hardly anybody owes them, so nine of the twelve have no loop
at all, and the other three (BTC, CNY and USD) next to none. The same will
be true wherever customers hold balances with one house. Netting needs
parties who both owe and are owed. Among the banks most of the gain is
already there pair by pair; loops add nine points.

laicai was the fastest on all thirteen whole graphs, by less than on the
payments, and slower on three of the four that have loops once somebody
has cut them down. Those take a few thousandths of a millisecond on the
XRP Ledger, and 0.16 against 0.08 ms for the banks. (The banks were run again on 31
December 2026 with commit b29b59b, the XRP Ledger was not.)

How the ledger was read was written down first, and changed once, after
the graphs' sizes were seen and before anything was netted: some issuers
hand out up to 10^29 of a thing, and scaling such totals into range
rounded nearly every ordinary debt in four currencies to nothing. Lines
above a trillion units are left out (322 in the twelve).

## What is left after a clearing

The debts between the banks of 211 countries again, [as
above](#two-records-of-real-debts), each with a day of 2026 drawn by a seed,
since the record has none. `--oldest-first` cancelled the same sum, to the
cent, and the debts it cancelled were 168.6 days old on average, by money,
where the plain clearing's were 166.4. That is little: where most debts lie on
one loop only there is hardly a choice. It took 18 ms and the plain one 15.

What was left could be settled in 202 payments instead of 2,359. Fewer than
192 cannot do it, and whether 192 can nobody knows.

If one of the twenty largest debtors then paid nothing, the others lost 0.18
times as much as without the clearing (the middle case; from 0 to 0.94). None
lost more. No country is a party that fails, and nobody's cash is in the record.
([`scripts/race/circle_after.py`](../../scripts/race/circle_after.py),
[results](../bench/circle-after.jsonl))

## A little cash from outside

A cent that Anna pays Ben, who pays Clara with it, is one cent and cancels two
debts. So a lender can do more for a town than the sum they lend, if they
lend it to the right people. [Research on a real clearing
club](../design/0002-sources.md) found that outside cash was about a tenth of the
credit and more than a quarter of what was cancelled. `laicai net --cash-helps --lend` says
whom to lend to.

The same sum twice, on the twenty Ethereum days and the banks' debts: spread
over everybody who owes more than they are owed, in proportion to the
difference, and lent where `laicai` says. What one dollar of it cancels, on top of
what loops cancel without any; the middle day, with the lowest and highest:

| Cash, of everything owed | Spread evenly | Lent where it does the most |
|---|---:|---:|
| 0.01% | 10.5 (7.4 to 13.2) | **18.0** (15.8 to 22.4) |
| 0.1% | 8.0 (6.1 to 9.9) | **13.3** (11.9 to 18.5) |
| 1% | 5.4 (4.8 to 7.1) | **8.5** (6.6 to 10.8) |
| 0.1%, the banks of 211 countries | 3.7 | **4.8** |

No other way to lend the sum cancels more: small cases are tried in every way
there is, and the answer is a clearing itself, with the lender as one more
party. On the days it took between a third of a second and four, beside other work.

These payments were never debts, so nobody would have been let off anything,
and nothing here says whether the lender gets their money back. Whoever is owed the last
debt in a line ends up with the cash.
([`run.py lent`](../../scripts/race-netting/run.py),
[results](../bench/net-lent.json))

## A payment day

How much less money does a house take if payments can wait for each other,
and how long do they wait? First `laicai pay` by itself, then [beside three
other programs](#the-payment-day-raced).

**The payments.** USDT and USDC on Ethereum, on twenty days drawn by a
seeded generator from January 2024 to October 2025. The rules were written
first; two other days were looked at while the house was built. A house is
the 10, 100 or 400 accounts that paid and were paid the most that day, and
its payments are those among them. Nobody here waited or had to: the payers
had the money. What is measured is what the same payments take in a house
where they can wait. They are not a bank's payments, and a bank's may look
different.

**The money.** The *least* is what everybody has to bring for the whole day
to settle in one instant. The *most* is what it takes for no payment to
wait. Between them, everybody brings the least and a share of the
difference. `laicai pay --plan` runs the day at each level.

A house of 400 parties, 10,073 to 93,681 payments a day; the middle day of
twenty, with the lowest and highest in brackets:

| Share of the difference | Money used, of the most | The average dollar waited | Payments that settled at once |
|---:|---:|---:|---:|
| 0% | 73% (38 to 82) | 117 min (58 to 293) | 48% (33 to 65) |
| 10% | 75% (40 to 83) | 97 min (49 to 251) | 62% (45 to 76) |
| 25% | 78% (41 to 86) | 72 min (45 to 205) | 75% (56 to 83) |
| 50% | 82% (44 to 90) | 39 min (24 to 125) | 86% (78 to 91) |
| 75% | 88% (46 to 93) | 28 min (9 to 101) | 94% (90 to 96) |
| 90% | 91% (53 to 96) | 22 min (6 to 96) | 97% (94 to 98) |
| 100% | 100% | 0 | 100% |

At every level on every day, all of it had settled by the end. With 100
parties the least is 76% of the most and the wait 97 minutes; with 10 it is
84% and 21 minutes, and on some of those days there is nothing to save.

**Is it the letting go together, or only the waiting?** The same line, the
same money, but each payment made by itself when its payer has enough. With
the least money 32% of the value (7 to 72) never settles in a house of 400,
and 40% (2 to 83) in one of 100. With half the difference on top it is still
13% and 15%.

**How close to what could be done?** A house settles payments whole, and each
payer's in their sequence. If it could split them it would settle more. How much
more has a ceiling: the most that can be cancelled among everything sent so far
with all the money there has been, as if both had been there at once. `--plan`
works it out for every hour, with a proof that no more is possible. Of the day's value, by noon:

| Share of the difference | Settled, 100 parties | Ceiling | Settled, 400 parties | Ceiling |
|---:|---:|---:|---:|---:|
| 0% | 39.0% | 44.6% | 36.8% | 45.1% |
| 10% | 43.0% | 45.3% | 38.1% | 45.9% |
| 25% | 44.1% | 46.3% | 40.0% | 46.9% |
| 50% | 44.4% | 47.7% | 42.7% | 47.7% |

Each figure is the middle day of twenty. On the middle day a house of 400 with
the least money had settled 83% (52 to 97) of the ceiling, and with half
the difference on top 93% (85 to 99). At no hour of any day did a house settle more than
its ceiling; the file has the figures for noon. So splitting payments, which is what
[Duffie, Singh and Wang](../design/0002-sources.md) propose, has at most that
much to gain here on the middle day, and mostly less the more money there is.

**How fast.** In memory, on one of four shared cores of an Intel Xeon at 2.1
GHz, the middle day of twenty:

| | 10 parties | 100 | 400 |
|---|---:|---:|---:|
| Payments in the day | 503 | 9,664 | 24,994 |
| Which of a whole day's payments can settle, with half the least money | 0.01 ms | 0.21 ms | 0.97 ms |
| Proving it | 0.01 ms | 0.50 ms | 1.58 ms |
| The day one payment at a time, with the least money, payments a second | 318,242 | 116,601 | 27,936 |
| The same with half the difference on top | 435,782 | 426,821 | 343,144 |

One at a time, every payment is booked in double entry and whatever it sets
free is worked out, proved and booked before the next. On the day that was
hardest for it, the house with the least money did 5,617 a second, and the
slowest single payment of all took 5.6 ms. These are single runs of each day
on a shared machine. Through the binary each line is flushed to a cloud disk
before it is answered, and so is a mark of how far the house came: one day of 5,939
lines took 0.75 s, the median of five runs.

`scripts/real/payday.py` fetches the days and repeats all of it; every day's
figures are in [`bench/payday.json`](../bench/payday.json). No address is.

### The payment day, raced

Three open programs untie payments that wait for each other:
[unjam](https://github.com/Fipsicipsi/unjam) (Rust),
[tidelock](https://github.com/iMaNno7/tidelock) (Go) and
[gridlock](https://github.com/vantacorehq/gridlock) (Rust). They got the same
payments and the same money on the same twenty days. Every program that got
through a day gave the same answer for every payment: whether it settled, and
with which one. No program wrote to a disk.

The rules were committed before the race. laicai alone had been timed on these
days before, for the table above. After the race a review found that our driver
asked unjam more often than it had to. It was mended, and laicai, unjam and
tidelock ran all of it again. The figures here are from a third race of all four, on 31
December 2026 with commit b29b59b, on a machine at 2.1 GHz. They moved little.

**One question.** A whole day's payments wait, everybody has half of the
least, and what can settle together does. Milliseconds, the middle day, with
the lowest and highest:

| | 10 parties | 100 | 400 |
|---|---:|---:|---:|
| laicai | 0.009 (0.001 to 0.026) | 0.225 (0.096 to 0.726) | 0.754 (0.400 to 4.774) |
| unjam | 0.015 (0.002 to 0.053) | 0.379 (0.131 to 1.626) | 1.182 (0.496 to 5.703) |
| of which its search | 0.007 | 0.250 | 0.767 |
| tidelock | 0.331 (0.010 to 1.497) | 11.2 (3.1 to 60.8) | 38.1 (11.5 to 161.7) |
| of which its search | 0.047 | 0.863 | 4.667 |
| gridlock | 6.073 on 12 days | gave up | gave up |
| laicai with its proof | 0.021 (0.001 to 0.078) | 0.745 (0.227 to 2.716) | 1.974 (0.876 to 10.005) |

laicai was faster than unjam on 54 of the 60. That is with what unjam does
before it searches, which is to build its own copy of the payments. Its search
alone took less time than laicai's whole answer on 44 of the 60. laicai's proof
is work the others do not do, and with it laicai is behind unjam on 55. tidelock
takes payments in one by one and cannot be asked this question alone, so its
search is the fairer row to look at.

**A day, one payment after another.** After each payment, whatever can settle
does. Here laicai's time includes double entry, a journal in memory and the
proof of every release. Payments a second, the middle day:

| Money | Parties | laicai | unjam | tidelock | gridlock | laicai beside whichever other was fastest that day |
|---|---:|---:|---:|---:|---:|---|
| The least | 10 | 353,186 | 732,011 | 719,635 | 213,470 | 0.40 times as fast (0.20 to 0.66), ahead on 0 of 20 |
| The least | 100 | 123,764 | 55,021 | 57,880 | through no day | 1.73 times as fast (0.68 to 2.42), ahead on 19 of 20 |
| The least | 400 | 29,006 | 8,116 | 11,120 on 19 days | through no day | 2.86 times as fast (1.31 to 4.95), ahead on 20 of 20 |
| Half the difference on top | 10 | 530,838 | 1,919,310 | 1,056,585 | 553,462 | 0.27 times as fast (0.05 to 0.46), ahead on 0 of 20 |
| Half the difference on top | 100 | 466,266 | 265,649 | 250,806 | 15,666 on 8 days | 1.58 times as fast (1.06 to 2.20), ahead on 20 of 20 |
| Half the difference on top | 400 | 352,763 | 37,968 | 87,169 | through no day | 4.03 times as fast (2.46 to 6.53), ahead on 20 of 20 |

In a house of ten laicai lost every day to both unjam and tidelock, and with
half the difference on top about half of the days to gridlock too. There is
little to search for there, and laicai books and proves where the others keep a
balance. From a hundred parties on, the search is what costs, and laicai does
it only among the payments that can have been set free.

The slowest single payment of a day is not where laicai leads either. With the
least money unjam's was shorter on 20, 19 and 12 of the twenty days with 10, 100
and 400 parties, and with half the difference on top on 19, 17 and 4.

unjam answers one question and keeps nothing for the next, so it was not made
to be asked again and again; a small keeper of ours holds the balances and the
queue for it. tidelock lets its user choose how often it searches. Here it was
after every payment, because less often is another question with another answer.
gridlock looks for the settlement worth the most by trying, and stops after a
million steps.

A program had 30 seconds for a day. tidelock ran out of them once, with 400
parties. Each day is the median of three runs, or one if it took more than five
seconds. The machine is shared. Nothing here says
how fast any of them is when it has to survive a loss of power. laicai and
tidelock can write a journal to the disk; it was left out for both. The rules
and drivers are in [`scripts/race-paying`](../../scripts/race-paying/README.md),
and every run is in [`bench/race-paying.json`](../bench/race-paying.json).
