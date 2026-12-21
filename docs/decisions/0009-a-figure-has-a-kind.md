# 0009: A figure has a kind

Status: accepted (2026-12-21)

The claim checker used to ask one question of a number in a draft: has
this session served a figure that rounds to it? After a few hundred
served figures the answer drifts towards yes for almost any number,
because somewhere there is a position worth 4,200.00 to back a claimed
return of 4.2 %.

So a served figure now carries what it measures: money in a currency, a
ratio, or a plain count. A number followed by a percent sign or basis
points is backed only by a ratio. A number with a currency next to it is
backed only by money in that currency. A bare number may still be backed
by anything; text does not always say.

The same change let the calculator keep its promise. `calculate` adds,
subtracts and divides figures the session has served and nothing else,
and its results become facts of the right kind: euros plus euros are
euros, a share is a ratio.

Cost: `Fact` replaces `Decimal` in the checker's interface, and every
place that records a figure has to say what it is. That is the point.

What it does not do: check that the sentence around the number is true.
"NAV rose to 4.2 million" passes if 4.2 million was served, whether or
not it rose.
