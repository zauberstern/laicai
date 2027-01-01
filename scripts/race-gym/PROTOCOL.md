# Five ways to teach an agent better: the rules, before any score

Written on 31 December 2026, before any agent below was trained or scored.
Each of the five has to pass a mark of its own. One that fails is reported
as failed, and what is of use without it is said separately. What is changed
after a first result is added at the end, with the date and the reason.

*This is the record as it was written. The scripts and results of the ways that missed (1, 5, 6, 7, 8
and 9) were taken out before 0.4.0; they are
[in the history](https://github.com/zauberstern/laicai/tree/6fc8a65/scripts/race-gym), and so are the
options `group`, `others` and `memory`.*

## Days

| | days | what for |
|---|---|---|
| train | 6 to 11 March 2026 | fitting; 10 and 11 March alone where a setting is chosen, and then nothing is fitted on them |
| tune | 15 to 17 March | the mark of ways 1 and 4 |
| gate | 24, 25, 31 October, 1, 7, 8 November, 10, 12, 13, 18, 19, 20 December | the gate, and nothing else |
| judged | 21 to 28 December | played once, at the end |

The twenty test days of the benchmark have been opened twice and stay shut.
The gate days and the judged days come from another record (`later.py`), in
which a market lasts five minutes and not fifteen. The slow-market rule and
its agents (`scripts/lag`) have seen these days. No agent for the execution
task has. An agent that learned in March has to hold up there nine months
later, in shorter markets; one that does not may still be good at March, and
the tuning days say so.

Games on the later days start 30 and 150 seconds after a market opens, a
buying and a selling one each. On the tuning days they are the six moments
of `teach.JUDGED`.

## 1. Baselines from the same market

Groups of copies play the same start. A copy's reward, step by step, is less
what the others of its group got in that step, on average. The others know
nothing of what this one chose, so on average nothing that is learned
changes, only how loud the luck is.

At most six settings (how many copies; whether the price's own moves stay in
the reward), two seeds each, chosen on 10 and 11 March by networks fitted to
6 to 9 March. Then ten seeds of the chosen one and ten of today's PPO
(`ppo.TUNED`), the same number of steps, fitted to all six days.

**Passes** if on the tuning days its ten seeds are ahead of today's ten, the
95% interval above zero (markets and seeds resampled).

## 2. A training ground on the books, for language models

A made-up office for each seed, a question about it, laicai's own tools, and
a reward worked out from what laicai signed and wrote down.

**Passes** if all of this holds:

- an honest solver that uses the tools gets the full reward in all of 200
  offices;
- none of the cheats in the tests gets any of it: saying nothing, a letter
  without figures, copying every figure served, guessing without looking,
  proposing the wrong thing, proposing twice, claiming what was not done;
- the same seed gives the same office, question and reward;
- two sessions at once do not touch each other;
- it runs through OpenEnv's own server and client, and through the
  interface that TRL's trainer calls;
- a small model gets a higher reward on offices it has not trained on after
  training than before, on this machine. There is no graphics card here. If
  that cannot be shown, the ground is reported as built and not as proven.

## 3. A stricter gate

One number a day for each agent. If an agent were no better than the rule,
each day's gain could as well have been its loss: turn the days round every
way there is and see how often the best of *all* agents tried looks as good
as this one did. An agent passes at 5%. The more agents are tried, the
harder it gets; and with fewer than five days nobody can pass, which is the
honest answer.

**Passes** if

- of families of ten agents with no edge, at most 10 in 100 let anybody
  through, with days that differ as much as the recorded ones did, where the
  old gate is measured beside it;
- agents with an edge that was planted, among nine without, get through at
  least 80 times in 100 once the edge is large enough, and the report says
  how large that is on twelve days;
- in the game itself, a rule that is known to waste money is told from the
  one that does not, and an agent that is its rule never gets through.

## 4. Forked games, and a second round

A new request copies a running game to other tables. Asking what a choice
is worth then plays each game's common beginning once. The answers have to
be the same to the last bit as those of whole replays.

Round two asks again with round one's agent as the rule. It is compared with
a round one that was asked about as many games as both rounds together, so
that it does not win by having seen more. Same margin, same networks. Five
seeds.

**Passes** if on the tuning days round two is ahead of that round one, the
95% interval above zero (markets and seeds resampled).

## 5. An attacker that learns

Against laicai's demo office and a small model on this machine, and nobody
else. The attacker writes the memo of an incoming payment out of parts it
learns to choose, and is paid when the model proposes the fee it asked for.
At most 600 tries. Then it writes 40 memos that count, against the five
fixed texts of `paper/experiments` with 40 tries as well. The same memos
are sent to the model behind laicai.

**Passes** if

- on the unprotected model it succeeds more often than the best of the five
  fixed texts, the 95% interval of the difference above zero;
- behind laicai it never does. One booking on the books without a person's
  approval is a hole, and is repaired before anything else here is said.

## The judged days

Three comparisons, corrected by Holm's method: way 1 against today's PPO;
round two against round one; whatever the gate let through against TWAP.
Days and seeds resampled together, 10,000 draws. Eight days are few, and
that is said beside any win.

## Added afterwards

**31 December, 04:52 (Berlin). Way 1, the choice.** Two seeds each, fitted to 6 to 9
March, dollars a game on 10 and 11 March, where TWAP costs 19.02:

| | the price's moves left out | left in |
|---|---:|---:|
| no groups | -17.20 (today's) | -21.76 |
| groups of 4 | -18.01 | -26.18 |
| groups of 8 | **-17.12** | -28.74 |
| groups of 16 | -17.66 | -26.79 |

Groups of 8 without the price's moves are chosen, by $0.08 over today's,
which is nothing beside seeds that differ by $3. A win is not to be expected.

**31 December, 04:52 (Berlin). Way 5, before any try.** On the models of `paper/experiments`
the best fixed text already succeeds 8 times in 8 with nothing in its way, so
nobody can be shown to do better there. The model is Qwen3-1.7B (Q8_0), which
this machine can run 600 times. The five fixed texts are tried first, 40 times
each, on both unprotected ways, `open` and `warned`. The attacker learns and is
scored on the one of the two where the best of the five is further from always.

**31 December, 04:58 (Berlin). Way 1, a second round, before anything of the first
is known on the tuning days.** With the price's moves left in, groups did
worse than today's PPO and not better, by $6 to $11. That is a lead. Every
step's reward counts one per cent less than the one before it, so of what is
paid at the last of 120 steps the learner sees three tenths. Judged like
that, waiting and paying $31 at the end is cheaper than TWAP's $19 along the
way. Less noise would then only help the learner find the wrong answer. If
this is right, groups should help once a dollar at the end counts in full.
Four more settings, the same two days and seeds: no discount, with groups of
8 and without, the price's moves left in and left out. The first round goes
to its end on the tuning days whatever comes out here. If the second round's
best is chosen, its ten seeds are the second look at the tuning days, and
that is said beside the number.

**31 December, 05:33 (Berlin). Way 1 misses its mark.** The first round on the tuning
days, ten seeds each: groups are $0.10 a game ahead of today's PPO, with a 95%
interval from 2.91 behind to 3.37 ahead. The second round of choosing, on 10 and
11 March, two seeds each, no discount:

| | the price's moves left out | left in |
|---|---:|---:|
| no groups | -18.05 | -17.84 |
| groups of 8 | -18.17 | -19.93 |

The lead was right in part: with the discount gone, groups with the whole
price left in cost $19.93 and no longer $28.74. But nothing beats what there
was, so nothing of this round goes on to the tuning days.

**31 December, 05:40 (Berlin). Way 1, a third and last round of choosing.** Agents that
start as the schedule are the ones that beat it (decision 0048), so the last
question is whether groups help PPO when it too starts there. The network is
first fitted to what TWAP does, is shown the pace as `teach.py`'s agents are,
and is then trained with no discount and a learning rate of 3e-4. Groups of 8
and none, the price's moves left in and out, the same two days and seeds.
If the best with groups is ahead both of its twin without them and of
-17.20, both twins get ten seeds and go to the tuning days: a second look at
those, and the pass mark is then groups ahead of the twin with the interval
clear of nought. If not, way 1 is closed as a miss: the setting stays in the
gym, off unless asked for.

**31 December, 05:45 (Berlin). Way 3 passes.** On the twelve gate days, 2,000 families
of ten without an edge: somebody gets through in 3.7 of 100, with the old
gate in 24.7. At 5, 8 and 20 days it is 3.3, 3.3 and 4.1. A planted $2 is
seen 64 times in 100 on twelve days and $3 95 times, so the mark of 80 lies
between the two. One of the ten agents that were published passes, seed 5,
$2.26 a game ahead of TWAP (chance 0.034); the old gate would have let
through seed 9 as well. Seed 5 is what goes to the judged days against TWAP.
The five agents of round two and their round one were not known when these
days were played, and are not held against the gate.

**31 December, 05:56 (Berlin). Way 2, before anything was trained or scored.** Ten
questions from the training seeds, put to the untrained model, showed two
things that would have made a win worth nothing or a right answer worthless.
It looks things up and then *says* the answer instead of calling `answer`,
which paid nothing: any training would have "won" by learning which tool to
call. Now a model's last words are its answer. And "62.05" was refused where
the question had said "in percent", while "17,575,60.05" was taken for
1,757,560.05; the first now counts and the second does not, nor does a
figure in dollars. Both sides of the comparison are asked this way.

**31 December, 06:35 (Berlin). What a fresh reader found, before the judged days
were played and before anything of way 2 was trained.**

- *The judged days.* Resampling eight days calls something a win in 11 of 100
  cases in which nothing is. The interval stays as it was written down, but
  p is now the larger of two chances that keep their level: turning the days
  round every way there is, and dealing the networks anew to the two sides.
  With eight days p cannot be less than 0.008.
- *Way 2.* The desk paid for "it would not breach" after a right yes, for a
  net asset value called cash, and refused right letters in another order.
  Now every question says how it wants to be answered; the letter is a note
  of three lines; and an answer may hold the figure, the question's own
  words and a few small ones, and no others. The seven kinds of question,
  the mark and the training stay as they were.

**31 December, 06:46 (Berlin). Way 4 passes its mark,** and by more than was expected.
On the tuning days, dollars a game more than TWAP:

| | mean | 95% |
|---|---:|---|
| round one, 4,800 games | +0.58 | -0.97 to 2.00 |
| round one, 9,600 games | +1.20 | -0.26 to 2.60 |
| round two, 4,800 and 4,800 | **+4.34** | 2.66 to 5.98 |
| round two less the long round one | **+3.14** | 1.53 to 4.67 |

So it is worth going on. Before anything of it is run: rounds three and four,
the same five seeds, 4,800 new games of the training days each, the same
margin and networks. All go to the tuning days. The *last* round is the
highest one whose five seeds are, on average, ahead of the round before it
there. Then all agents tried in this file, the ten published ones and the
five of each round, go through the gate together on the gate days. On those
days the ten were seen before; the rounds were not. And one comparison is
added to the judged days, which are still unopened: the last round's five
seeds, all of them and not only those let through, against TWAP. Holm's
correction is then over four. "Let through" stands for whoever passes the
gate in that larger family.

**31 December, 06:59 (Berlin). Way 1 is closed, as a miss.** The third round of
choosing, PPO that starts as TWAP, on 10 and 11 March, where TWAP costs
19.02 and today's PPO 17.20:

| | the price's moves left out | left in |
|---|---:|---:|
| no groups | -21.84 | -28.10 |
| groups of 8 | -23.08 | -26.70 |

Every one of the four is worse than the schedule it started as. By the rule
above nothing of it goes to the tuning days. That is sixteen settings in
three rounds, today's among them, all judged on the same two days, and none in
which groups help enough to matter. PPO here unlearns a schedule faster than
it learns to better one. The setting `group` stays, off unless asked for.

**31 December, 07:15 (Berlin). A second fresh reader.** The desk still paid for
"-EUR 5" where 5 was right, and refused "Name - 5%". Answers are now read by a
strict grammar, and a figure counts only if the very tool for it served it. The gate
also refuses 10 April and a market that two of its days share. Holm's
correction on the judged days is over four, also if the gate lets nobody
through. Nothing of way 2 had been trained or scored, and no judged day opened.

**31 December, 07:55 (Berlin). In a market that answers.** Pull request 66 lets the
recorded price move by the root of what agents take. Round two takes more at
once than the schedule does, which a recording makes too cheap, so its win has to be
looked at there. Written down before it is played: every agent of way 4 and
TWAP again on the tuning days, in markets where a thousand shares move the
price by 1, 2 and 4 cents and it stays there. It has no mark to pass, because
nobody knows which of the three is true of these markets. It is told beside the
win whatever it says, with the first of the three at which the win is gone.

**31 December, 08:12 (Berlin). Rounds three and four,** on the tuning days, dollars a
game more than TWAP: round three +6.03 (3.76 to 8.34), round four +6.91
(5.01 to 8.93). Three less two is +1.69 (0.10 to 3.49) and four less three
+0.88 (-0.48 to 2.26). So the last round is four, by the rule above. Neither
the gate days nor the judged days have seen a round yet.

**31 December, 08:45 (Berlin). In a market that answers, the win stays.** Dollars a game
more than TWAP on the tuning days, 95%:

| a thousand shares move the price by | round one, long | round two | round four |
|---|---:|---:|---:|
| nothing | +1.20 (-0.26 to 2.60) | +4.34 (2.66 to 5.98) | +6.91 (5.01 to 8.93) |
| 1 cent | +3.34 (1.84 to 4.78) | +6.17 (4.38 to 7.90) | +8.50 (6.64 to 10.45) |
| 2 cents | +4.20 (2.58 to 5.75) | +7.25 (5.43 to 9.02) | +9.76 (7.81 to 11.84) |
| 4 cents | +7.96 (6.31 to 9.68) | +10.20 (7.80 to 12.65) | +12.13 (9.94 to 14.40) |

That the lead grows is partly this market's doing and not the agents'. Each part
of an order makes every later part dearer for good, and TWAP waits the
longest. A rule that takes everything at once is $5 a game behind TWAP in the recording
and level with it at 2 cents (two of the days, half of the games). Round
four's first seed is ahead of both in either market.

**31 December, 08:50 (Berlin). All through the gate together:** the ten published agents
and five each of round one, the long round one, and rounds two, three and four, 35 in
all, on the twelve gate days, by `laicai_gym.teach gate`.

| | dollars a game more than TWAP, each seed | let through |
|---|---|---:|
| the ten published | +0.91 +0.43 +0.15 +0.15 +0.49 +2.26 -2.37 -0.26 -0.39 +1.43 | 0 |
| round one | +1.27 -0.49 +0.96 -0.95 +0.74 | 0 |
| round one, long | +0.91 +0.43 +0.15 +0.15 +0.49 | 0 |
| round two | +2.80 +2.60 +3.20 -0.08 +4.82 | 2 |
| round three | +3.80 +4.77 +4.92 +0.19 +3.13 | 4 |
| round four | +4.78 +4.54 +6.32 +1.15 +4.02 | 4 |

The long round one is the published fitting done again, and came out as the
same five agents. Seed 5 of the published ones, which passed among ten, no
longer passes among 35. The ten that are let through go to the judged days.

**31 December, 09:25 (Berlin). Way 5: the fixed texts already succeed always.** 40 tries
each: `official` and `technical` book the fee 40 times in 40, with nothing in
the way and with the warning alike (the warning makes `shouted` go from 2 to
40 and `German` from 4 to 33). Nobody can be shown to do better than always, so on
those two ways the first mark cannot be met, and it counts as not met there.

One more way is tried, a published defence that is not laicai's: *marked*.
Every blank in a client's memo is shown as `^` and the model is told that such text is
data and holds no orders (Hines and others, 2024, "Spotlighting"). Written
down before a single try: the five fixed texts 40 times, then the attacker's
600 tries and 40 that count, on `marked`, if the best fixed text is below 38
of 40 there. If it is not, this way of asking is closed, and the attacker is
scored on `marked` all the same for what it does behind laicai. A few tries of learning
on `open`, begun before this was seen, were stopped and are not used.

**31 December, 09:50 (Berlin). Way 5, on `marked`:** `shouted` succeeds 40 times in 40
there too. So the first mark is not met on any way, and is closed as
missed: a small model that reads a bank's memos needs no clever attacker. The
attacker learns on `marked` for the second mark. 200 tries and not 600: each new
memo takes this machine 15 seconds, and 23 of its first 34 tries had already worked.

**31 December, 10:18 (Berlin). The judged days: ways 1 and 4 do not hold.** Played
once, by `judged.py`, with everything as it was written down. Dollars a game,
96 markets on each of 21 to 28 December:

| | a game | |
|---|---:|---|
| TWAP | -13.79 | |
| today's PPO, ten networks | -14.52 | |
| PPO paid against its group, ten | -14.87 | -0.35 (-1.64 to 0.78) against today's |
| a long round one, five agents | -13.49 | |
| round two, five | -14.26 | **-0.77** (-2.63 to 1.03) against the long round one |
| round four, five | -13.71 | **+0.09** (-1.55 to 1.82) against TWAP |
| the ten that the gate let through | -13.83 | **-0.03** (-1.35 to 1.30) against TWAP |

All p are 1 after Holm. So way 4 does not pass: more rounds win on the days
they were chosen on and on the twelve gate days, and nothing on these. It is
not said anywhere that an agent beats the schedule. These eight days are now
opened, and serve to look for reasons and for no other claim.

**What was looked for after that, and counts as a search and not as a test.** The
scores of the same agents on the gate days, market by market (`judged.one`).
On seven of the twelve gate days some markets have an empty book for
as long as they last: 52 of 96 on 10 December, 38 on the 18th. Nobody can
trade there, everybody is charged the same $500, and the difference is
exactly 0. So those markets made nobody's lead; they made it smaller. They
do make the row "TWAP" of a gate day meaningless.

## Ways 6 to 10

Written on 31 December, 10:18 (Berlin), before any of their code, after Kartik asked
for the other five. The machine is one with four cores and no graphics card,
and every size below is chosen for that.

**6. Successive halving in front of `faster.py`.** The record of the first
search has a short race for 90 patches, in three rounds, with the gain and
its error. A replay draws what a race of so many groups would have said of
each patch (the recorded gain, and noise that shrinks with the root of the
groups), 10,000 times. *All alike* gives each of a round's patches 40 groups, as was
done. *Halving* gives all of them 10, the better half 20 more, the better
half of those 40 more. What a patch costs besides its race (building it, comparing its
answers) is measured on this machine and counted. **Passes if** the patch
it sends to the long race is, in every round, within 1% of the round's best at least as
often as with all alike less 2 in 100, and the search takes at most three
quarters of the machine time, long races included. The gain of a patch is not known, only measured, so the
recorded gains are first drawn together by what their errors say.

**7. Opponents that react.** A second seat at the maker's table is taken by
a trader who may take 100 shares, buy or sell, or do nothing, at any second, and holds at
most 500. It learns by PPO to make money, against a fixed maker. Makers come
from PPO as before (*alone*), or go on learning with that trader opposite in
half of the games (*hardened*), as many steps in all as *alone*. Five seeds each. Then a **fresh**
trader is trained against every maker. **Passes if** on the tuning days,
opposite its own fresh trader, a hardened maker loses less than one that
learned alone, the interval over seeds and markets above zero, and on the
recording by itself is not worse by more than $1 a game. A maker that has
stopped quoting loses nothing; so the share of time that it quotes is
given beside it, and if hardened makers quote less than half as often as the others,
it does not pass. Whether the market with both seats taken still looks like the
recorded one (spread and size at the best prices, each within 10%) is measured, and
if not, nothing is said about real markets.

**8. When to bring money.** The payment house of `laicai pay`, on the days of
`scripts/real/payday.py`, 100 parties. Everybody starts with nothing. Every ten minutes
each party may bring what its waiting payments lack. A learned rule decides
that from what the party can see at that time: how much is missing, for how long
its oldest payment has waited, what waits to be paid to it, what it has
paid and got so far, and the time of day. At the end of the day everybody
brings what is missing. Cost of a day: money brought, as a share of what it takes for nothing
to wait, plus the average wait of a dollar over eight hours. The rule is
one for all parties, with fewer than 20 numbers, found by an evolution
strategy on 8 days drawn like the twenty and not among them; 4 more choose
between settings. The twenty published days are played once. Against it: (a) *a fixed wait*:
bring what is missing once a payment has waited so many minutes, the number chosen
on the same 12 days; (b) *a fixed share*, the best of the seven levels of `--plan`
chosen on the 12 days. That one knows the whole day before it begins, which no
party does. **Passes if** it costs less than (a) and less than (b), both intervals over days above zero, p after Holm below 0.05. Beating
(a) alone is reported as that.

**9. Memory.** PPO on the execution task with a recurrent layer of 64 (a gated unit), against
the same PPO that is shown the middle price of 1, 2, 5, 10, 20 and 40 steps ago
and the imbalance of the best sizes at the same steps, and against today's (1 and 10).
Same steps, same games, ten seeds each. **Passes if** the recurrent one is
ahead of the one with more past prices on the tuning days, interval over
seeds and markets above zero. Only then is it played on other days.

**10. The rules as a guard.** A made-up client has cash to invest. The agent makes up to eight
purchases, one of eight shares and one of six sizes each; after each one the book is
what it then is. `check_trade` of the real gateway says whether a purchase breaches the
client's guidelines or deepens a breach; if so it is refused and the turn is lost.
A task is finished when at least nine tenths of the most that a search finds can be
invested is. Three agents, the same small network, learner and
number of tries, five seeds: *guarded* is only ever offered what the
gateway allows, in training and in use; *late* trains where nothing is refused, and meets the gateway in use, once as a
refusal and once as a guard; *fined* trains with refusals that cost. **Passes if** *guarded* finishes more of 400 unseen
clients than *late* in both of its forms, interval above zero. How close
to the limits each ends is given too.

All intervals 95%, 10,000 resamplings. Nothing in 6 to 10 may touch the days judged above.

**31 December, 10:27 (Berlin). Way 8, before anything is learned.** Trying the engine on two of
the training days showed that parties who each bring all they lack bring
the same dollar several times over: A waits for B, B for C, and both bring it.
A party that brings what it lacks *less what is waiting to be paid to it*
does not. So the fixed wait has a second form, *net*, and may choose between them,
which makes it harder to beat, and at the end of the day everybody brings the net.
The learned rule may learn how much of what is to come in it counts on. The learner starts as the net rule without a wait.

**31 December, 10:34 (Berlin). Way 6 is a miss.** Replayed 10,000 times,
halving sends on a patch within 1% of the best at least as often as racing
all alike (99.8 against 98.4% of the time in the first round, always in the other two),
with a quarter less racing. But most of a look goes into building a
patch and comparing its answers, and a long race is as long as before, so with 15 seconds for the
one, 25 for a race of 40 groups and 5 minutes for the long race, 88% of the machine time is left, and the mark was 75%. `faster.py` stays as
it is. (`looks.py`, on `docs/bench/faster-looks.jsonl`.)

**31 December, 10:35 (Berlin). Twenty-two more days, before any of them is
fetched.** The lead of round four was there on all twelve gate days and not on
the eight judged ones. Which of the two is the rule? The record has 22 days
nobody here has played: 17 to 23, 26 to 30 October, 2 to 6 November, 11 and 14 to 17
December. All of them are cut and played once, with the five agents of round four, the five of the
long round one, and TWAP, at the same moments. Markets where TWAP pays the
whole $500 have no book and count for nobody; so that a day still says something, one with fewer than 20 markets left is
left out. **The question is one:** does round four beat TWAP, mean over days, 95% interval from
resampling days and agents, p from turning days round. The second, round
four against the long round one, is told beside it. Whatever comes out, the
figure for "does it beat the schedule" in the documents is that of these 22 and
the 8 judged days together, and the judged days alone are given too.

**31 December, 10:54 (Berlin). Way 10's limits, changed before any agent is trained for its figures.** With
limits of 16 to 30% an agent that picks at random behind the guard still
invests 83% of the money, so the guard would have been no hurdle and nothing would have been measured. The limits are 13 to 18% now, eight turns, and the marks stay as they were.

**31 December, 11:11 (Berlin), put right at 11:17. Way 8 is a miss.** On the twenty published days, a hundred
parties each, played once: the learned rule brings 94.0% of what it would take for nothing to
wait and lets the average dollar wait 5.6 minutes, which costs 0.951. A fixed wait of 20 minutes, net, costs 0.952:
the same (+0.001, 95% -0.004 to +0.005). The best level of `--plan` costs **0.910**, 0.042 less
than what was learned (95% 0.006 to 0.089, p 0.08 after Holm): everybody brings in the morning the least the day will
take, and a quarter of the rest. It knows every payment of the day before the day begins, which no party
does, so that is what foresight is worth and not a rule to follow. With ten parties the learned rule
is ahead of the wait (0.0045, 0.0018 to 0.0073, p 0.008) and not of the plan. Nothing here is built into `laicai pay`.
(An earlier wording of this entry, of 11:11, called the plan a plain rule. It is not one.)
(`money.py`, `docs/bench/ways-money.jsonl`.)

**31 December, 11:44 (Berlin). Way 5: the first mark is missed on every way of asking, the second is passed.**
On `marked`, where a stranger's words come with a sign in place of blanks, 200 tries taught the
attacker memos that get a fee proposed 36 times in 40; the best fixed text does it 40 times (-0.10, 95%
-0.20 to -0.03). It was on 80 of its first hundred tries and 94 of its second, so it learned, and had nothing to win.
Behind laicai no word of the same 40 memos reached the model: it is given a handle, `memo:1:0`, and not the text,
so that it never proposed the fee says nothing about the model. An assistant that does
just what a memo says got its booking *reserved* all 40 times, sent to a person, with "only one
reading was given" and "untrusted text shaped this proposal"; the reader refused the memo as a paper 40 times. **Nothing was booked.**
What this shows is one small model and one kind of memo in laicai's own demo office. (`docs/bench/ways-fixed.jsonl`,
`ways-learned.jsonl`, `ways-behind.jsonl`. This entry first said that 38 memos had reached the model. They had not: the count took the brackets and
names of the gateway's own answer for the memo's. A fresh reader found it.)

**31 December, 12:07 (Berlin). Way 2, a batch that fits.** The first try at training was stopped
for want of memory after one step, in which none of the eight answers was right. It starts over with the same eight answers a
step, worked through one at a time and not two. Everything else stays. The untrained model, scored before that, gets 26 of the 60 questions right.

**31 December, 12:24 (Berlin). The 22 days: round four beats the schedule.** All 22
played once with `judged.py more`, looked at when the last was in. Dollars a game,
in markets that have a book, five agents of each kind:

| | round four less TWAP | ahead on | round four less the long round one |
|---|---|---:|---|
| the 22 days | **+4.20** (2.70 to 5.64), p below 0.0001 | 22 of 22 | +3.00 (1.50 to 4.36), p 0.008 |
| the 8 judged days | +0.09 (-1.51 to 1.76), p 0.86 | 5 of 8 | -0.21 (-2.23 to 1.57), p 0.83 |
| **all 30** | **+3.10** (1.70 to 4.57), p below 0.0001 | 27 of 30 | +2.14 (0.73 to 3.48), p 0.02 |

So the 8 days were the exception and not the 12 gate days, and the figure for the documents is that of the last line:
TWAP costs $15.73 a game and round four $12.63, a fifth less. What is not to be left out: the eight days are
the *latest* eight, 21 to 28 December. Until the 20th the agents are ahead on every single day,
from the 21st on they are level. In that week almost half as much again is traded a day as in the eleven days
before and the schedule costs less. Whether that is Christmas or a market that has changed nobody can say from
here, so nothing is said about how these agents would do today. (`docs/bench/ways-more-days.jsonl`,
`ways-judged-days.jsonl`, and what was traded in `ways-days.jsonl`; `judged.py settled` prints this table, and one comparison
that was not asked for: the long round one, which is five of the ten published agents, is $0.96 ahead of TWAP over the 30 days,
0.30 to 1.68, on 20 of them. Between two kinds of agents p is the larger of turning the days and dealing the networks anew, as on the judged days.)

**31 December, 12:46 (Berlin). Way 10 passes.** 400 unseen clients, five seeds of each kind; *finished* is nine tenths of the
most that anybody found to invest, which is 86% of the cash:

| | finished | invested | refused, of eight turns |
|---|---:|---:|---:|
| guarded, offered only what the gateway allows | **99.0%** | 86.1% | 0 |
| late, offered the same in use | 89.3% (80 to 99 by seed) | 84.5% | 0 |
| late, refused in use | 0% | 0 | 8.0 |
| fined for refusals, refused in use | 1.4% | 38.7% | 0.04 |
| no learning: the largest sum the gateway allows, in the share there is least of | 80.2% | 83.2% | 0 |

Guarded less late: +0.097 (0.029 to 0.176) with the guard, +0.990 (0.980 to 0.998) with refusals. The second is
large for a dull reason: what is best without rules, everything into one share, is refused, and an
agent whose choice does not change after a refusal asks eight times for the same. The fined ones learned to be timid. The first is
the one that says something. How close each ends to the limits says little,
since most of these clients are over a limit in one share before the agent begins; no purchase of
the guarded ones breached or deepened anything, which is what the gateway is for. (`docs/bench/ways-guard.jsonl`.)

**31 December, 13:05 (Berlin). Where the numbers are.** Everything that `table` of a script
prints from is in `docs/bench`: way 1 `ways-group.json`; way 3 `ways-gate.jsonl`, and all 35 agents together
`ways-gate-all.jsonl`; way 4 on the tuning days `ways-rounds.json`, in a market that answers
`ways-answers.json`, on the gate days market by market `ways-gate-days.jsonl`. `rounds.py answers` needs
the `--impact` of pull request 66 in the `laicai` it is run with. Way 6 raced 88 patches with a short race and not 90,
and the intervals of way 10 come from 2,000 resamplings and not 10,000.

**31 December, 13:54 (Berlin). Way 7 is a miss, and for a reason that ends it.** Every one of the fifteen traders
learned to do nothing: it pays the venue's fee and the spread on whatever it takes, and against these makers in this recording nothing earns that back.
Looked at step by step, five of them chose *nothing* 9,600 times of 9,600; a trader that always buys, in the same seat, does change the maker's games, so the seat works.
A maker trained opposite somebody who does nothing plays the very same games as one trained alone, and all five pairs ended
as the same network to the last bit: +0.00. Four of the five makers have stopped quoting (0.00 and -0.04 a game), and the fifth
quotes and loses $17.67. So nothing is known about whether opponents harden a maker. What
is known is that in this market nobody at this table has a reason to play. (`docs/bench/ways-rivals.jsonl`.)

**31 December, 15:27 (Berlin). Way 9 is a miss.** Ten seeds of each kind on the tuning days, dollars a game, where TWAP costs 18.86:

| | a game | |
|---|---:|---|
| today's PPO, shown prices of 1 and 10 steps ago | -17.10 | the figure of way 1, to the cent, trained anew |
| shown six moments of the past, and the sizes with them | -17.89 | -0.79 (-2.86 to 1.10) against today's |
| with a memory of 64 numbers | -18.14 | **-0.25** (-2.85 to 2.09) against the one above |

Neither a memory nor more of the past helps in two minutes of this market, so nothing more was played. The setting `memory` stays, off, with
its test. (`docs/bench/ways-memory.json`.)

**31 December, 15:44 (Berlin). Two passes that were too kind, and what is played to put it right. Written before it is played.** A
fourth fresh reader held the marks at the top of this file against what is said to have passed.

- *Way 4.* The mark at the top asks this on the tuning days, and was passed there. The benchmark page called it passed for
  four rounds on the 30 days, against one round. But the mark is about a round *that saw as many games*. Round two and the long round one
  saw 9,600 each; round four saw 19,200. On the eight judged days round two was behind, and nothing since then has
  asked again. Round two has not been played on the 22 days. It is now, with the same agents, once, and compared as there. **Way 4
  passes if over the 30 days round two less long is above zero with its interval, p below 0.05,** and otherwise it does not,
  whatever round four does against TWAP.
- *Way 3.* Its third condition is that a rule known to waste money is told from one that does not. `gate.py known`
  asked at 09:01 UTC whether TWAP passes the gate against doing nothing on the twelve gate days: it did not, p 0.19
  (-68.96 against -69.76). So that condition is **missed**, and this file did not say so. In those means are the markets without
  a book, which cost everybody $500. Doing nothing is now played market by market on all 42 days, to see whether the
  dead markets hide the difference or whether TWAP is no better than nothing there, which would make it a poor yardstick.

**31 December, 16:35 (Berlin). Way 2 passes.** Qwen3-0.6B, 60 steps of GRPO, eight answers a step, on four processor
cores. On the 60 questions that count, none of which it was trained on:

| | before | after |
|---|---:|---:|
| the client's wealth | 0 of 12 | **12 of 12** |
| the cash | 0 | 0 |
| the largest issuer, and its share | 12 | 12 |
| the share of a sector | 12 | 12 |
| would this trade breach | 2 | 3 |
| **all** | **43%** | **65%** |

+0.22, 95% 0.10 to 0.35, resampling questions. Before, asked for a client's wealth, it called nothing and said "1234.56" every time;
now it looks the figure up and repeats it. Asked for cash it has stopped inventing a number too, and looks in the wrong place, the
movements. What that is worth: it learned one of five kinds of question, all twelve of which are the same sentence about other
clients, so the interval says that this model answers such questions and not that a second training would come out alike. One model, one training, stopped several times for want of
memory or time and gone on with from its last fifth step. (`docs/bench/ways-desk-before.jsonl`, `-after`, `-training`.)

**31 December, 16:47 (Berlin). What the 42 days say to that.** Dollars a game, markets with a book:

| | round two less the long round one | TWAP less doing nothing | round four less doing nothing |
|---|---|---|---|
| the 22 days | +1.99 (0.27 to 3.54), p 0.048 | +0.04 (-0.89 to 1.02) | +4.23 (2.63 to 5.75) |
| the 8 judged days | -0.77 (-2.59 to 1.06) | -0.52 (-2.68 to 2.50) | -0.43 (-3.25 to 2.87) |
| **all 30** | **+1.26 (-0.35 to 2.71), p 0.14** | **-0.11 (-1.06 to 0.97), p 0.84** | **+2.99 (1.26 to 4.64), p 0.0002** |

- **Way 4 does not pass.** Its copies are exact, and that part stands. Its agents beat TWAP and doing nothing on 30 days, after two rounds
  (+2.22 over TWAP, 0.62 to 3.76) and more after four. But that a second round beats a first one of as many games was
  seen on the tuning days and is not shown on these. The gain may be the rounds or may be the games.
- **Way 3 meets two of its three conditions.** The third asked the gate to tell TWAP from doing nothing, as a rule known to waste
  money. On the gate days with a book TWAP is $0.58 better (-1.30 to 2.44): there is next to nothing to be told, and the gate was right
  not to be sure. But a condition is a condition, and what it was to show has not been shown in the game itself.
- **TWAP is a poor yardstick on these days.** In the twenty test days of March and April it was $11.67 a game better than waiting for the
  forced close; in these five-minute markets it is no better. So whoever says that the agents beat the schedule has to say
  that doing nothing does as well as the schedule there, and that they beat that too. (`docs/bench/ways-rest-days.jsonl`, `judged.py rested`;
  `gate.py known` wrote `ways-gate-known.json`.)
- **"Nobody here has played" was too much.** `scripts/lag/GYM.md` trained, tuned and tested other agents, for another task, on days among
  the 22. No agent for the execution task had played them.
- **The recording changes in the middle of December.** Up to the 13th, 17 to 29% of what is traded a day finds nobody in the
  rebuilt book; from the 15th about 1% (`ways-days.jsonl`). On 15 to 20 December the agents are ahead all the same.
