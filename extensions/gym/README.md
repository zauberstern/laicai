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

## Copies of a running game

```python
server.start([(0, 0, 0, at, seed, [goal])])     # one game, at table 0
server.step_at([0], moves)                      # a step at that table alone
server.fork([(0, 1), (0, 2)])                   # the same game, twice more
server.step_at([1, 2], other_moves)             # which now go their own ways
```

A copy is the game to the byte: it ends as a replay from the start would.
That is how one asks what another choice would have been worth. A record
has the copies in it, and `laicai gym check` says how many there were.

`Games(..., group=8)` deals each start to eight tables, and PPO's setting
`group` pays each of them what it got more than the others.

## Somebody else in the book, and a memory

`Games(..., others=[(task, agent, 0.5)])` seats another agent of yours in the same
book in half of the games. It sees the agent's orders there and trades with them; the
recording still does not. The task has to allow a position on the way (`hold`), as `maker` does and
`execution` does not: there nobody but the first could trade, and `Games` says so. PPO's setting `memory=64` puts a layer into
the network that carries on from step to step (a gated unit), instead of showing it older
prices. Neither made agents better where it was tried:
[the benchmarks](../../docs/benchmarks/gym.md#ten-ideas-from-the-literature).

## An agent that starts as a rule

```sh
export OMP_NUM_THREADS=1                                       # leaves the cores to the server
python -m laicai_gym.teach ask days asked.npz --seed 1
python -m laicai_gym.teach fit days asked.npz --seed 0 --out ahead-0.npz
python -m laicai_gym.teach gate other-days ahead-*.npz --after 30 150
```

`ask` has TWAP play 9,600 games of the training days, and at four moments
of each tries every choice once in a copy, TWAP playing on after it. `fit`
has networks learn what each choice is worth and makes an agent that plays
as TWAP, except where another choice is said to be worth $2 more. With
`--agent ahead-0.npz` both do another round, in which that agent is the
rule. `gate` has all the agents that were tried and TWAP play the same games of days that
were used for nothing else, and writes into each file whether it may play
in TWAP's place. Give it every agent you fitted: it is harder to pass the
more there were, and it cannot know of one you leave out. Until an agent
is let through, what `load` gives back plays as TWAP.

```python
from laicai_gym.teach import Paced, asked, load
from laicai_gym.tasks import Twap

shown, gained, played = asked(Paced(), ["days/2026-03-07.day"], Twap(), games=24)
agent = load("ahead-0.npz", Twap())     # .kept, .chance, .gain; plays with benchmark.play(Paced(), ...)
```

`gained[game, moment, choice]` is in dollars, and for the rule's own
choice it is exactly zero. Any rule that goes by what it is shown and any
task with one choice a step will do. An agent of one round ties TWAP on the
twenty test days, and is a dollar a game ahead on thirty later ones. After
four rounds, each asked with `--agent` of the one before, agents are $3.10 a game ahead over thirty
days of late 2026, where TWAP is no better than doing nothing, and level with both in the newest week of those: see
[the benchmarks](../../docs/benchmarks/gym.md#ten-ideas-from-the-literature).

`laicai_gym.gate.chances` is the gate alone: give it what each agent gained
on each day, and it says how likely the best of so many looks that good
by luck. It takes for granted that an agent without an edge is as likely to
gain a sum in a day as to lose it. One that wins a little on most days and
rarely loses a lot gets through too easily: look at its worst days.

## On the books, for language models

```python
from laicai_gym.books import Desk

desk = Desk()
print(desk.reset(seed=8, way="largest"))  # a question about a made-up client
print(desk.exposure(top=1))          # laicai's own tools
desk.answer("Synthetic Vetch AG, with 30.89%")
print(desk.get_reward())             # 1.0 or 0.0
```

A seed makes an office with one client and one of seven kinds of
question: a figure to look up, a trade to test, a dividend notice to have
booked, a note of three lines to write. The agent has laicai's tools, and the reward is
read from the log that laicai signed for this very session: the right
figures and no others, among the question's own words and a few small ones,
and only if they were served to this agent. Nobody has to grade anything. A booking is only ever
proposed, as everywhere in laicai.

`Desk` is what TRL's `GRPOTrainer(environment_factory=Desk, reward_funcs=[heard])`
takes, with `heard` from the same module: it counts a model's last words as
its answer where it did not call `answer`. A `seed` and a `way` in the
dataset choose the question.
[`scripts/race-gym/desk.py`](../../scripts/race-gym/desk.py) trains a small
model that way. Through OpenEnv it is

```sh
pip install ./extensions/gym[openenv]
uvicorn laicai_gym.desk:app
```

where an action is `{"tool": "exposure", "arguments": {"top": 1}}` and
`answer` ends the episode.

The price of a reward nobody has to grade: an answer in words the desk does
not know is refused, also if it is right. Every question therefore says how
it wants to be answered.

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
digests to. It also says how many games were started and how many copied.
If that is more than ended, whoever shows the record has not shown how the rest went.

## What it is not

The recorded orders do not react to an agent. Whoever would have cancelled
on seeing its order does not, so what an agent earns here is not what it
would have earned. The source's own clocks disagree a little, too: about
an eighth of what was traded meets, in a game, an order at a better price
that the source had not yet reported gone, and 7% finds nobody at all.
The days are fifteen-minute bitcoin markets of one
venue in two months of 2026. (On the later days in five-minute markets, 3% and 13%.)

The data is not in this repository. The changes to the book are
`gregyoung14/openmarket-btc-polymarket` (Apache 2.0) and the trades
`TimeSeventeen/Polymarket-v1` (CC BY-NC 4.0, not for commercial use), so a
day made from both is not for commercial use either.

## Checking it

`make gym` from the top of the repository runs the tests, on a day made up
for them.
