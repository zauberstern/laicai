# Rules of the campaign before 0.2.0, written 2026-12-25 15:14 UTC, before any run

- Code: main after pull request 35; the market races start on a0640c6, whose
  engine is the same. If anything in core, book or market changes, they start over.
- Machine: 4 cores Xeon 2.3 GHz (cloud), Linux, 15 GB. One race at a time, nothing else
  that uses a core beside it.
- Market: every one of the 268 days/sessions of the six records, the same
  engines and versions as before. Settled engines five rounds, matching engines three,
  first thrown away, median of the rest per day, all days added up; Wilcoxon over days, Holm.
  lobster on Hyperliquid's fills: one round, 180 s limit a day, as before.
- Every engine must give the digest the days had when first published.
- Whatever comes out is published, also where laicai loses. No day is left out
  and no engine option is changed after seeing a number. The headline for the settled market is the
  16,384-order round, on all records, named beside every figure.
- 16:35 UTC: Polymarket's largest day (2026-03-23) had been cut at 10M orders by my conversion; its runs are thrown away and the whole day (10,656,304) is raced again after the others, same rules.
- 16:40 UTC: a file pattern left out nine of the 18 days of Polymarket's second exchange; they run after the others, same rules.
- 2026-12-26: the machine restarted overnight while the funds were raced; that
  race started over and nothing of the first half is used. IBM's Snap ML on
  stablecoins had run out of memory on sixty days of payments, because it was given
  all of them by mistake; it ran on the two days BENCHMARKS.md names. Pictures for this page were being drawn
  during that one run.
- 2026-12-26: the simulator, `laicai sim --seed N` for N from 1 to 5000, 500 steps
  each: 6,165,787 tool calls, 85,964 disk faults, 0 violations.

# The simulator again on 0.4.0, 2027-01-01

`laicai sim --seed N` for N from 1 to 5000, 500 steps each, with the code of the tag
v0.4.0 (`66c6b20`), on four cloud cores: 6,777,056 tool calls, 86,261 disk faults, 0 violations,
53 promises watched. The machine was stopped several times on the way; what had no line yet was
run afterwards, and a seed does the same whenever it runs.
