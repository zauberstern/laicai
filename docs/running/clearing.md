# Clearing debts and settling a day

`laicai net` and `laicai pay`. [The rest of the manual](../RUNNING.md).

## Debts that run in loops

A circle is a list of parties, and a file of what they owe each other:

```sh
CIRCLE="--demo-keys --circle examples/circle.json --journal circle.journal --archive circle.archive"
AGENT=$(laicai token --demo-keys --cell 12 --tools propose_booking)
laicai net $CIRCLE --debts examples/circle-debts.jsonl --propose --token $AGENT
```

In earnest there are no `--demo-keys`: the two tokens are made where the
issuer's seed is, and `laicai net` runs where a server would, with
`LAICAI_ISSUER_PUBLIC` and `LAICAI_NOTARY_SEED`.

The answer says how much can be cancelled with nobody paying anything.
Add `--cash 3=1000.00` if party 3 would bring up to that much: it is asked
for no more than makes the clearing larger. Nothing has moved yet. Whoever
is to decide reads what it means for each party, and decides:

```sh
laicai net $CIRCLE --look 1
MARA=$(laicai token --demo-keys --cell 12 --reviewer mara)
laicai net $CIRCLE --approve 1 --date 2026-12-25 --token $MARA
```

`--decline 1` turns it down. If debts were added in between, it has to be
proposed again. Afterwards `--look 1 --party 2` gives party 2 its
statement with a receipt and nothing about the others, and `--show` says what is still owed. Taking in
the same file of debts twice does nothing the second time. If a clearing
needs cash, approve it when the cash is there: it is booked as paid, and laicai does
not see the money arrive. Nor is there a way to say that a debt was paid by
bank transfer, so give a circle only debts that are still open.

A clearing of more than 70,000 transfers is booked as several chains of
them, and the answer to `--propose` says how many under `chains`. The
book is fair after each. If the machine stops between two, the next
`laicai net` of any kind books the others first and says so on standard
error.

The archive is a signed log like any other, for `laicai verify-log` and
`laicai read-log`. Keep it and the journal together: once there has been a
clearing, neither is taken without the other. A second `laicai net` on the
same files does not start while the first runs.

Three more questions can be asked of the same file:

- `--propose --oldest-first` cancels as much as before, and where there is a
  choice it cancels the oldest debts.
- `--settle` says how what is left can be paid with few payments. The seven
  debts of the example take four. Up to twenty parties that is the fewest
  there can be. Beyond, the answer says how few there might be.
- `--if-fails 1 --cash 2=500.00` says who could not pay any more if party 1
  paid nothing, and what is lost altogether. Everybody is taken
  to have just enough to pay as long as all others pay, and `--cash` on top.

- `--cash-helps` says whose first cent would cancel how many debts, and
  `--cash-helps --cash 1=100.00,3=500.00` what each of those would add. Somebody
  with money to lend asks `--cash-helps --lend 2000.00`: the answer names whom to
  lend how much, so that no other way to lend it out cancels more. In the
  example 2,000.00 go to two of the five and cancel 3,050.50.

The last three move nothing.

A party that fails is closed out with `--close-out 3`, in place of
`--propose`. That sets off only what party 3 and each other owe each other;
the rest is unchanged. It waits for a person like any clearing.
Whether such a set-off stands against a liquidator is a question for a
lawyer.

## A payment day

`laicai pay` runs a house that holds money for its parties and moves it
between them. A payment there is money for is final at once. Any other
waits, until its payer has the money or until a set of payments that wait
for one another can settle together:

```sh
laicai pay --house examples/house.json --journal house.journal \
    --orders examples/house-orders.jsonl
```

Each order is one JSON object on a line and gets one line back, once it is on
the disk. After a crash, or once you have mended a line that could not be
read, give the same file again: the house knows how far it came in it, answers
`"again": true` for the lines that are done and goes on after them. So add
orders at the end or put them in a new file; a line that is done and then
changed is a new order, and so is all that comes after it. If something else
was done since and one of the lines may do more a second time, because it has
no key, as `close` and `limit`, or because it was refused then, the house does
not guess: it stops, and you say `--from 1` to do them again or
`--from <line>` to go on. Standard input and pipes are always read from the
first line, so start there with the first order that had no answer; the
house does not recognise a file that went in that way in parts. If the run
broke off between an order and its answer, that one line is given twice, and
is answered as such: a `close` then says that the day is closed. A payment,
`bring` or `take` that went through under a key never does so twice. Amounts
are text.

| Order | |
|---|---|
| `{"time": "2026-12-23 09:00"}` | what time it is; laicai reads no clock here |
| `{"bring": {"party": 1, "key": 1, "asset": "EUR", "amount": "100000.00"}}` | money comes in; `take` lets it out |
| `{"pay": {"party": 1, "key": 1, "to": 2, "asset": "EUR", "amount": "60000.00"}}` | a payment. It may have a `priority`, 0 (urgent) to 9, and is 5 if it does not say; `from` and `till`, times; and `against`, what the payee is to pay for it in the same instant |
| `{"cancel": …}`, `{"change": …}` | takes a waiting payment back, or gives it another priority |
| `{"keep": {"party": 2, "asset": "EUR", "amount": "20000.00"}}` | only urgent payments may use this much |
| `{"limit": {"party": 3, "asset": "EUR", "to": 4, "amount": "50000.00"}}` | no more to party 4 today than this over what comes back; without `to`, to everybody. Trades are not counted |
| `{"suspend": …}`, `{"readmit": …}` | a party that failed, and one that is back |
| `{"needs": true}` | who would have to bring what for everything to settle |
| `{"close": true}` | the day ends; what still waits is let go and nothing is undone |

`--show` says what everybody has, what waits, and what was said of limits,
money kept back, suspended parties and closed days. `--figures` says what
the day came to: what settled and when, how long it waited, and how much
money it took beside the least and the most it could have. `at_most_by_hour`
is a ceiling: no house could have settled more by that hour with this money, not
even one that splits payments and knows no limits. It puts every payment that was
due by then beside the most money that everybody had by then, whether or not the two
were there at the same time, and counts half of a trade like any payment. So
settling payments whole and in their sequence costs at most what lies between
the two. `--plan <orders>`
runs a day's payments with less money and with more and says how each goes,
and writes no journal. It asks about money only: `till` is ignored there,
and both halves of a trade count from when the second is due. With `--show`,
`--figures` or `--statements`, orders come only from a file and not from
standard input.

`--statements <file>` writes, for every party and asset, a signed proof that
its balance is in the house's total. Give each party its own line. They
check it with the notary's public key:

```sh
laicai verify-balance mine.json --notary <public key>
```

### Signed orders

With the house file above, whoever can write to the input can pay from any
account in the house. To have every order signed by who gives it, give the
house and each party a `key` in the file, as
[`examples/house-signed.json`](../../examples/house-signed.json) does. Each keeps
their own secret, 64 hex digits, and hands over the public half:

```sh
LAICAI_ORDER_SEED=$(openssl rand -hex 32)   # keep it
export LAICAI_ORDER_SEED
laicai order-key                            # this goes into the house file
```

A party signs a file of its own orders, and the house does the signed lines
like any others:

```sh
laicai sign-orders --house house.json --by 3 --number 17 --orders mine.jsonl > signed.jsonl
laicai pay --house house.json --journal house.journal --orders signed.jsonl
```

The house signs with `--by house` what is not a party's to say: `time`,
`bring`, `suspend`, `readmit`, `needs` and `close`. `--number` is the first
order's; the next ones count up from there. A signer's numbers may leave gaps
and never go back, and `--show` has the last one heard of each. An order whose
number is not above that is refused, and so is one more than
10,000,000,000,000 above it, so that no slip can use up all the numbers there
are. No signed line is done twice, and a file can always be given again: a
line that was done answers `"again": true`. One that was refused for its
signature, or for a number too far ahead, is looked at anew, and may be done
this time. An order that a crash broke off is finished before anything else in
the file, and its answer comes first, with its `line`. From standard input
that cannot be seen in advance: give the order that `pay` names there before
any other. A line with a wrong signature is refused, and
the run goes on. A line that is no signed order at all stops it. To try it, `examples/house-signed-orders.jsonl` is the day
from above, signed with keys that `--demo-keys` gives to everybody.

Keep the signed files, and the house file they were for. The journal has a
digest of each order and not its signature; with the files, anybody can run
the day again and compare the balances. After a key has changed, the lines
from before need the house file from before.

The day in `opened` is signed too. Do not change it while a journal is in use,
or every order has to be signed again. Do change it when you begin a new
journal: with the old day, old orders would be good once more.
