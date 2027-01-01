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

**The answer.** laicai takes 0.47 ms for the median client, on four shared
cores in the cloud. SQLite takes 5.3 times as long, DuckDB 30 times,
PostgreSQL 49 times. On the laptop, with an earlier build, it was 0.28 ms and
8, 17 and 33 times. All four return
the same ten issuers with the same amounts for every client; the widest
gap on any line is one cent, which is the databases' floating point.

**The round laicai used to lose.** Before any client can be asked about,
"fund holds fund holds company" has to become "fund holds company". On the
laptop DuckDB did the whole quarter in 0.80 s and laicai in 1.30 s, on one
core of eight. laicai now goes through the graph a level at a time on every
core, with the same result to the bit ([decision
0032](../decisions/0032-where-laicai-still-lost.md)), and takes 0.13 s.

Do not quote the ×13 in the table's last row. There each database writes the result
into an indexed table for the questions that follow, by one plain recursive
query. Given the best of several ways to do it, and nothing to write, DuckDB
takes 384 ms, which is 2.9 times laicai: that race is [the next
section](#funds-that-hold-each-other).

| | laicai | DuckDB | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|
| One client, median | 474 µs | 14.3 ms · ×30.13 (26.29 to 32.68) | 2.49 ms · ×5.25 (4.56 to 5.85) | 23.5 ms · ×49.47 (42.39 to 54.23) |
| One client, 99th percentile | 1.84 ms | 20.3 ms · ×11.03 (8.60 to 12.35) | 10.5 ms · ×5.69 (4.26 to 6.68) | 89.3 ms · ×48.57 (39.14 to 54.91) |
| Flatten the quarter, into a table | 130 ms | 1.65 s · ×12.67 (11.96 to 13.78) | 10.3 s · ×78.77 (73.56 to 93.74) | 24.3 s · ×186.75 (173.17 to 207.49) |

Medians over ten measured rounds, of `e6b6dff`, on 31 December 2026. The run
before, on 0.2.0, had the same three medians within 6%, and nothing on this path became
faster since. A ratio is the other engine's time over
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
| 2025 Q2, as filed | 133 ms | 190 ms · ×1.43 (1.32 to 1.70) | 384 ms · ×2.88 (2.74 to 3.09) | 4.71 s · ×35 (32 to 38) | 8.73 s · ×66 (61 to 70) |
| 2026 Q3, as filed (no ring) | 128 ms | 180 ms · ×1.41 (1.28 to 1.68) | 353 ms · ×2.75 (2.61 to 2.91) | 3.99 s · ×31 (28 to 32) | 7.68 s · ×60 (57 to 66) |
| 30 funds in a ring | 168 ms | 229 ms · ×1.36 | 453 ms · ×2.70 | over 60 s | 12.4 s · ×74 |
| 100 | 300 ms | 393 ms · ×1.31 | 922 ms · ×3.07 | over 60 s | 28.3 s · ×94 |
| 300 | 977 ms | 1.31 s · ×1.34 | 3.67 s · ×3.76 | over 60 s | over 60 s |

Medians of ten interleaved rounds after one thrown away, with 95%
bootstrap intervals, of `e6b6dff` on 31 December 2026. The first two rows were run twice,
because something else was using a core the first time; that run gave ×1.33 and
×1.36 for SciPy. Every difference holds with p below 0.003, exact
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
ring, bringing the graph forward took 74 ms (median) and building it
again 137 ms, and the two were equal in every line. Only one fund is worked out again as a rule; most
of that goes into moving seven million lines along and into the graph's digest.

## Looking through funds

| | size | time | per leaf |
|---|---:|---:|---:|
| One portfolio, as the gateway answers | 21,381 leaves | 0.21 ms | 10 ns |
| Of that, the sum itself | 21,381 leaves | 0.11 ms | 5 ns |
| The sum for one large portfolio | 1,011,381 leaves | 6.6 ms (4.7 to 8.0) | 5 to 8 ns |
| One trade and its reversal, in the view that is kept | 1,000 issuers | 34 µs | 34 ns |
| Building the graph | 4,000 issuers, 23 funds | 1.6 ms | |

On a shared virtual machine with four Xeon cores at 2.8 GHz, 30 December 2026.

The sum walks flat arrays. The view changes a tree for each client, so a trade
costs more per issuer than a new sum and still less in all, and a small cost
model picks between them.

Until that day this page showed 976 million leaves a second. That was a kernel
no command of laicai ran, and what did run was six times slower than what runs
now ([0061](../decisions/0061-one-look-through-and-a-plain-one-to-judge-it.md)).
