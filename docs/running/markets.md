# Markets

`laicai market`, `laicai lag`, `laicai replay`, `laicai deleverage`
and `laicai odds`. [The rest of the manual](../RUNNING.md).

## A market

`laicai market` trades one instrument between the traders a venue file
lists, and keeps their cash and units in a journal like any other:

```sh
laicai market --venue examples/venue.json --journal market.journal \
    --orders examples/venue-orders.jsonl --book
```

Each order is one JSON object on a line and gets one line back. It is on
the disk before that line is printed, so the next run finds every order
that was answered still waiting, and an order sent twice under one key is
placed once. Without `--orders` they are read from standard input. For
several instruments give a venue and a journal for each; the work is shared
between as many threads as there are cores, or `--writers`, and how many
there are changes no answer. `check-journal` reads these journals too.

There are no fees, no order lapses at a set time, and a trader's money is
kept apart for each instrument.

## Whether a slow market can be caught

`laicai lag` reads recorded days of two markets and says whether orders sent
when the first moved would have caught the second before it answered. It
sends nothing anywhere.

```sh
laicai lag --tape 2026-12-22.tape --tape 2026-12-23.tape --after 110,160
```

`--after` is how many milliseconds after the move reached your machine the
order is matched: your way to the venue plus however long the venue holds
an order. A tape is text, one line for each thing heard, in whole numbers:

```text
laicai lag tape 1
day,20261222
b,<arrived>,<bid>,<ask>                       the faster market, in any unit
q,<arrived>,<was>,<bid>,<ask>,<bids>,<asks>   the slower one
e,<round>,<0 or 1>                            whether UP won the round
```

Times are milliseconds on your machine's clock, and `<was>` is when the
quote stood at the venue on that same clock. Prices are thousandths of what
a winning share pays, sizes hundredths of a share. `scripts/lag` makes such
tapes from a public record.

`--reverts 85000` takes back 85,000 of a million winning matches after the
fact, as a settlement that fails on the chain does. `--move`, `--round`,
`--most` and `--taker-fee` change the rule, and `--json` gives the figures
to a program. The last line says `caught` only if the gain is not luck,
counted in days, so a handful of days can never say it; the more delays you
ask about, the more days it takes. A round's end is whatever the tape says
it was. If your tape reads it from the last quotes, as `scripts/lag` does,
it is not yet what the venue paid.

## What a strategy's account comes to

`laicai replay` takes what markets did on recorded days and what a strategy
wanted at each close, and keeps the account in a book. It sends nothing
anywhere.

```sh
laicai replay --tape strategy.tape --purse 10000 --fee 1000 --journal strategy.journal
laicai check-journal strategy.journal
```

A tape is text, in whole numbers:

```text
laicai replay tape 1
day,20260105
p,<contract>,<high>,<low>,<close>,<funding>   prices in billionths of a dollar
w,<contract>,<part>                           what is wanted, in millionths of the account
flat                                          or nothing at all is wanted
```

Contracts are numbers of your own. Funding is what a holder paid that day,
in billionths of what was held, and below zero was paid to them. A day with `w`
lines trades to them at its close, and what is not named is sold; a day
without them leaves things as they are. A contract without a `p` line has
ended, so repeat the last price on a day it only rested. `--fee` is fee and
slippage and `--margin` what has to be held against positions, both in
millionths of their value; 1000 and 50000 unless you say otherwise.

The end says `survived` or `ruined`. An account cannot pay more than it has,
so what it lost beyond that is not in its book: `unpaid` says how much, and a
venue may ask for it. The margin is asked for at every
close, and with `--worst` also at the worst moment of every day, with
everything against the account at once. That is harsher than any real day, and
an account that lives through it is safe from that at least. `--json` gives
every day to a program. `scripts/strategies/tape.py` writes such tapes.

## Who gives up what when an account cannot pay

A trader bet on a fall, the price rose, and the account is empty. If nobody buys
the position, the venue takes it out of the positions of those who won. Who, and
how much of each?

```sh
laicai deleverage winners.jsonl --cut 700 --price 1.00 --against 0.40
```

`winners.jsonl` has one account to a line, all on the winning side:

```jsonl
{"account": "ann", "units": "1000", "worth": "100.00"}
{"account": "ben", "units": "500",  "worth": "100.00"}
```

Units have up to six decimals, and `worth` is all the account has, in
`--currency` (USD unless you say otherwise). Each account gets a line with its
`cut` and what is `left`. The last line says how many were touched, the highest
leverage before and after, and, with `--against`, what they could not pay if the
price then went that far against them.

There are two rules. **By leverage**, the usual one: whoever holds the most for
what they are worth is cut first, down to one common leverage, and nobody below
that is touched. **`--even`** spreads the cut as evenly as it can without
leaving more unpaid at the price in `--against`. The first is safe wherever the
price goes, the second is gentler and safe only up to there.

To judge what a venue did, give its cuts as `{"account": "ann", "cut": "600"}`, one
to a line, with `--check cuts.jsonl`. The answer sets both side by side, says
whether the venue's cuts are the rule's, and if not names one account that
keeps too much and one that keeps too little. An account worth nothing
cannot be cut and is refused; close it instead.

## Prices of bets that contradict each other

Three teams are left and one of them wins. A dollar on each costs 0.30, 0.31 and
0.35. Buy all three and you have paid 0.96 for a dollar. `laicai odds` finds such
prices and shows the orders that prove it.

```sh
laicai odds --says says.jsonl --book book.jsonl --fee 2000
```

`says.jsonl` is what the venue itself says of its bets, one statement to a line.
Write down only what the rules of the market say, because a guess here makes a
sure gain out of a wager:

```jsonl
{"exactly_one": ["red", "green", "blue"]}
{"at_most_one": ["home wins", "draw", "away wins"]}
{"at_least_one": ["before June", "after May"]}
{"if": "above 80000", "then": "above 70000"}
```

`book.jsonl` is what waits, the best price first, as price and units. A line
with `at` begins another moment, so one file can hold a whole day:

```jsonl
{"at": "12:00"}
{"bet": "red", "bids": [["0.28", "10"]], "asks": [["0.30", "5"], ["0.32", "10"]]}
```

A price is a part of what the bet pays, with up to nine decimals. `--fee` is in
millionths of what is paid or received. Each answer names the lines of
`says.jsonl` that the prices contradict, the orders with their worst price, and
what they gain at the least. Where a bet can be both YES and NO in books of their
own, name them as two bets and say `exactly_one`. To sell a bet you do not have,
most venues let you buy a whole set first; whether yours does is for you to know.
A statement gets an answer of its own, and a chain of "if" another if it gains more.
Several answers may want the same waiting orders, and by the time you have read
them somebody else may have been there.
