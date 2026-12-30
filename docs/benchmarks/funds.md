# Looking through funds

What a client owns inside their funds' funds, on every fund filing in
America.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## Beside other engines

Here laicai is timed against DuckDB, SQLite and PostgreSQL, on data none of us made up.
`scripts/real/bench.sh` downloads it, runs all of it in under an hour and
rewrites [`bench/real.json`](../bench/real.json).

![What one client waits for](../bench/real-ask.svg)

**The data.** The SEC's Form N-PORT for the second quarter of 2025:
12,921 funds reporting 2,690,319 long dollar holdings in 654,440
issuers, with 18,055 places where one fund holds another. On top of the
real funds sit a thousand invented clients, each holding between five
and forty of them.

**The question.** For each client, one at a time: the ten issuers you
hold most of, looking through every fund to the bottom. It is the
question a portal asks when a client opens it.

**The answer.** laicai takes 0.49 ms for the median client, on four shared
cores in the cloud. SQLite takes 4.9 times as long, DuckDB 29 times,
PostgreSQL 47 times. On the laptop, with an earlier build, it was 0.28 ms and
8, 17 and 33 times. All four return
the same ten issuers with the same amounts for every client; the widest
gap on any line is one cent, which is the databases' floating point.

**The round laicai used to lose.** Before any client can be asked about,
"fund holds fund holds company" has to become "fund holds company". On the
laptop DuckDB did the whole quarter in 0.80 s and laicai in 1.30 s, on one
core of eight. laicai now goes through the graph a level at a time on every
core, with the same result to the bit ([decision
0032](../decisions/0032-where-laicai-still-lost.md)), and takes 0.12 s.

Do not quote the ×13 in the table's last row. There each database writes the result
into an indexed table for the questions that follow, by one plain recursive
query. Given the best of several ways to do it, and nothing to write, DuckDB
takes 341 ms, which is 2.6 times laicai: that race is [the next
section](#funds-that-hold-each-other).

| | laicai | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|
| One client, median | 489 µs | 14.3 ms · ×29.19 (23.34 to 31.54) | 2.39 ms · ×4.89 (3.95 to 7.01) | 23.2 ms · ×47.35 (37.73 to 52.21) |
| One client, 99th percentile | 2.02 ms | 19.2 ms · ×9.48 (8.11 to 10.83) | 9.26 ms · ×4.57 (3.81 to 6.63) | 88.4 ms · ×43.69 (37.17 to 50.26) |
| Flatten the quarter, into a table | 124 ms | 1.63 s · ×13.11 (11.59 to 13.86) | 11.3 s · ×91.24 (72.74 to 110.92) | 25.1 s · ×202.51 (175.43 to 220.98) |

Medians over ten measured rounds. A ratio is the other engine's time over
laicai's, with the 95% interval of that ratio from ten thousand bootstrap
resamples of the rounds. Every comparison separates completely: no round
of one engine overlaps any round of the other, which for ten rounds a
side is p = 0.00001 on a Mann-Whitney test.

**Kept fair.** Every engine reads the same integers: weights are parts
per billion before any of them opens a file. Each database gets the
query a careful engineer would write, a recursive common table
expression into an indexed table and then a prepared statement per
client; DuckDB runs on every core and PostgreSQL has two gigabytes of
shared buffers. Rounds are interleaved, engine after engine, so that
whatever else the machine was doing fell on all of them, and the first
round is thrown away. The answers are compared, and a fast wrong one
would have been thrown out.

**Not claimed.** These are not wealth platforms, which are closed and
publish nothing that can be rerun; they are the open engines such
platforms are built on. They are general and laicai is not: a database
that did only this could do it as fast. And the machine was shared,
which the intervals are honest about and the levels are not.

**What the filings found.** Two funds in the quarter own each other.
This page used to say that no finite look-through exists for that. It was
wrong: there is one, and the next section is about finding it. laicai
then refused the graph. For this race, whose queries follow every path to
its end, the smaller of the two stakes is left out. And the kernel that
reads an accumulator as wide as the graph, fine for four thousand
issuers, would have read 654,440 slots for a client who reaches a few
thousand; the one measured here reads only what a portfolio reaches.

## Funds that hold each other

![Looking through every fund](../bench/rings.svg)

In 24 of the 28 quarters of fund filings from 2019 Q4 to 2026 Q3, some
funds hold each other: two, three or four at a time. What each of them holds in
the end is the solution of a small linear system, and laicai solves it
exactly ([decision 0045](../decisions/0045-a-ring-of-funds-is-solved.md)).
`scripts/real/rings.sh` downloads the filings, checks and races, and
writes [`bench/rings.json`](../bench/rings.json). The rules for winning were
written before the code, and laicai was tuned on 2025 Q2 alone.

**Exact.** A second program sharing no code, in Python with fractions,
worked out every line of all 28 quarters: 199,120,188 lines, and none
differs. Nor does any with a ring of 2, 3, 10, 30, 100 or 300 funds
planted in 2025 Q2.

**The race** is from filings in memory to what every fund holds in the
end, rings included, on four shared cores. A path round a ring has no end, so the
databases follow each until less than 10⁻¹⁰ is left on it, and so does
SciPy. Each engine had two to four ways to do it, and runs its fastest.

| | laicai | SciPy | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| 2025 Q2, as filed | 129 ms | 168 ms · ×1.30 (1.20 to 1.38) | 341 ms · ×2.64 (2.39 to 2.92) | 3.70 s · ×29 (27 to 31) | 7.46 s · ×58 (53 to 62) |
| 2026 Q3, as filed (no ring) | 122 ms | 174 ms · ×1.43 (1.31 to 1.59) | 346 ms · ×2.84 (2.59 to 3.04) | 3.50 s · ×29 (28 to 30) | 6.65 s · ×55 (54 to 57) |
| 30 funds in a ring | 197 ms | 248 ms · ×1.26 | 474 ms · ×2.41 | over 60 s | 13.4 s · ×68 |
| 100 | 295 ms | 329 ms · ×1.12 | 930 ms · ×3.16 | over 60 s | 25.9 s · ×88 |
| 300 | 860 ms | 1.06 s · ×1.24 | 3.37 s · ×3.92 | over 60 s | over 60 s |

Medians of ten interleaved rounds after one thrown away, with 95%
bootstrap intervals. Every difference holds with p below 0.003, exact
Mann-Whitney, corrected (Holm) for all 32 comparisons. On both quarters
no round of a rival overlaps one of laicai's.

**Where laicai loses.**

- *On one core SciPy is faster,* by about 6% (some 176 ms to 188 ms in ten runs each).
  laicai uses all four and SciPy cannot.
- *The others are nearer the answer with no rounding at all.* laicai rounds each
  fund to whole parts per billion before the funds that hold it, so that
  each adds to exactly one. Its furthest line is 1.2 parts per billion from the
  unrounded answer; theirs, which stop early, are within 0.2. A fund's lines in
  them come to up to 2 parts per billion too little, and laicai's to
  exactly one.
- *2026 Q3 has no ring,* so of the two quarters that decide only one
  shows a ring being solved.

**What did not get slower.** Against the version before rings, on 2025 Q2
with its ring cut, by turns, 40 rounds each: 107 ms and 381 ms, a
ratio of 0.28 (0.27 to 0.29).

**One filing corrected.** For 200 funds drawn at random and both in the
ring, bringing the graph forward took 77 ms (median) and building it
again 144 ms, and the two were equal in every line. Only one fund is worked out again as a rule; most
of that goes into moving seven million lines along and into the graph's digest.

## Looking through funds

![Look-through cost per leaf](../bench/lens-scale.svg)

| | size | time | rate |
|---|---:|---:|---:|
| Full recomputation, one portfolio | 21,381 leaves | 25 µs | 856 M leaves/s |
| Full recomputation, one large portfolio | 1,011,381 leaves | 1.04 ms | 976 M leaves/s |
| One trade and its reversal, incrementally | 1,000 issuer updates | 27 µs | 37 M updates/s |
| Building the graph | 4,000 issuers, 23 funds | 4.4 ms | |

The cost per leaf is flat at about a nanosecond from twenty thousand
leaves to a million, which is what a single pass over flat arrays
should do.

![Vector kernel against the scalar kernel](../bench/lens-vector.svg)
![4,096 portfolios across cores](../bench/lens-cores.svg)

The vector kernel, which lays portfolios that hold the same instruments
side by side, is 12 to 25 per cent faster than the scalar one, not the
several times its name might suggest: the scalar loop was already one
the compiler vectorises. Across cores, 4,096 portfolios go 3.6 times
faster on the four fast cores and 4.7 times on all eight, the four slow
ones adding what slow cores add. Both kernels and every thread count
produce the same bytes, and a test holds them to it.

**The incremental view is slower per element than the full kernel.**
The kernel walks a flat array; the incremental view updates per-client
maps. For one large client a full recomputation competes with a delta,
and the planner's cost model knows it.
