# Twenty-five ways to make money

The test is in [`PROTOCOL.md`](PROTOCOL.md), pushed before any rule was run
on a day after 2022. What came of it is in
[`docs/BENCHMARKS.md`](../../docs/benchmarks/strategies.md#one-strategy-that-held),
and the raw output in [`docs/bench/strategies`](../../docs/bench/strategies).

```sh
pip install pandas numpy scipy pyarrow duckdb          # and for winner.py: vectorbt bt backtrader
scripts/strategies/fetch.sh data                       # 600 MB, at the revisions the protocol names
scripts/strategies/check.py data                       # no rule uses the future; the sums are right
scripts/strategies/run.py data design out              # the years the rules were chosen on
scripts/strategies/run.py data held-out out            # 2023 to 2026
scripts/strategies/stress.py data                      # the two that passed, looked at again
scripts/strategies/weekdays.py data laicai work w.csv  # both in a real ledger, on every weekday
scripts/strategies/winner.py data laicai work out      # rule 08 against luck, leverage, a second sum and damage
scripts/strategies/others.py data laicai work out                 # the rule that ranked first, in vectorbt
scripts/strategies/rival_nautilus.py data laicai work out newer   # and `standard`; pip install nautilus_trader
scripts/strategies/rival_times.py data laicai work out            # pip install vectorbt[rust]
scripts/strategies/chart.py                            # the pictures, from docs/bench/strategies
```

Each takes a minute or two and about 6 GB, `winner.py` seven minutes. `laicai` is the path of the
binary. `forward.json` is a rule written down for days that have not
happened yet.

`rival_nautilus.py` runs in NautilusTrader. It is independent work, not
affiliated with, endorsed by or supported by Nautech Systems Pty Ltd or the
NautilusTrader project.

The records are Takashi Doyle's Binance futures by the day (CC BY 4.0),
linxy's mirror of Binance's archive (MIT), defeatbeta's Yahoo Finance data
(ODC-By) and Ironflow's outcome fills (CC BY-NC 4.0). None of them is kept
in this repository.
