---
name: making-it-faster
description: Use when asked to make laicai's market or book faster, or to optimise hot code. Proposals compete against the last commit; one is kept only if its answers are identical and a long paired race says it is at least 1% faster.
---

# Making it faster

A guess about speed is wrong more often than not. In the first search, 95
proposals were each believed to be faster by their writer, and a quarter
were slower or no faster. Four were kept, and on a day of orders the
search never saw one of them turned out to do nothing. The other three
made the market a fifth faster.

1. **Get two days of orders** (`scripts/race-market/README.md`). Search on
   one. Put the other out of reach, and use it once at the end.
2. **Say where the time goes.** `valgrind --tool=callgrind --cache-sim=yes`
   on `race laicai-venue`. Read the bytes moved as well as the
   instructions: a roomier hash index saved 2% of the instructions and
   cost 2% of the time.
3. **Write several proposals,** each a patch on the last commit that stands
   alone. Bold ones: a gain under 1.5% cannot be told from noise in the
   time there is.
4. **Look.** `scripts/faster.py look day.ops *.patch`, about 40 seconds
   each, with nothing else running.
5. **Read the best before racing it.** Ask what a hostile trader would do
   to it, and try that. The best-looking proposal of the first search kept
   prices in a sorted array. It was 11% faster on the recorded day and 100
   times slower with 200,000 prices.
6. **Try.** `scripts/faster.py try day.ops best.patch`. Commit it if it is
   kept, and start the next round from there. Whoever writes the next round is shown
   what every patch of the last one earned, the failures too.
7. **Use the other day once,** with `scripts/faster.py compare`. Take out
   what does not hold there. Then `finishing-a-change`.

Never edit `same.rs`, `faster.py` or a test in the same change as the code
they judge. Leave the journal, recovery and the `check` functions alone.
