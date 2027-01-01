# Payments and statements

Commands that read a file and answer, with no server. [The rest of the manual](../RUNNING.md).

## A bank's payments

Whoever has both ends of every payment can ask about all of them. The file
is in order of time, in seconds or any other whole unit, with amounts in
whole minor units:

```sh
$ cat payments.csv
time,from,to,currency,amount
1,A,B,EUR,900
2,B,C,EUR,890
3,C,A,EUR,880
$ laicai shapes --payments payments.csv --within 604800 | jq
{
  "line": 4,
  "loops": {
    "3": 1
  },
  "spreads": 0,
  "shapes": [
    {
      "shape": "loop",
      "lines": [
        2,
        3
      ]
    }
  ],
  "whole": true
}
```

laicai prints one answer to a line, and `jq` sets it out.

`--within` is how far back to look (a day of seconds unless told
otherwise), `--spread-within` the same for spreads, `--longest-loop` from 2
to 8 (6), `--steps` how many earlier payments may be read for each shape
(20,000). `"whole":false` says that this was not enough. `--figures` prints
a row of counts for every payment, for whoever trains a model on them.

To look for something else, draw it. A pattern is a list of payments between
names of your choosing, with limits on time and amount, and on what share of
an earlier payment the next one carries.
[`examples/patterns.json`](../../examples/patterns.json) has a mule that passes on
at least nine tenths within an hour:

```sh
laicai shapes --payments examples/payments.csv --pattern examples/patterns.json
```

## Following money

How much of what the nephew received came from the swindler? The accounts in
between had other money too, so there is no one answer. There is a least and
a most, over every way the payments could have been made up:

```sh
$ laicai trace --from Swindle --to Nephew --payments examples/payments.csv
```

Here the nephew received 8,900.00, and between nothing and 4,900.00 of it can
have come from Swindle. The answer has the payments that the most cannot get
past, whose sum it is, so that nobody has to take our word for it. It also says
what follows if the money that came in first went out first (4,900.00), a
rule many courts use, and the shortest way the money can have gone. Without
`--to` it lists everybody whom the money can have reached.

What an account had before the first payment goes into `--opening`, a file of
`account,currency,amount`. Without it an account that pays more than it
received is taken to have had the difference.

```sh
laicai groups --payments examples/payments.csv --least 2 --apart 1
```

`groups` says which accounts each deal with at least so many others of the
same group, and without whom two sides of the network would have nothing
between them. This describes a network and says nothing about guilt. On
payments whose launderers are known it [found them no better than counting
partners does](../benchmarks/payments.md#following-money).

## A statement against a book of your own

Whoever keeps books somewhere else can have a statement compared with them.
Both are files with a date, a currency, an amount and a text:

```sh
laicai pair --statement examples/statement.csv --book examples/book.csv
```

All lines are weighed together, by how many days apart they are and which words
they share. That matters where the same amount comes every month: taking the
nearest line first starts a chain of wrong pairs. Each pair says whether it is
`sure`: there is no other way to pair as many lines without it, or the two share
words as no other line that could be meant does. The rest is for a person. One line of the bank's that is several of the book's is found too, if
only one set of lines adds up to it.

## Which account pays which bill

```sh
laicai fund examples/fund.json
```

The file lists bills and their days, accounts and what they may pay, what comes
in, and how long money takes from one account to another and at what cost. The
answer is the cheapest plan: what to move and by when, and which account pays
what. If there is none it names the bills that cannot all be paid, what they
need and what can reach them. It moves nothing.

## Working a figure out again

A receipt proves what was said. To prove it was *right*, an auditor can
work the figure out again from what each bank and price source signed,
with nothing of laicai's but the arithmetic:

```sh
laicai recheck examples/recheck/pack.json --trust examples/recheck/trust.json
```

The claim can come from any system. A bank the client listed and the pack
left out is a refusal. This needs signed inputs, which you will have to
ask for; [what it shows and what it cannot](../concepts/recheck.md) is
one page. [`site/recheck.js`](../../site/recheck.js) does the same in another
language, so that one program need not be believed.

A single receipt needs none of this: [`site/verify.js`](../../site/verify.js)
checks one in a browser, against nothing but the notary's public key.
