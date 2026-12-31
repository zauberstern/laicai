# A training ground for trading agents

Agents learn to trade among the orders of a recorded day. Their orders
wait in laicai's own order book behind the ones that were there first,
and every trade and every fee is a booking. The work is done by
`laicai gym serve`; this package talks to it and makes it an environment
for Python.

```sh
cargo build --release -p laicai
export LAICAI=$PWD/target/release/laicai
pip install ./extensions/gym[data,gym,ppo]
python -m laicai_gym.data days 2026-03-07          # fetches and makes one day
```

```python
from laicai_gym.envs import make, Games

env = make("maker", ["days/2026-03-07.day"])       # a gymnasium.Env
features, book = env.reset(seed=1)
features, reward, over, _, book = env.step([3, 3])  # wait at both best prices

many = Games("execution", ["days/2026-03-07.day"], games=64, threads=4)
```

`book` is what the server says, in whole numbers: prices in thousandths of
a dollar, sizes in hundredths of a share.

## The two tasks

| | `maker` | `execution` |
|---|---|---|
| Lasts | 300 steps of a second | 120 steps of a second |
| Has to | earn, holding at most 500 shares either way | buy or sell 1,000 shares |
| Chooses | for each side: nothing, or 100 shares two cents behind the best price, one behind, at it, or one better | nothing; wait one cent behind, at, or one better; take 50, 100, 200 or 400 |
| Score | cash at the end, everything closed | cash against the middle price on arrival |

Takers pay 0.07 x price x (1 - price) a share, makers nothing. At the end
what is open is closed in the same order book, at what that costs.

`Games` and `make` take the server's flags as keywords, so another pace,
fee or limit is `Games("maker", days, step_ms=250, taker_fee=0)`. A task of
your own is a subclass of `laicai_gym.tasks.Task`.

## The benchmark

```sh
python -m laicai_gym.data days                      # all 29 days, about 7 GB to download
python -m laicai_gym.benchmark days execution twap patient
python -m laicai_gym.ppo days execution --seed 0 --out net.npz
```

`laicai_gym.benchmark.SPLITS` names the days: six to train on, three to
choose settings on, and twenty to be scored on once. In every market of a
day every agent plays the same games from the same moment. An agent is
anything that is called with what the server says, the places of its
columns and the features, and returns a row of choices a game. How PPO and
the simple rules came out is in
[`docs/BENCHMARKS.md`](../../docs/benchmarks/gym.md#a-training-ground-for-agents).

## An agent that starts as a rule

```sh
python -m laicai_gym.teach ask days asked.npz --seed 1         # 27 minutes on four cores
python -m laicai_gym.teach fit days asked.npz --seed 0 --out ahead-0.npz
```

A game replays to the byte, so a game can be asked what another choice
would have ended with. `ask` replays 9,600 games that TWAP plays on the
training days, and at four moments of each tries every choice once, TWAP
playing on after it. `fit` has networks learn what each choice is worth
and makes an agent that plays as TWAP, except where another choice is
said to be worth $2 more. The agent is then judged against TWAP on the
same games of the tuning days and kept only if it is surely better; if
not, what `laicai_gym.teach.load` gives back plays as TWAP.

```python
from laicai_gym.teach import Paced, asked, load
from laicai_gym.tasks import Twap

shown, gained, played = asked(Paced(), ["days/2026-03-07.day"], Twap(), games=24)
agent = load("ahead-0.npz", Twap())     # .kept, .gain, .surely; plays with benchmark.play(Paced(), ...)
```

`gained[game, moment, choice]` is in dollars, and for the rule's own
choice it is exactly zero. Any rule and any task with one choice a step
will do. Such an agent ties TWAP on the test days and does not beat it.

## A slow market

`laicai_gym.lag` is a third task, on other days: Polymarket's five-minute
Bitcoin markets with Binance's price among what the agent sees, the venue's
hold on an order, and half a minute to trade 20 shares after Bitcoin has
moved. The days are made by `scripts/lag/gymday.py`. How its agents were
judged, and that only those taught a rule first made money, and only on
the days before the venue changed its engine, is in
[`scripts/lag/GYM.md`](../../scripts/lag/GYM.md).

## With OpenEnv

```sh
pip install ./extensions/gym[openenv,gym]
LAICAI_GYM_TASK=execution LAICAI_GYM_DAYS=days uvicorn laicai_gym.openenv:app
```

Every session has its own game. An action is `{"choice": [3]}`.

## A run that can be shown

With `record="run.record"` every request is written down before it is
played. A server that was killed goes on from its record, and

```sh
laicai gym check --record run.record --day days/2026-03-07.day
```

plays it all again and says how each game ended and what its book
digests to. It also says how many games were started. If that is more
than ended, whoever shows the record has not shown how the rest went.

## What it is not

The recorded orders do not react to an agent. Whoever would have cancelled
on seeing its order does not, so what an agent earns here is not what it
would have earned. `Server(days, impact=20_000, impact_fades=60_000)` has them
answer by [one plain rule](../../docs/benchmarks/gym.md#a-market-that-answers): the
price moves one tick when agents have bought 200, two when 800 and ten when
20,000. The source's own clocks disagree a little, too: about
an eighth of what was traded meets, in a game, an order at a better price
that the source had not yet reported gone, and 7% finds nobody at all.
The days are fifteen-minute bitcoin markets of one
venue in two months of 2026.

The data is not in this repository. The changes to the book are
`gregyoung14/openmarket-btc-polymarket` (Apache 2.0) and the trades
`TimeSeventeen/Polymarket-v1` (CC BY-NC 4.0, not for commercial use), so a
day made from both is not for commercial use either.

## Checking it

`make gym` from the top of the repository runs the tests, on a day made up
for them.
