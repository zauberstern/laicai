# Twenty-five ways to make money

The test is in [`PROTOCOL.md`](PROTOCOL.md), pushed before any rule was run
on a day after 2022. What came of it is in
[`docs/BENCHMARKS.md`](../../docs/BENCHMARKS.md#twenty-five-strategies-and-what-is-left-of-them),
and the raw output in [`docs/bench/strategies`](../../docs/bench/strategies).

```sh
pip install pandas numpy scipy pyarrow duckdb          # and for race.py: vectorbt bt backtrader
scripts/strategies/fetch.sh data                       # 600 MB, at the revisions the protocol names
scripts/strategies/check.py data                       # no rule uses the future; the sums are right
scripts/strategies/run.py data design out              # the years the rules were chosen on
scripts/strategies/run.py data held-out out            # 2023 to 2026
scripts/strategies/stress.py data                      # the two that passed, looked at again
scripts/strategies/weekdays.py data laicai work w.csv  # both in a real ledger, on every weekday
scripts/strategies/race.py data laicai work 12         # beside three other programs
scripts/strategies/chart.py                            # the two pictures
```

Each takes a minute or two and about 6 GB. `laicai` is the path of the
binary. `forward.json` is a rule written down for days that have not
happened yet.

The records are Takashi Doyle's Binance futures by the day (CC BY 4.0),
linxy's mirror of Binance's archive (MIT), defeatbeta's Yahoo Finance data
(ODC-By) and Ironflow's outcome fills (CC BY-NC 4.0). None of them is kept
in this repository.
