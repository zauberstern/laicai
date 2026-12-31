# 0048: An agent starts as a rule, and is kept only if it beats it on the same games

Status: accepted (2026-12-25), and built. Point 3 was taken back by
[0084](0084-a-game-is-copied.md): the days an agent is judged on are kept for that.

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
   Otherwise the rule plays.
4. **It is Python, beside the benchmark.** No line of the server changed.

## What it costs

- **It does not beat the schedule.** On the twenty test days, opened a
  second time, the ten agents are $0.78 a game behind TWAP (2.20 behind to
  0.63 ahead), and $2.92 ahead of the PPO networks (0.43 to 5.47). What
  the gate let through is $0.11 behind, but eight of those ten are TWAP
  itself. The numbers and what they do not show are in
  [the benchmarks](../benchmarks/gym.md#starting-from-the-schedule).
- The replays are slow: each game is played 33 times. 9,600 games take 27
  minutes on four cores.
- The gate lets through more than it should. It judges on the three days
  the margin was chosen on, ten agents each have a try at it, and it
  resamples markets where what pays differs from day to day. Of the two
  agents it let through, one was $1.29 a game behind the schedule on the
  test days, and both were over $5 behind on 10 April.
- One step only. A second, asked of games the agent itself plays, would
  cover where the agent goes and the rule does not. It was not tried.

## What it found that was not asked

The training reward of 0044 left out what the price does to shares not
yet traded, as luck. For an agent whose orders wait it is not luck: a
waiting order is filled when the price comes to it and left open when the
price goes away. That cost a waiting agent $9 to $11 a game on the tuning
days (the rule that waits at the best price, measured there) and was
exactly what the reward hid, which is likely one reason the networks of
0044 waited as much as they did. `laicai_gym.ppo` still has that
setting, since the published networks were trained with it; whoever
trains anew should set `luck` to 1.

## What was tried on the tuning days

Written down before any score: the task, games and score of 0044; ten
seeds; one primary comparison, the gated agents against TWAP on the test
days; at most eight settings, chosen on the three tuning days. Dollars a
game against TWAP there, two seeds each for the first four:

| | setting | against TWAP |
|---|---|---:|
| 1 | PPO taught TWAP first, the reward of 0044, likeliest choice | +3.88, a market's games differing by $43 |
| 2 | the same, choices drawn as in training | +4.5, as wide |
| 3 | PPO taught TWAP first, the whole score as reward, likeliest choice | -0.34 and -9.74 |
| 4 | the same, choices drawn | -1.00 and -0.39 |
| 5 | replays, leave for $0.25 more | -0.88 |
| 6 | replays, leave for $1 more | +0.66 |
| 7 | replays, leave for $2 more | +2.05, chosen |

After the second, the judging went from one game a market to six, since
nothing could have passed. An eighth was not used. The code for the first
four is not kept; the replays' is. Networks fitted to one half of the
replays and asked about the other found single choices worth $0.40 to
$0.70 a moment more than TWAP's (`teach.found`), which is why the fifth
was expected to win and why its loss says that many departures in one
game do not add up.

## What would change our minds

- Days that nobody has looked at, on which the tie turns out to be a loss.
- A second step, or another learner, that beats the schedule there. The
  replays would stay; what is made of them would change.
