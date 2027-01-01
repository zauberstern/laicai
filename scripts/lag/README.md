# Can Polymarket's lag be caught?

The results are in
[`docs/BENCHMARKS.md`](../../docs/benchmarks/strategies.md#a-slow-market-and-whether-it-can-be-caught),
the test they were held to in [`PROTOCOL.md`](PROTOCOL.md), which was
committed first.

Needs `curl`, and Python with numpy, pandas, scipy, pyarrow and numba. A day
is about 1.2 GB to fetch and is cut to a few hundred; the record is
`Fahri-5/updown-5m-polymarket-raw` on Hugging Face, at a fixed revision. None
of it is in this repository.

```sh
mkdir days
scripts/lag/top.py 2026-12-22 days         # for each day of the protocol
scripts/lag/judge.py days                  # the first rule, with the verdict
scripts/lag/fitted.py days judge           # the second, as fitted.json has it
scripts/lag/trades.py days                 # what other people's trades say
scripts/lag/tape.py days/2026-12-22.npz 22.tape
laicai lag --tape 22.tape --after 110      # the same test, with a ledger
```

`fitted.py days fit` is how `fitted.json` came about, from October and
November alone.

Agents trained on the same days in `laicai gym` have their own test, in
[`GYM.md`](GYM.md), with `gymday.py`, `gymtable.py` and `gymchart.py`.
