# The testing campaign of the training ground

Rules written on 31 December 2026, 10:34 (Berlin), before any run but a trial on two days.

**What is tested.** `laicai gym serve` and `check`, as a release build, on
every recorded day there is: the benchmark's 9 for training and tuning, its 20 test days, 10 April,
and the 42 of the record that `scripts/lag` uses. And the desk of `laicai_gym.books`
on 7,000 made-up clients that no test and no training has used, seeds 2,000,000 on.

**How.** `campaign.py`, whose first lines say what has to hold. The seed of a day's
storm is its date. A failure is a defect until shown otherwise; it is
mended, a test is written that would have found it, and the *whole* campaign starts over. Every
failure is listed below, also one that was the campaign's own fault.

**Old numbers again.** On the test days the rules TWAP, waiting and doing
nothing, and those published agents of which the networks are kept, have to score what they
scored in `docs/bench`, to the last digit there. The days were opened before, nobody
chooses anything by them, and no new agent is played on them.

**Speed.** The release before this work and this one take turns, ten rounds, on the
same eight markets, steps alone and training, with nothing else running. A program made by others is raced again only if it can be fetched
here; if not, its figures stay those of the day they were measured, and the page says so.

## What went wrong

- In the trial: the campaign counted only the requests that were taken, and the record keeps
  a request that is refused as well, since it is written down before it is done. The
  campaign was wrong. It now expects the refused ones, too.

## What came out

31 December, 12:31 (Berlin), on the tree of commit `c1667c6` for everything in `crates/`:

- **72 recorded days, 5,031 markets.** 14,400 requests, 1,486 of them refused; 5,236 games started and
  5,385 copied; 144 kills, half of them with a torn record; 30,371 times the books of a table
  added up. Nothing differed. (`docs/bench/gym-campaign.jsonl`.)
- **7,000 made-up clients.** The honest solver was paid 7,000 times, a guess without looking never.
