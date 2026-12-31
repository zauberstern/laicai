# 0069: Odds are held to what the venue says, never to a guess

Status: accepted (2026-12-31).

Bets on one event are tied together: of three teams one wins, so a dollar on each
cannot cost 96 cents. A paper on such ties found many by having a language
model read the questions, and solved them with a general solver
([sources](../design/0002-sources.md)).

## Decision

**A person or the venue says how bets are tied.** `laicai odds` takes four
sentences: exactly one, at most one, at least one, and if this then that. A sure
gain that rests on a guess is a wager.

**Every answer carries the orders that prove it**, and what they bring in the
worst case that the sentences leave. That sum is worked out from the orders
alone.

**One sentence at a time.** For each, the best orders are found exactly and to
the last unit, and "if" is also followed along any chain. What only several sentences
contradict together is not looked for, and the manual says so.

## What it costs

On two months of a real venue's books there was hardly anything to find, a
thousand dollars without a fee. That is
[published](../benchmarks/strategies.md#bets-that-belong-together) with the rest.

## What would change our minds

A venue whose ties have another shape, and enough of them to pay for a solver.
