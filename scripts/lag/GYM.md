# Can an agent learn the slow market?

Written on 29 December 2026, before any network was trained or scored.
`laicai lag` judged one fixed rule. Here agents are trained in `laicai gym`
on the same recorded days, with the whole order book near the price and
Binance's price among what they see, and may take or wait as they like.

## What was already known

Everything in [`PROTOCOL.md`](PROTOCOL.md) and its results: the fixed rule
was 5.1 cents a share ahead until 13 December and is 0.3 behind since the
18th. While the task was being built, the rule and doing nothing were
played once in the gym on 22 December, a tuning day: the rule made −1.28
cents a share there. No network existed then.

## The task

It is described at the top of `extensions/gym/laicai_gym/lag.py`, and
nothing of it changes after this is pushed: half a minute from a sharp move
of Bitcoin (or a minute before or after one), 20 shares either way, five
choices every 40 ms, the venue's fee, what is held at the end closed in the
book, and an order reaching the book 160 ms after the agent chose it until
18 December 15:00 UTC and 120 ms after. The days are made by
`gymday.py`. Their games are the moves `judge.py` found that lie at least
three seconds after a market opens and 32 seconds before it closes.

## The days

| | train | tune | judged once |
|---|---|---|---|
| the old engine | 17 October to 1 November | 2 to 8 November | 10 to 13 December |
| the new engine | 14 to 20 December | 21 and 22 December | 23 to 28 December |

The fixed rule has been scored on all of them by `laicai lag`. No learned
agent has seen any of them. 23 to 28 December were kept unopened by
[`../edge/PROTOCOL.md`](../edge/PROTOCOL.md) for a rule that never came;
they are used here instead.

## The agents

- **nothing**, which scores zero;
- **the rule** of `laicai lag`, played in the gym: once a game, on a move of
  5 hundredths of a percent, take the side it moved to;
- **PPO from nothing**, four networks for each engine;
- **PPO taught the rule first**, four networks for each engine: the network
  is fitted to the rule's choices on the training days and then trained on.

Settings are `SETTINGS` in `lag.py` and are not tuned. The tuning days
decide one thing: a network that is not ahead of doing nothing there, over
all its games together, is replaced by doing nothing on the judged days.
Both are reported, every network as it is and what that gate let through.

## What is measured

Dollars a game after fees on the games where Bitcoin moved, the mean of
each day, and cents a share traded. The same on the quiet games, where an
agent should make nothing and may lose. Days and networks are resampled
together for a 95% interval.

## What counts

**On the new engine an agent kind wins** if on 23 to 28 December the mean
of its four networks is above zero on the games where Bitcoin moved, the
interval is above zero, it is ahead on at least five of the six days, and
what it loses on the quiet games is less than what it makes on the others.
Six days cannot give a smaller chance of luck than 1 in 64, and that will
be said beside any win.

**It has learned something** if it is ahead of the rule on the same games
with an interval above zero.

**On the old engine** the question is only whether the training ground can
find a trade that is known to be there: the rule should be ahead on 10 to
13 December, as it was in `laicai lag`, and an agent kind passes if its
mean is above zero with the interval above zero. Four days decide little
and that will be said.

Whatever comes out is written into `docs/BENCHMARKS.md`, a loss as plainly
as a win. The judged days are played once.

## What this cannot show

All that the first protocol lists: recorded orders do not react, no order
was sent, the clock favours us by some milliseconds. And: an agent decides
every 40 ms and not at once; the book beyond ten cents from the price is
left out; until 13 December trades were heard about 40 ms after the book
had changed for them and are put back by that much.

## Added on 29 December, after the judged days were played

1. **They were played once**, with the sixteen networks as training left
   them. Nothing of the task or the settings changed after the push of this
   file. The results are in `docs/bench/gym-lag.txt` and
   [`docs/BENCHMARKS.md`](../../docs/benchmarks/strategies.md#agents-trained-on-it).
2. **By the rules above:** on the new engine no kind of agent wins. On the
   old engine the taught networks pass and are ahead of the rule with an
   interval above zero; the networks from nothing do not pass.
3. **Found while the days were being made, before any score.** On the old
   engine's days a fifth to a quarter of the volume traded meets nobody in
   the rebuilt book, even with trades put 40 ms back. `laicai gym build`
   leaves such a trade out. It changes nothing for an order that takes and
   makes an order that waits be filled less often.
4. **The quiet games are not quiet.** A minute before or after a sharp move
   there is often another, and the rule trades in them too.

```sh
scripts/lag/gymday.py 2026-12-22 top days        # for each day, after top.py and judge.py
python -m laicai_gym.lag train days new --seed 0 --out nets/new-plain-0.npz
python -m laicai_gym.lag train days new --seed 0 --taught --out nets/new-taught-0.npz
python -m laicai_gym.lag judge days new tune nets/new-*.npz > tune.jsonl
python -m laicai_gym.lag judge days new test nets/new-*.npz > test.jsonl
scripts/lag/gymtable.py tune.jsonl test.jsonl docs/bench/gym-lag.csv && scripts/lag/gymchart.py
```
