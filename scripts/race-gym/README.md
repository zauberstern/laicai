# The training ground against others, and against doing nothing

Two experiments on `laicai gym`. Results, and what they do and do not
show, are in `docs/BENCHMARKS.md`.

## How fast agents train

`race.py` lets laicai, JaxMARL-HFT, ABIDES and tradefloor take turns on one
machine without a GPU. What a step is differs, and has to be said:

| | a step of one environment | the market |
|---|---|---|
| laicai | 100 recorded acts, and the agent's orders | eight 15-minute markets of a recorded day; the whole book; every trade and fee booked |
| JaxMARL-HFT | 100 recorded messages, and the agent's orders | the same eight markets; its book starts from ten levels a side and holds 100 orders a side; numbers of 32 bits |
| ABIDES | 40 seconds of market time, in which 98 orders and cancels reach the exchange | its own `rmsc04`, a thousand simulated agents |
| tradefloor | its default step | its own market of one name |

laicai and JaxMARL-HFT also train: the same eight inputs, ten choices,
network, PPO update and settings, from the same file
(`extensions/gym/laicai_gym/ppo.py`). JaxMARL-HFT is compiled whole, as its
own trainer does it. It is made for GPUs, and nothing here says how the two
compare on one.

```sh
git clone https://github.com/vmohl/JaxMARL-HFT    # at c9a6405
export JAXMARL=... ABIDES=... DAY=days/2026-03-07.day LOBSTER=lob
export PY_LAICAI=... PY_JAXMARL=... PY_ABIDES=... PY_TRADEFLOOR=... LAICAI=... PYTHONPATH=extensions/gym
python3 lobster.py $DAY $LOBSTER/rawLOBSTER/BTC/day 8      # the same markets as LOBSTER files
$PY_JAXMARL jaxmarl.py $JAXMARL $LOBSTER check 64 1        # does its book say what the recording says?
python3 race.py scout race.jsonl                           # each side's fastest number of environments
python3 race.py run race.jsonl && python3 race.py table race.jsonl
```

ABIDES (`jpmorganchase/abides-jpmc-public`, at f9cbe51) wants Python 3.9 with the
versions in its `requirements.txt`; ray, which it only registers its
environments with, is replaced by an empty module.

## Whose order went

On the free sample days of futures that
[`race-market`](../race-market/README.md#the-orders-of-a-futures-exchange)
names, and `nq` beside them:

```sh
python3 orders.py gc-mbo-2026-11-09.parquet gold.orders    # needs numpy and pyarrow
laicai gym measure --orders gold.orders --every 200
```

## A market that answers

The rows of six hours come from the same files, as a day for `laicai gym build`.
Sizes are what trades there, so a slower market needs longer steps:

```sh
python3 orders.py es-mbo-2026-11-09.parquet es.orders es.rows 14 20
laicai gym build --rows es.rows --out es.day --cap 1000000 --tick 25
PYTHONPATH=../../extensions/gym python3 impact.py es.rows es.day impact.jsonl --games 20
PYTHONPATH=../../extensions/gym python3 impact.py gc.rows gc.day impact.jsonl --games 20 --tick 10 --steps 5000 10000
```

The S&P day needs 11 GB of memory.

## Whether agents learn anything

```sh
python -m laicai_gym.data days
python learn.py train days nets && python learn.py test days nets learn.jsonl
python learn.py table learn.jsonl
```

The settings, which were chosen on the tuning days, are
`laicai_gym.ppo.TUNED` and `laicai_gym.benchmark.RULES`.

## Whether an agent that starts as the schedule comes to beat it

```sh
python -m laicai_gym.teach ask days asked.npz --seed 1
python teach.py fit days asked.npz nets && python teach.py test days nets teach.jsonl
python teach.py table teach.jsonl
```

`fit` judges two agents at a time, and needs about 5 GB for each. `test`
wants `days/2026-04-10.day` as well (`python -m laicai_gym.data days
2026-04-10`), the one day no agent had been scored on. The rules written
before any score, and what was tried on the tuning days, are in
[the decision](../../docs/decisions/0048-an-agent-starts-as-a-rule.md#what-was-tried-on-the-tuning-days).
`table` takes the file of `learn.py test` as a second argument and then
compares with its PPO networks too.
