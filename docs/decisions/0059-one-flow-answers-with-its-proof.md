# 0059: One flow answers, and brings its proof

Status: accepted (2026-12-30). The reading behind it and the twenty changes it
carries are in [design 0005](../design/0005-money-as-a-graph.md).

How much of this money can have come from there? Which line of the statement
is which of the book? Which account should pay which bill, and if they cannot
all be paid, why not? Each is a question about sending as much as possible
through a network, as cheaply as possible.

## What was decided

**One solver, `laicai_lens::flow`,** in whole numbers. It measures the cheapest
way to every place, fills all ways that cost just that, and measures again.

**An answer is not believed, it is checked.** What comes back is how much goes
through each arc, a set of places and a price for each place. `verify` reads them
in one pass and knows nothing of the search. No more can be sent, because all that
leaves the set is full. It costs no less, because no arc with room left leads
uphill by more than it costs. `trace`, `pair` and `fund` check before they
answer, and refuse to answer if the check fails.

**The proof is also the explanation.** The set that shows why no more can be
sent is, in `trace`, the payments the money cannot get past, and in `fund` the
bills that nobody can pay and all that can reach them.

**"Sure" has a meaning.** `pair` calls a pair sure if every way to pair as many
lines has it, whatever their days and words, which is read from what is left of
the network. Or if the two share words that no other line either could be shares
as many of. That one pairing is cheapest is not enough: the costs are ours, and a
day's distance proves nothing.

**What nobody knows counts against the answer's comfort.** For a reviewer, the
most that can have come from a watched account is never smaller than the truth.
Where the hour of a line is unknown, or which of two others paid it, it is taken so
that the figure is larger.

## What was set aside

- **One solver for the clearing too.** `laicai net` cancels loops in graphs of
  hundreds of thousands of debts, and its own solver is made for that. The oldest
  debts go first by a second pass over what is already the most.
- **A score for each account or pair,** ranked or learned. Nobody can check
  one.
- **A solver from outside.** The fast ones are C++ or work in floating point, and their
  answer would need the same check.
- **Telling the agent.** What a payment completes, touches or repeats is
  shown to whoever approves. The agent talks to the client.

## What it costs

`fund` finds no plan whose fees do not grow with the amount: that problem is hard,
and a cheapest plan could not be proved in time. `pair` refuses a statement
where too many lines are alike. `trace` reads its file each time and keeps
nothing.
