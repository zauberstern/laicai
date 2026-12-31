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
python teach.py fit days asked.npz nets
python -m laicai_gym.teach gate other-days nets/ahead-*.npz --after 30 150
python teach.py test days nets teach.jsonl
python teach.py table teach.jsonl
```

`fit` scores two agents at a time, and needs about 5 GB for each. `test`
wants `days/2026-04-10.day` as well (`python -m laicai_gym.data days
2026-04-10`), the one day no agent had been scored on. The rules written
before any score, and what was tried on the tuning days, are in
[the decision](../../docs/decisions/0048-an-agent-starts-as-a-rule.md#what-was-tried-on-the-tuning-days).
`table` takes the file of `learn.py test` as a second argument and then
compares with its PPO networks too. `other-days` are days used for nothing
else, which is what the gate asks for; the published run was judged on the
tuning days by a gate that was too kind.

## Ten ideas from the literature

What each was meant to do, what would count as success and every setting
that was tried are in [PROTOCOL.md](PROTOCOL.md), written before the scores.

| | |
|---|---|
| `later.py` | cuts days after the benchmark's from the source that `scripts/lag` uses |
| `groups.py` | way 1: PPO paid against copies in the same market |
| `desk.py` | way 2: a small language model trained on laicai's own books |
| `gate.py` | way 3: how often the gate lets through an agent that is no better |
| `rounds.py` | way 4: a second round of asking against a longer first |
| `attacker.py` | way 5: memos that learn to fool a model, against laicai's demo office |
| `judged.py` | what came out of ways 1, 3 and 4, on eight days played once |
| `money.py` | way 8: when a party of a payment house should bring money |
| `guard.py` | way 10: agents who learn behind a client's guidelines, and agents who meet them later |
| `memory.py` | way 9: PPO that remembers, against PPO that is shown more of the past |
| `rivals.py` | way 7: makers and a trader who learn against each other, in one book |
| `looks.py` | way 6: the search for faster code, had it dropped the weaker half early |
| `before.py` | the speed of two releases of the gym, taking turns |
| `campaign.py` | the testing campaign: random requests, kills and replays on every recorded day |

`OMP_NUM_THREADS=1` first, for all of them but `desk.py` and `attacker.py`. Each says in
its own first lines what it takes.
