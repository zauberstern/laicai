# 0044: Agents train among the orders of a recorded day, in the market's own book

Status: accepted (2026-12-25), and built.

Somebody who wants an agent that trades trains it in a simulator. The
fast ones keep their own quick order book in arrays on a graphics card and
their own idea of what a trade does to a balance, and the exact ones
simulate a thousand traders and take a tenth of a second for a step.
laicai already had an order book that is exact and faster than the ones we
raced, and a ledger that settles every trade. The question was whether
those two can be the simulator.

## What was decided

1. **A game is the market's own order book and a book of its own.** There
   is no second matching engine for training and no short cut for money: an
   agent's order goes through the code that a venue runs, and every trade
   and fee is a booking. What an agent scores is what is in its accounts.
   The recorded orders go the same way. They belong to three parties:
   those who wait to buy, those who wait to sell, and those who take.

2. **The recording is not rebuilt from guesses about trades.** The feed of
   a market says that size went, not why. Only one drop in a hundred is a
   trade in the market we looked at, and an agent whose orders wait lives
   or dies by the difference. So a drop is a trade only where the chain's
   own record of fills has it, and a cancel everywhere else.

3. **What is open at the end is closed in the book.** The usual way to end
   a game is to value what is held at the middle price, and an agent learns
   to end with a lot of it. Here the position is traded away at what that
   costs, fees included, before the score is read.

4. **It is a module of `laicai-market` and a command of the binary, not a
   crate.** It needs `core`, `book` and the order book beside it, which is
   what `market` may depend on, and nothing else needs it.

5. **Python talks to it over a pipe.** `laicai gym serve` reads whole
   numbers from its standard input and answers with whole numbers, many
   games a request. No Python binding, no unsafe code, and no floating
   point on our side of the pipe; a training run needs the binary and
   numpy. A round trip for sixty-four games takes about 40 µs, a step of
   them about 2 ms.

6. **A request is written down before it is played,** if a record is asked
   for. A killed server goes on from it, and `laicai gym check` replays a
   run that somebody else claims.

## What it costs

- A game that starts late in a market has to play the recording up to that
  moment. Points a minute apart are kept in memory, so that at most a
  minute is played. A day of forty markets takes about 130 MB, and each
  game about half a megabyte more.
- Every game has a book of its own, which is what makes a step cost
  microseconds where a graphics card shares one instruction among
  thousands of games. On a processor laicai trains about twenty times as
  fast as an open simulator made for graphics cards; on a graphics card
  it has not been compared, and we expect to lose there on steps a second.
- Of the two tasks only one is a good test so far. Agents learn to buy and
  sell to a goal better than doing nothing, if worse than a plain
  schedule. In the other, making a market, nothing we tried beat not
  quoting, and most networks learn just that.
- A record is not locked against a second server. A second one is noticed
  when it writes and stops the first; two that write in the same instant
  spoil the record, and both stop.
- The recorded orders do not react, unless they are asked to by one plain
  rule ([0063](0063-the-market-answers-if-asked.md)).

## What would change our minds

- A measurement on a graphics card in which the difference is so large
  that exactness is not worth it for training. Then the arrays would train
  and this would judge.
- An agent whose score here and in a venue differ by more than the
  recording not reacting explains.
