# 0084: A game is copied, a gate counts every try, and the books can teach

Status: accepted (2026-12-31), and built.

Kartik asked for the ten best ideas of reinforcement learning for laicai, then
for the first five to be tried until there is no reasonable doubt what they do, and then for the other five.
What each had to show was written down before any score, in
[the protocol](../../scripts/race-gym/PROTOCOL.md); the numbers are in
[the benchmarks](../benchmarks/gym.md#ten-ideas-from-the-literature).

## What was decided

1. **A running game can be copied (T12).** `laicai gym` takes two more
   requests: copy the game of one table to others, and play a step at some
   tables only. The copy ends to the byte as a replay from the start would.
   To ask what another choice was worth, the common beginning is played
   once. A record holds the copies too, and `gym check` counts them, since a
   game that was copied was tried in more ways than one. Records are now of a
   second kind, which an older laicai refuses instead of leaving the copies
   out; records of the first kind are read and gone on with as before.
2. **An agent takes its rule's place only on days kept for that (T13).**
   This takes back point 3 of [0048](0048-an-agent-starts-as-a-rule.md).
   A day is one number; all agents that were tried are judged together, by
   turning the days round every way there is.
3. **On the books a language model is paid for what the signed log shows
   (T14).** `laicai_gym.books` makes up an office from a seed and asks about
   it. Nobody grades: a second gateway knows the answer, and the log says
   whether this agent was served it.
   A model of 0.6 billion parameters learned there, on four processor cores, to look a client's wealth up where it had
   made a number up.
4. **What did not help is not here.** PPO paid against its group, a memory, more seats in one book, the
   attacker, the learned timing of payments and the halving of the search for faster code missed their
   marks. They were built, measured and taken out again before the release: an option that nobody should
   switch on is one more thing to keep working. [Their code and results](https://github.com/zauberstern/laicai/tree/6fc8a65/scripts/race-gym) are in the history.
   A second round of rollouts stays (`--agent` of `laicai_gym.teach`): it costs a flag, and the agents of
   four rounds did best, though the rounds are not shown to be why.
   For those agents the gate, the 22 unopened days and the 8 sealed ones have now been used; they are
   an experiment in this repository, no default of anything.
5. **Rules come before learning.** An agent that will meet the gateway learns behind it: offered only what
   `check_trade` allows, it finished 99% of 400 unseen clients, and one that met it only in use 89%, behind the same guard.

## What it costs

- An answer on the books in words the desk does not know is refused, also if
  it is right. The first version read free prose. It paid for "it would not
  breach" after a right yes, and refused right letters in another order; a
  reviewer who had not seen the work found that within minutes. Now every
  question says how it wants to be answered.
- The gate needs days, and they run out. With four nobody passes. On twelve
  it sees an edge of $2 a game two times in three. In the game itself it could not tell the schedule from doing nothing,
  which are $0.58 a game apart there. And it let ten agents through on
  twelve days who on the next eight were level with the rule: it bounds how often luck passes, and
  says nothing about tomorrow's market.
- Copying saves less time than was hoped, since most of what a game costs comes after the moment that is
  asked about.

## What was considered

- **The gate by t-test,** for each agent alone with Holm's correction. The
  agents win and lose on the same days, and turning days round for all of
  them alike takes that into account and assumes no shape for a day's gain.
- **A reward from a second model that reads the answer.** It would take any
  wording, and could be talked into things.

## What would change our minds

Days after 28 December 2026. If the agents of round four are ahead of the schedule on a month of them, the
newest week was Christmas; if they are level, it was the market, and the gate has to ask for recent days.
A market where taking pays, or a venue without a fee, would be reason to try opponents (idea 7) again.
