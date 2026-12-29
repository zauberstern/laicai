# Can the lag be captured? The test, fixed before the answer

Written on 29 December 2026, before any price, fill or profit in the
confirming record was looked at. What had been looked at: its columns, its
dates and the delays of its two feeds. Changes made later are listed at the
end, with their reasons.

## The claim

Polymarket's bitcoin quotes answer a move of 5 basis points or more on
Binance after a median of 347 ms, and someone fast enough can trade in
between. The figure is from OpenMarket (arXiv 2607.26245). That paper
matches 28% of the moves, says it makes no claim about profit, and its data
end on 15 May 2026.

## Why the old record cannot settle it

Two things changed since. Polymarket holds an order that would trade at once
for a set time before it is matched, and anybody may cancel meanwhile:

| from | hold on crypto markets | source |
|---|---:|---|
| 18 February 2026 | none | trade press |
| June 2026 | 250 ms | changelog, 17 August |
| 17 August 2026, 11:00 UTC | 50 ms | changelog |
| 4 September 2026, 14:00 UTC | 150 ms | changelog |
| 18 December 2026, 15:00 to 16:00 UTC | 100 ms | Polymarket Developers |

And on 14 December the matching engine was replaced. So the claim is tested
on days traded under the rules that hold now, recorded by somebody else.

## Records

* **Exploring:** `gregyoung14/openmarket-btc-polymarket`, 32 dense days of
  March to May 2026, 15-minute markets, no hold. Already examined in
  December; it can suggest and cannot confirm.
* **Confirming:** `Fahri-5/updown-5m-polymarket-raw`, 5-minute markets,
  17 October to 28 December 2026. One machine, about 10 ms from Polymarket
  and 122 ms or more from Binance, stamps both feeds with one clock.
  * A: 17 October to 8 November and 10 to 13 December (hold 150 ms)
  * B: 14 December to 18 December 15:00 UTC (new engine, hold 150 ms)
  * C: 18 December 16:00 UTC to 28 December (new engine, hold 100 ms)

## The trade

1. The signal is the paper's: the Binance mid price differs by 5 basis
   points or more from what it was 1,000 ms before; then none for 5 s. Time
   zero is when the message reached the machine.
2. The market is the 5-minute one that is open. At time zero, at least 60 s
   are left and the ask of the side the move favours, as the machine then
   knew it, is from 0.10 to 0.90.
3. An order to buy that side, at no more than that ask, for what is shown
   there and at most 100 shares, is matched d milliseconds later against the
   book as the venue stamped it. d is the hold plus 10 ms for the way there,
   the way back and the thinking: 160 ms in A and B, 110 ms in C. What is no
   longer there at that price is not bought. The record already holds what
   everybody else took and withdrew in the meantime.
4. The fee is 0.07 p (1 - p) a share, for takers.

## What is measured

* M1: the middle of the quotes 30 s later less price and fee, in cents for
  each order sent; an order that buys nothing counts as zero.
* M2: the same, held until the market pays 1 or 0. This is money and M1 is
  an opinion, and M2 is far noisier.

Days are the unit: a bootstrap over days (10,000 draws) for intervals and a
sign-flip test over days for p.

## What counts as captured

In a period, M1 has p below 0.01 one-sided after Holm's correction over A, B
and C, **and** M2 is above zero with its one-sided 95% bound above zero. In
the control (the same moves, 60 s later) M1 must not be above zero.

**The window is called capturable today only if C passes.** If C fails, the
answer is no, whatever A, B and the old record say. If M1 passes and M2 is
undecided, the answer is "not shown".

## A second rule, allowed one shot

A better rule than the paper's may be fitted on October and November only.
It is then run on December once, with the same bar, and reported beside the
first whatever it says.

## Not tested here

That an order from laicai was ever accepted by Polymarket: none was sent.
Nor what makers would do on seeing us arrive again and again.

## Added on 29 December, after the first test was read

1. **What was seen before what.** C was extracted and judged first, by itself
   (NO), and then A, B and C together. The numbers of C did not change what
   was done to A and B.
2. **Period B is not one engine.** Polymarket launched its new engine on
   14 December and moved the crypto markets to it on 18 December, 15:00 to
   15:36 UTC. B is kept as it was written; its name for what changed on the
   14th is not to be relied on.
3. **Two more delays are printed**, 90 and 140 ms. They decide nothing.
4. **The record has 42 days**, not 41.
5. **The second rule.** `fitted.py` was fitted on 17 October to 8 November,
   five weights and one margin out of seven, the one with the largest sum of
   M1 at 160 ms. What it found is in `fitted.json`. Written down before it
   has been run on any day of December: it is run there once, on
   10-13 December, B and C, and is held to the same bar for C (M1 p < 0.01,
   M2 bound above zero, both at 110 ms). One rule is one test, so there is
   nothing to correct for. Whatever it says is reported.
6. **Three mistakes in `judge.py`, found after its first verdict** and put
   right; no verdict changed. Feeds that arrived out of sequence were not
   sorted. A share at exactly 0.10 was turned away because 1 - 0.9 is less in
   floating point, 18 orders in all; A went from 5.15 to 5.12 cents. The
   sign-flip test missed exact ties, which only mattered to `fitted.py` on
   the four days of 10 to 13 December: p there is 0.064 and not 0.0001.
7. **After a review by an agent that had not written any of it** (the same
   day). An order is now for what the machine saw offered, as point 3 of the
   trade always said; both programs had taken what stood at the match. A
   quote older than five seconds is no longer traded on (31 orders). A
   quote's time at the venue is never later than its arrival. `fitted.py`
   reads the feeds sorted, as `judge.py` does since point 6; the December
   days had no such disorder and its results there did not move, and
   `fitted.json` was not fitted again. A: 5.12 to 5.13 cents, C unchanged
   at -0.26; no verdict changed.
8. **What M2 is.** "Until the market pays" above is too much. The round's
   end is read from its last quote, in its last 20 s, above 0.90 or below
   0.10; the record's Chainlink column is empty. Rounds that ended between
   are left out of M2.
9. **B cannot pass.** Five days have 32 ways to flip, so their smallest p is
   0.031 and the bar is 0.01. B's "NO" is no finding.
10. **The clock favours the order by about 10 ms.** A quote's time at the
   venue is taken as its arrival less the fastest delivery, and the order's
   way there is the same again. Read the rows at 140 and 260 ms for it.
