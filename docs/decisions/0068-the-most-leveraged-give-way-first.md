# 0068: The most leveraged give way first, and an even cut is there for who asks

Status: accepted (2026-12-31).

A trader cannot pay and nobody buys the position. The venue takes it out of the
positions of those who won. Two papers on that ([sources](../design/0002-sources.md))
say how to choose, and venues do it by a rule of their own.

## Decision

**`laicai deleverage` works out two cuts and holds a venue to either.** By
leverage, whoever holds the most for what they are worth is cut first, down to one
common leverage. Evenly, everybody gives the same part unless that leaves more
unpaid at the price the caller names. The first is safe wherever the price goes.

**The answer is checked by a rule that does not know how it was found**, as a
clearing is. So the same checker reads a venue's own cuts, and names an account
that kept too much.

**It is a tool beside the market and not a part of it.** `laicai market` has
no debts, so nobody there can fail to pay.

## What was not taken

How much to cut, and models of where the price goes next. Both are guesses, and
the paper's own depend on figures only the venue has.

## What would change our minds

A market here in which people trade on credit. Then the rule belongs inside, and
the simulator has to drive it.
