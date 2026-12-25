# Netting around loops, raced

Three programs answer the same question about the same debts: how much of
each can be cancelled with nobody bringing money, so that the most is
cancelled. `src/main.rs` runs laicai's search, `lemon.cc` LEMON 1.3.1's
network simplex and cost scaling, `ortools_side.py` OR-tools 9.15.

```sh
pip install ortools duckdb pandas numpy && apt install liblemon-dev
python3 scripts/race-netting/run.py fetch  <dir>   # twenty days
python3 scripts/race-netting/run.py race   <dir>   # needs a machine with nothing else to do
python3 scripts/race-netting/run.py report <dir>
python3 scripts/race-netting/run.py chains <dir>   # how many chains each day's clearing takes

# Two records of real debts, each in a directory of its own
python3 scripts/race-netting/obligations.py bis  <banks>   # a minute
python3 scripts/race-netting/obligations.py xrpl <ledger>  # an hour or two; goes on where it stopped
python3 scripts/race-netting/run.py real <banks or ledger>
```

The debts are USDT and USDC payments on Ethereum, read as if the payer
owed them to the payee. **They were not debts.** What is measured is how
the programs do on graphs of that shape and size, and what share of such a
graph lies on loops. Payments between the same two parties in the same
direction are added up beforehand, for everybody. Amounts are in cents.
Accounts are numbers, and no address leaves the script.

Rules, written before any result:

- The days were drawn by a seeded generator from 22 months and fetched
  after laicai's search and every setting of the others were frozen.
- LEMON and OR-tools are asked both ways, most cancelled and least left
  owed, with every pivot rule and method they document; the settings that
  did best on three other days run here.
- Timed is the way from arrays in memory to the flow on every debt, with
  the building of the graph, on one thread. Ten rounds, taking turns.
- Everybody's total has to be the same number, and laicai's answers have to
  pass the checker.
- The figure for a graph is the median of the fastest other program on
  that graph over laicai's median.
