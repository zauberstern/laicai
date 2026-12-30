# Markets

`laicai market`, `laicai lag` and `laicai replay`. [The rest of the manual](../RUNNING.md).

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
