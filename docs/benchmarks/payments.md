# Payments

Shapes among payments, following money, and a statement against a book.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## Shapes in payments, beside IBM's

Before a payment is approved laicai looks for the loops, spreads and
gatherings it completes
([0050](../decisions/0050-a-shape-is-shown-to-the-reviewer.md)). The public
tool for this is the Graph Feature Preprocessor in IBM's Snap ML, so that
is what it is raced against: on speed, and on whether a model finds
laundering any better with one than with the other. The rules for winning
were written down first. The race and the search for laundering are
`scripts/race/shapes.py`; the check of the answers and the bitcoin payments
are `scripts/race/shapes_check.py`.

**Machine.** A shared virtual machine with four cores and 16 GiB, Linux.
Snap ML 1.17.2 has one thread for a payment at a time, two for 128 and four
for 2,048, the fastest of each on payments the race does not use. laicai
uses one core for everything.

**The data.** IBM's AMLworld, HI-Small and LI-Small: 5.1 and 6.9 million
invented payments, of which one in 981 and one in 1,942 is labelled as
laundering (CDLA-Sharing-1.0). And two days of real stablecoin payments on
Ethereum, 2 and 3 June 2025, 961,710 of them, which have no labels and are here for speed. None
of it is in the repository.

**The answers.** A plain telling of the rules in Python, with nothing
shared, gave the same loops, spreads, gatherings, counts, totals, largest
amounts and times for every payment it was asked about: 100,000 in a row of
each dataset, and 48,085 between AMLworld's launderers, where most of its
shapes are. None of these answers was cut short, and Snap ML counted the same
loops for all of them. In the first 100,000 stablecoin payments, where there
is more going on, laicai cut 117 answers short and said so, and the rest were
right. (Snap ML loses loops there while its window would begin before time 0.
Nobody's clock does that, and nothing here is counted from it.)

### One payment at a time

Ten rounds, each on another 20,000 payments, the two in turn. AMLworld has
the windows of IBM's paper, six hours for spreads and a day for the rest;
the stablecoins have twenty minutes for everything.

| 99th percentile | laicai | Snap ML | times as fast | interval | worst round |
|---|---|---|---|---|---|
| HI-Small | 5.2 µs | 2,192 µs | 423 | 288 to 642 | 131 |
| LI-Small | 6.0 µs | 2,890 µs | 479 | 406 to 1,036 | 163 |
| stablecoins | 33.5 µs | 797 µs | 24 | 19 to 32 | 16 |

| median | laicai | Snap ML | times as fast | interval |
|---|---|---|---|---|
| HI-Small | 1.3 µs | 12.4 µs | 10 | 9 to 12 |
| LI-Small | 1.4 µs | 12.6 µs | 9 | 8 to 11 |
| stablecoins | 0.9 µs | 16.6 µs | 19 | 17 to 23 |

Batches are what Snap ML is made for, and laicai has nothing better to do
with one than to take a payment after another. The median batch:

| | laicai | Snap ML | times as fast | interval |
|---|---|---|---|---|
| HI-Small, 128 | 0.19 ms | 10.4 ms | 56 | 48 to 78 |
| HI-Small, 2,048 | 3.1 ms | 80 ms | 26 | 24 to 36 |
| LI-Small, 128 | 0.21 ms | 14.8 ms | 70 | 44 to 95 |
| LI-Small, 2,048 | 3.4 ms | 106 ms | 31 | 22 to 46 |
| stablecoins, 128 | 0.36 ms | 7.0 ms | 20 | 15 to 24 |
| stablecoins, 2,048 | 6.1 ms | 143 ms | 23 | 17 to 32 |

The three intervals in the first table share 95% between them; each is from
20,000 resamples of the rounds. An earlier race, before laicai's figures had
amounts and times, gave 609, 914 and 23 for the first table. The rounds are
in [`bench/race-shapes.jsonl`](../bench/race-shapes.jsonl), and those of the next
part in [`bench/race-shapes-laundering.jsonl`](../bench/race-shapes-laundering.jsonl).

On the code of 0.2.0 two of the three were raced again
([rounds](../bench/campaign/shapes.jsonl)). The stablecoins came out lower, on a
machine that was not quite idle:

| times as fast | HI-Small | stablecoins |
|---|---:|---:|
| one at a time, 99th percentile | 432 (264 to 544) | 18 (11 to 31) |
| one at a time, median | 11 (8 to 12) | 14 (10 to 19) |
| 128, median batch | 64 (47 to 83) | 13 (7 to 20) |
| 2,048, median batch | 29 (26 to 43) | 18 (9 to 25) |
| worst round, 99th percentile | 140 | 9 |

Read it with this:

- laicai is timed inside its process and Snap ML around its call from
  Python, which is its only interface. A call with next to nothing to find
  takes 3.1 µs at the median and 8.5 at the 99th percentile, so that is a
  part of the medians and not of the rest.
- They do not count the same spreads. Snap ML's scatter-gather takes no
  notice of which payment came first and fires on every leg; laicai counts
  what is in order. That is less to report, and less work.
- laicai stops after a bounded amount of work and then says that there may
  be more. It never had to in these 600,000 answers. Over a whole day of
  stablecoin payments, in trial runs, it had to for about a third. Snap ML
  has no such bound, and did not finish there with loops switched on.

### Does it find laundering?

LightGBM on what a payment says of itself, and beside that on each side's
figures. The first three fifths of the payments, in order of time, train it. The
next fifth chooses
among twelve settings and between the windows above and four days for
everything; four days it was, for everybody. The last fifth is the test,
with five seeds.

Snap ML gives times as dates, which a tree trained on earlier days can make
little of. laicai says how long ago, and its figures are divided by one
another before training. On the fifth for choosing, that explained most of
laicai's lead. So there is a second Snap ML in the table, **helped**: its
figures, and the same ages and ratios made of them. It was added after the
first test on HI-Small had been scored, to make it harder for laicai.

| F1 on the last fifth | HI-Small | LI-Small |
|---|---|---|
| neither | 0.277 | 0.138 |
| Snap ML, as it comes | 0.588 | 0.276 |
| Snap ML, helped | 0.535 | 0.303 |
| laicai | **0.704** | **0.357** |
| laicai ahead of Snap ML as it comes by | 0.116 (0.098 to 0.136) | 0.081 (0.049 to 0.115) |
| laicai ahead of Snap ML helped by | 0.169 (0.133 to 0.209) | 0.054 (0.024 to 0.084) |

Those numbers flatter everybody. AMLworld ends with a week of a few hundred
payments, more than half of them laundering, and no bank has such a week.
Without the days of fewer than 10,000 payments:

| F1 without the last days | HI-Small | LI-Small |
|---|---|---|
| neither | 0.164 | 0.076 |
| Snap ML, as it comes | 0.470 | 0.186 |
| Snap ML, helped | 0.528 | 0.216 |
| laicai | **0.566** | **0.245** |
| laicai ahead of Snap ML as it comes by | 0.095 (0.072 to 0.118) | 0.059 (0.024 to 0.094) |
| laicai ahead of Snap ML helped by | 0.038 (0.016 to 0.059) | 0.029 (0.000 to 0.057) |

The second table is the one to believe: laicai's figures are a little better
than Snap ML's well used, and on LI-Small only just. Each interval is from
10,000 resamples of the hours, at 97.5% for two datasets; nothing is taken
off for having several rivals. Snap ML was given batches of 2,048, in which a
payment is told of up to 2,047 later ones. Asked one payment at a time, as
somebody who has to decide would, with the windows of its paper and helped,
it had 0.488 and 0.226 where laicai has 0.566 and 0.245; on LI-Small that is
0.019 apart (-0.010 to 0.047), which says nothing either way.

**Where laicai's figures are no better.** Elliptic is real bitcoin, with
labels. It has no order within its 49 steps, no amounts and no loops, so
little was expected and it decides nothing. On what a transaction says of
itself the trees reach F1 0.734, with laicai's figures 0.739 and with Snap
ML's 0.762. For data without order or amounts Snap ML's figures were the
better ones.

None of this says that laicai finds laundering. It says that a model has a
little more to go on. laicai itself shows a shape to the person who approves
and scores nothing.

## Following money

`laicai trace` says how much of what one account received can have come from
another. No open program we found answers that with a proof, so there is no race
here, only laicai before and after it was made faster.

One day of USDT and USDC on Ethereum (3 June 2025, 463,957 payments among
199,854 accounts), 24 questions drawn by a seed, half of them between two of
the fifty busiest accounts. The day was not looked at while the code was written. Both
builds gave the same bytes.

| | before, median | after, median | times as fast, median | lowest to highest |
|---|---:|---:|---:|---:|
| two busy accounts | 1.49 s | 0.36 s | 3.7 | 1.4 to 8.1 |
| any two | 0.47 s | 0.33 s | 1.4 | 1.4 to 1.8 |

The whole program is timed, and most of what is left is reading the file. On
the day it was tuned on, the slowest question went from 21.3 s to 0.73 s, timed
once.
([`scripts/race/trace.py`](../../scripts/race/trace.py),
[rounds](../bench/race-trace.jsonl))

**Do groups and go-betweens find launderers? No better than counting.** IBM's
AMLworld, HI-Small, has 422,734 accounts, 6,357 of which launder. The lift is
how much more often an account of the kind launders than any account does.

| | accounts | lift | lift of as many accounts with the most partners |
|---|---:|---:|---:|
| in a group | 99,555 | 1.77 | **2.03** |
| go-between | 6,444 | 2.67 | **4.58** |

Whoever wants a list of suspects should count partners. `laicai groups` is for
seeing how a network hangs together. The payments are invented, and on real
ones it may be otherwise. ([`scripts/race/groups.py`](../../scripts/race/groups.py),
[results](../bench/groups-laundering.jsonl))

## Pairing a statement with a book

A hundred invented months, 300 lines each, for which the true pairs are known. Dates
are up to four days apart, and a third of the lines have lost the payee's name,
another third part of it. The others take one line after another and give it
the best that is free.

| Lines paired rightly | the same few amounts again and again | amounts that vary |
|---|---:|---:|
| **laicai**, all lines together | **59.2%** | **99.99%** |
| words first, then the nearest day | 27.1% | 96.85% |
| the nearest day first, then words | 14.3% | 96.85% |
| the nearest day | 10.5% | 96.85% |

With amounts that repeat, laicai was ahead of each of them in all hundred months. It
is still wrong about four lines in ten there, since nobody can tell two equal
amounts apart whose names are gone. That is what `sure` is for. With amounts
that vary, all the others miss is payments that went out together. Of the 8,143 lines it
called sure, 8,129 were right; with amounts that vary, all 27,648 were. We made up these months ourselves, and a bank's
statements will differ from them.
([`scripts/race/pairing.py`](../../scripts/race/pairing.py),
[results](../bench/race-pairing.jsonl))
