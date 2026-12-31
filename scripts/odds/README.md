# Are Polymarket's prices fair?

The test is in [`PROTOCOL.md`](PROTOCOL.md), committed before the record
was read, and `frozen.json` was pushed before October was. What came of it
is in [`docs/BENCHMARKS.md`](../../docs/benchmarks/strategies.md#and-on-every-other-market).

```sh
scripts/odds/cut.py 2026_04_03 sums      # one day of the record, cut down to sums; 269 days, 10.6 GB to fetch
scripts/odds/fair.py sums design         # the tables of April to September
scripts/odds/fair.py sums try rules.json # candidate rules, on those months only
scripts/odds/fair.py sums judge          # frozen.json on the held-out months, once
scripts/odds/chart.py                    # docs/bench/odds-fair.svg
```

The record is `TimeSeventeen/Polymarket-v2` at revision
`62cc8c79ff5990703f1f02999ed88c48df1c108b`, under CC BY-NC 4.0, so nothing
of it but sums is kept in this repository. `fair.py` wants about 8 GB.

## Do prices that belong together contradict each other?

`together.py` puts two months of Hyperliquid's outcome markets through `laicai
odds`, a picture a minute. The rules are at its top, the figures in
[`docs/bench/together.json`](../../docs/bench/together.json) and what they say on
[the page](../../docs/benchmarks/strategies.md#bets-that-belong-together).

```sh
scripts/odds/together.py fetch <dir>   # 226 MB
scripts/odds/together.py run <dir>     # two minutes
```
