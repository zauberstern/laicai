# What still pays on Polymarket's five-minute markets?

The test is in [`PROTOCOL.md`](PROTOCOL.md), committed before any resting
order was replayed. What came of it is in
[`docs/BENCHMARKS.md`](../../docs/benchmarks/strategies.md#what-else-was-tried-on-the-days-since).
The days are those `scripts/lag/top.py` writes.

```sh
scripts/edge/rest.py days 2026-12-14 ... 2026-12-22     # resting orders, the rules in exploring.json
scripts/edge/late.py days 2026-12-14 ... 2026-12-22     # buying the dearer share, exploring-late.json
scripts/edge/takers.py days 2026-12-14 ... 2026-12-22   # what everybody's taker trades made
```

`RULES=file.json` runs other rules. `frozen.json` holds the rules carried to
the held-out days; it is empty, because none earned it. A day needs about
3 GB of memory in `rest.py`, so `WORKERS=2` on a small machine.
