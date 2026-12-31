# A training ground

How fast agents can be trained, and whether they learn.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## A training ground for agents

`laicai gym` lets agents trade among the recorded orders of a day, in the
market's own order book, with every trade and fee booked. Two questions:
how fast can an agent be trained on it, and does an agent learn anything
there. What would count as winning was written down before either was
measured, as were the days, the agents and the comparisons.

**Machine.** A rented virtual machine without a graphics card, four cores
of an Intel Xeon at 2.3 GHz, 16 GiB, Linux.

### How fast

JaxMARL-HFT is an open simulator built for just this, training agents on
recorded orders at speed. **It is made for graphics cards, and this machine has none**, so
this says who is faster on a processor and nothing more. We expect to lose
on a graphics card, where one instruction moves thousands of its games,
and have not measured it.

Ten rounds, the sides taking turns in an order drawn by lot, each with the
number of environments that had been found fastest for it (4 for
JaxMARL-HFT; 64 for laicai's steps and 1,024 for its training):

| steps a second | mean | lowest to highest | laicai is faster by |
|---|---:|---:|---:|
| **training**, laicai | 21,821 | 20,398 to 23,186 | |
| **training**, JaxMARL-HFT | 1,063 | 962 to 1,273 | 20.7 (19.7 to 21.6) |
| steps alone, laicai | 32,929 | 30,672 to 38,453 | |
| steps alone, JaxMARL-HFT | 1,135 | 1,051 to 1,430 | 29.1 (27.9 to 30.4) |
| steps alone, tradefloor | 4,640 | 3,869 to 5,396 | 7.1 (6.7 to 7.5) |
| steps alone, ABIDES | 66 | 48 to 94 | 518 (453 to 583) |

The intervals are 95% for all three comparisons of steps together, from
resampling rounds; every one is at p < 0.001 after Holm's correction.

Only the comparison with JaxMARL-HFT is on the same terms: the same eight
markets of 7 March 2026, 100 recorded acts a step, one market maker with
the same eight inputs and ten choices, the same network, update and
settings. Of 436 best prices after a step, its book and the recording
agree on 432. The others cannot replay these days. A step of ABIDES is 40
seconds of its own simulated market, in which about 98 orders and cancels
arrive; a step of tradefloor is its default one. Those two rows say how
long one waits for a step and not who does the same work faster.

What laicai does more of in a step: it keeps the whole book and not a
hundred orders a side, in 64-bit numbers, and books every trade. Its
opponent's work is shaped for another machine.

### Whether agents learn

Two tasks. The **maker** has five minutes to earn by waiting on both sides,
holding at most 500 shares. The **execution** agent has two minutes to buy
or sell 1,000 shares, scored against the middle price on arrival. Takers
pay the venue's fee, and what is open at the end is closed in the book at
what that costs. Ten networks for each task were trained by PPO on six
days in March, two million steps each; settings and simple rules were
chosen on three later days, and twenty days after those were opened once,
at the end. Dollars a game, the mean of twenty days:

| | maker | execution |
|---|---:|---:|
| does nothing | **0.00** | -31.39 (-34.09 to -29.17) |
| simple rule: two cents behind the best | -17.30 (-18.49 to -16.06) | |
| simple rule: wait at the best price, cross at the end | | -23.63 (-25.26 to -21.96) |
| a tenth every twelve seconds (TWAP) | | **-19.72** (-20.18 to -19.28) |
| PPO, mean of ten networks | -5.87 | -23.43 |
| PPO, its best and its worst network | 0.00 and -19.86 | -20.84 and -31.11 |

PPO against each, resampling days and networks, 95% intervals each on its
own, p corrected for the five comparisons:

| | dollars a game | p |
|---|---|---:|
| execution, against doing nothing | +7.96 (5.18 to 11.13) | 0.0005 |
| execution, against waiting | +0.20 (-2.02 to 1.96) | 0.79 |
| execution, against TWAP | **-3.70** (-6.06 to -1.70) | 0.002 |
| maker, against the simple rule | +11.43 (4.77 to 16.85) | 0.007 |
| maker, against doing nothing | **-5.87** (-12.63 to 0.00) | 0.03 |

**Execution can be learned, and a schedule is still better.** The trained
agent saves a quarter of what doing nothing costs, is no better than
waiting at the best price, and loses to taking a tenth every twelve
seconds. On the tuning days waiting had looked better than TWAP; on the
twenty others it was not.

**Nobody made money by making a market.** Every simple rule tried lost on
the tuning days. Seven of the ten networks learned not to quote at all,
which is the best score in the table, and the three that quoted lost about
$20 a game. No sentence here says that learned trading earns anything.

**By the rule written down before,** the training ground was to win if it
trains faster and if in both tasks something beats doing nothing after
fees. It trains faster, and only one of the two tasks passes. The spread
between networks is 2.82 in execution, well below the distance of 7.96
from doing nothing. In the maker task it is 9.46 against 5.87: which
network one happens to train matters more there than having trained one, so
the maker task does not tell a good agent from a poor one except by how
soon it stops.

### Starting from the schedule

The trained agents above lost to TWAP, so the next question was whether a
learner that starts as TWAP comes to beat it. A game replays to the byte,
which allows something PPO cannot do: at a moment of a game that TWAP
plays, every other choice is tried from that very moment, TWAP playing on
after it, and the endings are compared. 9,600 games of the training days
were replayed that way, at four moments each. TWAP's own choice came out
at exactly $0.00 more than itself at all 38,400 moments, which is the
check that a replay is exact. Networks learn from what an agent sees what
each choice is worth, and the agent is TWAP, except where they say another
choice is worth $2 more. Last, agent and schedule play the same games of
the tuning days, six a market, and the agent is kept only if it is surely
better there; where it is not, the schedule plays.

The rules were again written down first, and seven settings were tried on
the tuning days. The same twenty days were then opened **a second time**,
because the source has no others; that is weaker than days nobody had
looked at. Ten seeds, dollars a game:

| | execution | against TWAP |
|---|---:|---|
| TWAP | -19.72 | |
| PPO from nothing, as above | -23.43 | -3.70 (-6.06 to -1.70) |
| from the schedule, every seed's agent | -20.51 | -0.78 (-2.20 to 0.63), p 0.29 |
| from the schedule, what the gate let through | **-19.84** | **-0.11** (-0.67 to 0.26), p 0.73 |

**It does not beat the schedule,** not on these days; [on thirty later ones](#ten-ideas-from-the-literature)
the same agents are a dollar a game ahead, and agents asked four rounds over three. The row to read is every seed's agent:
$0.78 a game behind TWAP, with an interval that holds zero. The last row
is a tie largely by construction: nine of the ten agents were ahead of
TWAP on the tuning days, by $0.77 over all ten, but only two passed the
gate, so the other eight entries of that row are TWAP itself. Of the two
that passed, one was $0.17 ahead on the twenty days and the other $1.29
behind. The gate judged on the same three days the margin had been chosen
on, ten agents each had their try at it, and it resamples markets where
what pays differs from day to day; it let through more than it should
have.

Against the learner before it, on the same games, every seed's agent is
$2.92 a game ahead of the PPO networks (0.43 to 5.47), on 15 of the 20
days, and $10.88 ahead of doing nothing where they were $7.96. Its seeds
differ by $0.75 where theirs differed by $2.82, and its worst seed loses
$21.41 a game where theirs lost $31.11. The comparison with PPO was not
written down beforehand; `scripts/race-gym/teach.py table` prints it. All
ten were fitted to the same replays, so their seeds differ by less than
seeds that each play their own games. On 10 April, the one day no agent
had been scored on, the ten were $5.28 behind TWAP and the gated row
$1.07; one day decides nothing.

**On the tuning days, and so not a result:** PPO that was first taught
the schedule tied or lost to it there (four tries, between +$4.5 with an
interval far wider than that and -$1.00), and leaving the schedule for
every choice worth $0.25 more lost $0.88 a game where a margin of $2 was
$2.05 ahead. What was tried there is listed in
[the decision](../decisions/0048-an-agent-starts-as-a-rule.md#what-was-tried-on-the-tuning-days).

### Whose order went

Most venues say how much waits at a price and not whose. When 50 fewer
wait, `laicai gym build` has to guess which order was cancelled, and the
guess decides how soon an agent behind it trades. Some venues publish every
order. There the true queue is known, so a guess can be marked.

`laicai gym measure` does that. It hides whose orders they are, rebuilds the
queue from sizes as `gym build` would, puts an agent behind every two
hundredth order (every thousandth for the S&P 500), and looks for a minute
whether it would have traded. Four days of CME futures:

| agents that trade within a minute | in truth | newest went | | drawn by lot | |
|---|---:|---:|---:|---:|---:|
| gold, 9 November 2026 | 1,467 | 820 | 56% | 1,278 | 87% |
| micro gold, the same day | 3,010 | 2,213 | 74% | 3,111 | 103% |
| S&P 500, the same day | 4,635 | 3,400 | 73% | 4,449 | 96% |
| Nasdaq 100, 24 August 2026 | 5,666 | 2,980 | 53% | 5,218 | 92% |

**The newest order** of the right size is what `gym build` has always taken.
It hardly ever lets an agent trade that would not have (1 to 7% of the trades
it gives), and it withholds a quarter to a half of the trades there were.

**Drawn by lot** takes an order of the right size at random, and the longer
one has waited the less likely it is: the chance falls with the square of its
age plus a tenth of a second. If none has that size, the newest goes, and what is
then still missing is looked for again in the same way. That gets the number of
trades about right, and some of them go to the wrong agent. Trades wrongly given and wrongly withheld
together are fewer than with the newest on all four days, by between 5% and
32%.

So the first is the careful choice for judging an agent and the second the
even-handed one. The first stays the default, so a day built before is the
same day now; `--cancels drawn` asks for the second.

The curve was picked from ten on gold and the S&P 500. What would count as
better was written down before micro gold and the Nasdaq were looked at, and
held on both. These are single days of futures: how a prediction market
cancels, which is what the agents above were trained on, is not measured,
because its source does not say whose orders are whose.

### A market that answers

Buy a lot and the price goes up. In real markets it goes up by about the
square root of what was bought, half as much again needing more than twice the
size, and about half of the move stays. A recording cannot do that, and an
agent trained on one learns that size is free.

`laicai gym serve --impact <size>` has the recorded orders move by that rule: ten
ticks when agents have bought the size given, one tick for a hundredth of it.
`--impact-fades <ms>` lets the price come back halfway. Without the flag nothing
changes.

The test is that of the
[LOB-Impact Benchmark](../design/0002-sources.md#markets-and-payments): an agent
buys, or sells, a hundred times in a row, a tenth of what the market trades. Then it
does nothing for ten times as long. The same stretch with nobody in it says what
the agent did. A line is put through move and size. The exponent should be
within 0.1 of a half, the factor between 0.5 and 1, and a factor under 0.05 counts
as no law at all. Twenty starts in six hours of 9 November 2026:

| | exponent | factor | highest, in ticks | left after 1, 2, 5 and 10 times as long |
|---|---:|---:|---:|---|
| S&P 500, 100 s, the recording | no law | 0.002 | 0 | |
| reacts | 0.50 | 0.75 | 5 | all |
| reacts and forgets | 0.46 | 0.72 | 5 | 80, 60, 60, 60% |
| S&P 500, 300 s, the recording | no law | 0.001 | 0 | |
| reacts | 0.51 | 0.74 | 9 | all |
| reacts and forgets | 0.47 | 0.72 | 8 | 88, 75, 62, 62% |
| gold, 500 s, the recording | no law | 0.002 | 0 | |
| reacts | 0.50 | 0.75 | 9 | all |
| reacts and forgets | 0.46 | 0.73 | 8 | 88, 75, 62, 62% |
| gold, 1,000 s, the recording | no law | 0.000 | 0 | |
| reacts | 0.51 | 0.74 | 13 | all |
| reacts and forgets | 0.47 | 0.72 | 11 | 82, 73, 64, 55% |

**The law is in there because we put it there.** The size to give was worked out
from the day's volume and its high and low, for a factor of 0.75. What the test
shows is that the law survives orders that meet, wait and cancel in the real book,
in whole ticks, and that the plain recording has none of it. It does not show that
this market would have moved so. How a real one answers this very agent, nobody
can know from a recording.

**What a real market did.** On Hyperliquid somebody with a lot to trade can have
the venue do it in small parts and in public, so whole orders are on record and
not only their parts. We took all that counted by rules written first: 30,065 in
November 2026 to fit a curve, 18,212 in December to test it, in 222 contracts,
half of them done within 31 minutes. In days' volatility, the price had moved by this
much; these are five of the twelve groups by size, and the results have all:

| The order, of a day's trade | November | the curve | December |
|---:|---:|---:|---:|
| 0.1% | 0.016 ± 0.010 | 0.017 | 0.024 ± 0.011 |
| 0.6% | 0.047 ± 0.011 | 0.033 | 0.039 ± 0.013 |
| 1.4% | 0.042 ± 0.015 | 0.046 | 0.048 ± 0.018 |
| 3.2% | 0.069 ± 0.021 | 0.064 | 0.106 ± 0.025 |
| 7.5% | 0.078 ± 0.029 | 0.089 | 0.131 ± 0.051 |

The exponent is 0.39 (0.22 to 0.58), so a square root is not ruled out. With a square root
the factor is 0.38 (0.28 to 0.49), and December by itself says 0.47. [Others who
studied the same venue](../design/0002-sources.md#markets-and-payments) found
much the same curve. That is about half of the 0.75 in the test above. **For a market
like this one give `--impact` about four times the size:** the day's volume, times
the square of ten ticks over 0.38 days' volatility.

`--impact-fades` has no support here. After the larger orders the price stayed
where it was, five times their length later. Yet it had moved nearly as much the
same way in the time *before* them, so people also buy because the price
is rising, and how much of the move is the order's own doing this cannot tell.
([`slow_orders.py`](../../scripts/real/slow_orders.py),
[results](../bench/slow-orders.json))

**Nobody earns by pushing the price.** Each part of an order trades at the price
to which that part brings the market, so to buy and sell straight back costs the
spread and more. An agent that waited and was met moves the price back and never
away, and what agents trade with each other moves nothing. A test has agents try 512 random ways of making money where nobody else
trades, and none does. Where others do trade, one can still wait for them
at a price it has pushed up. So read a market maker's score here with care; the rule
is meant for whoever has a lot to buy or sell.

Every move sends the whole book again and the game remembers it: a thousand moves
of 2,000 orders take 320 MB. Whole ticks are coarse: a move of five ticks that should end at 2.5 ends at 3.
Whoever would see an order and cancel still does not, and other instruments do not
move.

### Ten ideas from the literature

Ten ideas were tried, each with a mark it had to pass, written down
[before any score](../../scripts/race-gym/PROTOCOL.md) with every setting that was
tried. Four gave something worth keeping, and laicai has it now. Fresh days for the trading agents
come from another record, 42 days from 17 October to 28 December 2026, of the same venue's markets of five minutes.

| | the mark | what came out | |
|---|---|---|---|
| **2. A training ground on the books** for language models | no cheat is paid, an honest solver always, and a small model gets better | no cheat paid in the tests, an honest solver paid 7,000 times of 7,000; a model of 0.6 billion parameters answers 65% of 60 unseen questions and not 43% (0.10 to 0.35 more) | **passed** |
| **3. A stricter gate** | of ten agents without an edge, one gets through in at most 10 of 100 cases | 3.7 of 100; the old gate 24.7. Two more conditions were set: an edge of $3 a game is seen 95 times in 100 on twelve days, but in the game itself it could not tell the schedule from doing nothing, which there are $0.58 apart | **two of three** |
| **4. Copies of a running game,** and more rounds of rollouts | copies equal to whole replays to the byte; more rounds ahead of one round that saw as many games | to the byte; but two rounds are $1.26 ahead of one that saw as many games on 30 later days (-0.35 to 2.71, p 0.14), after $3.14 on the tuning days | **exact; missed** |
| **10. The office's rules as a guard** while learning | invests more for clients it never saw than an agent that meets the rules later | 99.0% of 400 unseen clients finished, where those that meet the rules later finish 89.3% behind the same guard (p 0.048, with five networks a side), and none when they are only refused | **passed** |

The mark of 4 was passed as it was first written, on the tuning days, and made harder after
that, once later days had raised a doubt; the table goes by the harder one.

**Six missed, and their code is not in laicai:**

- Paying each agent what it got more than others in the same market (1) was $0.35 a game behind on sealed days.
- An attacker that learned its memos (5) fooled a small model 36 times of 40, where a fixed text
  does so 40 times. Behind laicai it had nothing booked.
- Dropping the weaker half early in the search for faster code (6) saved 12% of the machine time, and not the quarter it should have.
- Opponents that learn too (7) all learned not to trade.
- Learning when to bring money to a payment house (8) came out level with a fixed wait.
- A network with a memory (9) was $0.25 a game behind one that is shown older prices, and neither beat the plain one.

Whoever wants to try them again finds [their code and results](https://github.com/zauberstern/laicai/tree/6fc8a65/scripts/race-gym) in the history.

**The small model of idea 2 stopped making a figure up.** Asked for a client's wealth, it used to say "1234.56" without
looking. After three and a half hours of tries on made-up books, on four processor cores beside other work, it looks the figure up and says that: 12 of 12, where it was
0. It is still wrong about cash, for which it looks among the movements, and to every question about a trade it now says yes. One model, trained once.

**The agents of idea 4 beat the schedule on thirty days, though not in the newest week.**
Round after round, each agent's own play is where the next one starts asking what other choices were worth.
After the fourth round, dollars a game for 1,000 shares, five agents:

| | TWAP | round four | the difference | ahead on |
|---|---:|---:|---|---:|
| 22 days on which no agent had done this task | -16.43 | -12.23 | **+4.20** (2.70 to 5.64) | 22 of 22 |
| 8 days, 21 to 28 December | -13.79 | -13.71 | +0.09 (-1.51 to 1.76) | 5 of 8 |
| **all 30** | **-15.73** | **-12.63** | **+3.10** (1.70 to 4.57) | 27 of 30 |

That is a fifth of what the schedule costs (p below 0.0001, turning days round). The eight days were played first and said "no
difference"; the 22 were then fetched to settle it, with the rule for this table written
down before. So the last line is the answer, and the line above it is the warning: those are
the latest days there are. Almost half as much again was traded in that week as in the eleven days before. The venue's quotes had
[become many times faster](strategies.md#a-slow-market-and-whether-it-can-be-caught) by 18 December, but on the 18th, 19th and 20th the agents were still ahead. Whether
the gain is gone for good or was away for Christmas cannot be told from here. Markets without a book in which TWAP
has to pay everything there is to pay, up to 27 of a day's 96, are left out;
there every agent does the same.

**The schedule is a weak rival on these days.** Doing nothing until the forced close costs $15.62 a game there, as much as TWAP
(0.11 less, -0.97 to 1.06), where in March and April it cost $11.67 more. Round four beats doing nothing too, by $2.99 (1.26 to 4.64), and in
the newest week it does not. Nor do the rounds explain the gain for sure: two rounds are $1.26 ahead of one that saw as many games, and that interval holds zero.

The agents trade more at once than the schedule does, which a recording makes too cheap. Where
a thousand shares move the price by one, two or four cents and it stays there, round four is
ahead by $8.50, $9.76 and $12.13 on the tuning days, more than the $6.91 of the bare recording. That is partly such
a market's doing: each part of an order makes the later ones dearer, and TWAP waits the longest. Five of the ten agents of the
section above, asked for one round, are $0.96 ahead of TWAP on the thirty days (0.30 to 1.68), where they tied with it in spring. So part of the lead is these days'.

These days are also recorded otherwise. Up to 13 December 17 to 29% of what was traded a day finds nobody in the rebuilt book, 9% on the 14th, and about 1% from the 15th on.
Eighteen of the 22 days are of the first sort and all of the newest week of the second. That is not the whole reason either: from 15 to 20 December the agents
were still ahead on every day.

**Everything above was played again** with the engine of this change (commit `c1667c6`), on the same twenty days and 10 April, cut anew from the source:
the simple rules and all thirty published networks, 773 scores, each the same to the last of its four decimals (`docs/bench/gym-again-*.jsonl`). And on
one machine (four cores, not the one of the race above) this release and the one before took turns, ten rounds: it takes 0.997 times as many steps a second as before
(0.959 to 1.037) and trains at 0.997 times the speed (0.969 to 1.031), so no cost of the copies can be seen for those who do not make them. JaxMARL-HFT was not raced
again, and its figures are those of the day they were measured.

The data is in `docs/bench`: `ways-*` for the ideas that were kept, `gym-campaign.jsonl` and `gym-speed.jsonl`. [The testing
campaign](../../scripts/race-gym/CAMPAIGN.md) sent 14,400 random requests to the gym on all 72 recorded days, killed it 144 times on the way, and found no difference.

### What this does not show

- **The recording does not react, unless it is asked to,** and then only by the
  one rule above. Everything about learning on this page was measured without it, but for the one
  comparison that says so.
  An agent that did well here has done well against a recording.
- **One kind of market.** Bitcoin markets of one venue, of fifteen minutes in
  two months and of five in three more. Of the first, most markets of a day were left out because the source had
  holes in them of a minute or more, 15 to 40 of 45 to 100 a day remain. Of the second, one in three was taken.
- **The orders are rebuilt.** The source says what size waits at a price,
  not whose. In spring 7% of what was traded finds nobody in the rebuilt book, and
  12% meets an order at a better price that the source had not yet
  reported gone; on the later days it is 13% and 3%, and changes in the middle of December.

The measurements are in [`bench/gym-places.jsonl`](../bench/gym-places.jsonl),
[`bench/gym-impact.jsonl`](../bench/gym-impact.jsonl),
[`bench/race-gym.jsonl`](../bench/race-gym.jsonl),
[`bench/learn-gym.jsonl`](../bench/learn-gym.jsonl) and
[`bench/teach-gym.jsonl`](../bench/teach-gym.jsonl), and how to repeat them is
in [`scripts/race-gym`](../../scripts/race-gym/README.md). None of the
recorded days is in this repository.
