# 0048: An agent starts as a rule, and is kept only if it beats it on the same games

Status: accepted (2026-12-25), and built.

The training ground's own agents were trained by PPO from nothing, and on
the twenty test days they lost to a plain schedule by $3.70 a game
([0044](0044-agents-train-in-the-real-book.md)). A learner that cannot
match what every desk does by default is not much of an advertisement for
the place it learned in. The question was how an agent can start from the
schedule, and what the training ground has that makes this easier here
than elsewhere.

## What was considered

- **PPO taught the schedule first.** The network is taught to choose what
  TWAP chooses and PPO goes on from there. Tried: with the training
  reward of 0044 the networks stopped taking and waited, and with the
  whole score as reward they tied the schedule on the tuning days and did
  not better it. It also showed a fault in that reward, below.
- **Ask the game.** A game replays to the byte (T4). So at a moment of a
  game the schedule plays, every other choice can be tried from that very
  moment, the schedule playing on after it, in the same market with the
  same orders after it. What the endings differ by is what the choice was
  worth there, with no model of the market in between. This is one step
  of policy iteration with rollouts, as Lagoudakis and Parr (2003) and
  Bertsekas describe it.

## What was decided

1. **The second.** `laicai_gym.teach` replays games of a rule, tries every
   choice at some moments of each, and has networks learn from what an
   agent sees what each choice is worth. The rule's own choice has to come
   out at exactly zero; that is the test that a replay is one.
2. **The agent is its rule, except where another choice is worth a margin
   more.** The replays say what one departure is worth with the rule
   playing on, and nothing about a game with many departures: after the
   first, the agent is somewhere the rule never is. With a margin of
   $0.25 the agent lost to the schedule; with $2 it did not.
3. **Nothing is kept that did not beat the rule on other days.** Agent and
   rule play the same games of the tuning days, six a market, and the
   agent is kept if 95 of 100 resamplings of the markets have it ahead.
   Otherwise the rule plays. An agent from here is therefore never much
   worse than its rule, which could not be said of a network before.
4. **It is Python, beside the benchmark.** No line of the server changed.

## What it costs

- **It ties the schedule and does not beat it.** On the twenty test days,
  opened a second time, what the gate let through is $0.11 a game behind
  TWAP (0.67 behind to 0.26 ahead). It is $3.59 ahead of the PPO networks
  (1.46 to 5.94). The numbers and what they do not show are in
  [the benchmarks](../BENCHMARKS.md#starting-from-the-schedule).
- The replays are slow: each game is played 33 times. 9,600 games take 27
  minutes on four cores.
- The gate resamples markets and not days, and what pays differs from day
  to day more than from market to market. It is surer of itself than it
  should be: of the two agents it let through, one was behind the
  schedule on the test days.
- One step only. A second, asked of games the agent itself plays, would
  cover where the agent goes and the rule does not. It was not tried.

## What it found that was not asked

The training reward of 0044 left out what the price does to shares not
yet traded, as luck. For an agent whose orders wait it is not luck: a
waiting order is filled when the price comes to it and left open when the
price goes away. That cost a waiting agent $9 to $11 a game on the tuning
days and was exactly what the reward hid, which is one reason the networks
of 0044 waited as much as they did. `laicai_gym.ppo` still has that
setting, since the published networks were trained with it; whoever
trains anew should set `luck` to 1.

## What would change our minds

- Days that nobody has looked at, on which the tie turns out to be a loss.
- A second step, or another learner, that beats the schedule there. The
  replays would stay; what is made of them would change.
