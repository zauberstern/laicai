# Holdings without a price

A share has a price every second the market is open. A stake in a buyout
fund has a letter from its manager four times a year, saying what the
manager thinks. A farm has whatever was paid for it in 2019. Wealth
software tends to put all three in one column called *value* and add
them up.

laicai keeps what it knows and what it was told apart.

## What the book knows

A commitment to a private fund is a promise, and the promise is in the
book. Five accounts hold it: money paid in, money sent back, the promise
itself, and the promise cut in two, what has been drawn and what can
still be called.

The uncalled account may not go below zero. So a capital call for more
than was promised is an overdraft, refused by the same rule that stops
cash being spent twice. A call waiting for a person's approval holds its
share of the promise the way a card authorisation holds cash, so two
calls cannot both draw the last hundred thousand.

When a fund sends money back and says some of it may be called again,
that part goes back onto the promise, and no more of it than was sent or
was ever drawn.

Nothing here needed a second engine. It is double entry, with two more
accounts.

## What the book was told

What the stake is *worth* is the manager's opinion. It is stored with
its date and quoted with its date. Between letters it is carried forward
only by money the book saw move: a call adds, a distribution takes away.
Nothing is marked up because a quarter went by.

A holding nobody has valued has no value on the page, and no rate of
return. It says so in words.

## A rate with no formula

The internal rate of return is the rate at which everything paid in and
everything got back would balance. There is no formula for it; everyone
searches, usually in floating point, usually stopping when the answer
looks settled.

laicai searches in 64-bit binary fixed point, rounds every product both
down and up, and comes back with two rates, a few billionths apart, that
the true one provably lies between. If the two agree to the digit shown,
the digit is right.

Some cash flows fit two rates at once. Pay 16, get 100, pay 100, and
both 25% and 400% balance the books. Descartes' rule of signs and
Norstrøm's criterion say in advance whether there is exactly one rate to
find. When there is not, laicai names neither
([A8](../invariants/holdings.md)).

## Against the cash there is

A promise still callable is money that can be asked for on ten days'
notice. `private_assets` adds up what can still be called, in the
client's own currency, and sets it against the cash on hand. The part
not covered has its own line.
