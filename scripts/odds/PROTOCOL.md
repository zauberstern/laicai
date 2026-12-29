# Are Polymarket's prices fair? The test, fixed before the answer

Written on 29 December 2026, before any file of the record below had been
read beyond the columns and one day's counts (20 December: 53,139 rows, of
which 1,557 resolved).

## The question

On every binary market of Polymarket, not only the five-minute ones: does
somebody who buys at a given price get what the price says, after the fee?
Two old claims are tested. Longshots are overpriced and favourites
underpriced; and whoever takes loses to whoever rests.

## The record

`TimeSeventeen/Polymarket-v2`, layer `daily_aligned`, at revision
`62cc8c79ff5990703f1f02999ed88c48df1c108b`: every fill on the two older
exchange contracts from 3 April to 28 December 2026, with the fee paid and,
where the market has resolved, the outcome that won. It is licensed for use
that is not commercial. Nothing of it is kept in this repository but sums.

Every fill is read from the taker's side as a purchase of one of the two
outcomes: a sale of one at p is a purchase of the other at 1 - p. Its
result for a share is 1 or 0, less the price, less the fee that was charged.
The maker's result is the opposite without the fee. Only fills of markets
that have resolved count. A fill counts for at most 100 shares, so that a
rule is what a small account could have done beside each of them.

## Days

* **Design:** fills from 3 April to 30 September. Anything may be tried.
* **Held out:** fills from 1 October to 30 November, in markets resolved by
  28 December. Rules go into `frozen.json`, at most five, and that file is
  committed and pushed before any of them is run there. Each is run once.
* December is thin in this record, because new markets moved to a newer
  contract; it is reported beside the others and decides nothing.

## What a rule is

A side (take, or rest against takers), a range of price for the share that
is bought, and optionally a category and how long before the market closes.
Nothing that was not known at the moment of the fill.

## The bar

A rule passes if, on the held-out fills, its mean result for a share is
above zero, with p below 0.01 by flipping the signs of whole days (the day
of the fill), corrected by Holm over all frozen rules; and the lower end of
a 99% range drawn over whole markets is above zero; and it is ahead in at
least seven of the nine weeks.

## What this cannot show, said beforehand

* For a taker rule, that the same price was there for one more buyer. A fill
  shows the price existed for the one who got it.
* For a resting rule, that a newcomer's order would have been the one that
  was filled. What makers made together is the most a place in the queue is
  worth, not what joining it pays.
* Markets that have not resolved are left out, and those are the long ones.
* Money tied up until a market resolves costs something, and is not charged.
