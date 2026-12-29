# What still pays? The test, fixed before the answer

Written on 29 December 2026, after `scripts/lag` found that taking stale
quotes on Polymarket's five-minute Bitcoin markets has not paid since
14 December. The question now is wider: is there any rule on these markets
that pays under the rules of today?

## What has been seen already, and what has not

The record is the same: `Fahri-5/updown-5m-polymarket-raw`. Of the days
since the change of 14 December, these results have been looked at, on all
days to the 28th: what a taker makes after a Binance move, what the same
taker makes a minute late, what one fitted rule for takers makes, and what
other people's taker trades made. Nothing a resting order would have made
has been looked at on any day.

## Days

* **Design:** 14 to 22 December. Anything may be tried here, as often as
  wanted, and all of it is called exploring.
* **Held out:** 23 to 28 December, six days. Each rule that is carried there
  is written into `frozen.json` with every number it needs, and that file is
  committed and pushed before the rule is run there. It is run once.
* **Forward:** days after the 28th, as the recorder publishes them. They did
  not exist when the rules were frozen, and are the only test here that
  nobody could have bent.

The days before 14 December are another market and prove nothing of today.

## The family

1. Resting orders at the best price on both sides, withdrawn when Binance
   moves against them.
2. The same one tick inside the spread, where there is room.
3. The same, leaning against what it already holds.
4. Buying the favourite late in a round, when Bitcoin is far from where the
   round opened.
5. Whether prices are fair on average: what a share at each price turned out
   to be worth, and so whether buying longshots or favourites pays.
6. Following, or fading, what takers on Polymarket itself just did.
7. Kalshi's Bitcoin markets against Polymarket's, if a record of both at
   the same moments can be found.

More may be added while designing. Every one that was tried is reported,
with what it made on the design days, also those that were dropped.

## How a resting order is filled in a replay

The record has the best bid and ask with what waits there, and every trade.
It does not say whose orders they are. So a resting order of ours:

* arrives 20 ms after the machine decided, and is withdrawn 20 ms after the
  machine decided that;
* joins behind everything shown at its price at that moment. If its price
  is not the best one then, it is behind everything shown there when it
  next becomes the best;
* moves forward only when a trade happens at its price. Nobody ahead of it
  ever cancels, which is the worst case;
* is filled in full by a trade at a worse price for the taker;
* is small: 20 shares, so that taking it out of the trades of the day
  changes little.

Makers pay no fee and any rebate is left out. Takers pay 0.07 p (1 - p).

## What is measured, and the bar

Money for each round a rule was active in, with what it holds at the end
valued at how the round ended (its last quote, in its last 20 s, above 0.90
or below 0.10; otherwise that last middle price). Beside it, the same with
each fill valued at the middle 30 s later.

A rule **passes the held-out days** if it is ahead on all six by both
measures, and the lower end of a 99% range over blocks of one hour is above
zero by both. Six days up of six is luck once in 64, so passing is called
"promising" and nothing more. A rule is called **confirmed** only when it
has also been ahead over at least ten forward days, with p below 0.01 by
sign-flip over all its days since the 23rd, corrected by Holm over every
rule in `frozen.json`.

## Not tested here

That any order of ours was accepted: none is sent. What other makers do
when another one joins. Rebates, gas, and the cost of money tied up.

## Added on 29 December, after exploring

1. **Nothing was frozen.** No rule was ahead on the design days in a way
   worth carrying, so `frozen.json` is empty and 23 to 28 December have not
   been opened for any rule of this family.
2. **Two things were added while designing,** and are reported with the
   rest: how much of what is shown an order joins behind (`ahead`; 1 is the
   rule above, 0 is nobody, which no real order gets), and selling only the
   cheap share. The maker's rebate, a fifth of the taker's fee by
   Polymarket's documentation, is printed beside the results and is not in
   the dollars.
3. **Not tried:** following or fading takers as a rule of its own (the
   table of everybody's taker trades stands in for it), and Kalshi against
   Polymarket, for which no open record of both books at the same moments
   was found. The largest Kalshi record on Hugging Face asks for access.
