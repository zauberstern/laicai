# 0063: The market answers an agent, if asked

Status: accepted (2026-12-31). Adds to
[0044](0044-agents-train-in-the-real-book.md); nothing changes unless it is asked
for.

An agent trained on a recording learns that size is free, because the
recorded price never moves. A public test for just this, the LOB-Impact Benchmark,
says how it should: by the root of what was bought, and half of it back again.

## What was decided

**The recorded orders are moved and nothing is invented.** When agents have
bought, every recorded order stands some whole ticks higher. No order is added,
no size changes, and nobody is made to trade with an agent. So the book stays the
market's own, every trade is booked, and a game still replays to the byte.

**Two numbers say how.** How much moves the price ten ticks, and how fast it comes
back. Both are whole numbers, and the root is an integer one. Ten and not one,
because in a market with fine ticks less than one contract moves the price by one.

**An order pays for its own push.** At first an agent traded at the price before
its order and the market moved after. Then buying and selling straight back earned
money, and a learner would have found that before anything else. Now each part of
an order trades where that part brings the price.

**Off unless asked for.** The figures we have published about learning were
measured without it.

**The queue guess has a second choice, and the first stays.** `gym build
--cancels drawn` gives a queue nearer the true one, as `gym measure` shows. A day
that was built before must come out the same, so whoever wants the new one says so.

## What was not taken

- A neural market. The benchmark's own all fail its test, and they need floats.
- A trained guess of who cancelled. A rule of one line closed most of the gap.

## What it costs

An agent that pushes the price and then waits for others to trade with it can still
earn from the push. We found no plain rule that ends that and lets others follow the
price. A move of the price, or of an agent's quote that is in its way, cancels and
sends every waiting order again, and the game's book remembers each: about 160 bytes
an order and a move, so a thousand moves of 2,000 orders take 320 MB. The two
numbers have to be chosen for each market, and `scripts/race-gym/impact.py` works
the first out from a day.

## What would change our minds

A record of large orders and what the price did after them, from the market an agent
is trained for. Then the rule should be fitted to that.
