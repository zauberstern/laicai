# Running laicai

What an operator does, roughly in the order they do it. The
[README](../README.md) says what for, and the
[threat model](THREAT_MODEL.md) what is left to you.

## Getting laicai

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
```

[The script](../scripts/install.sh) takes the binary of the latest
[release](https://github.com/zauberstern/laicai/releases) for your machine,
refuses it if its SHA-256 is not the published one, and puts it in
`~/.local/bin`, or where `LAICAI_DIR` says. `LAICAI_FROM` names one release
to stay on. Running it again upgrades.

The digest comes from the same place as the binary, so it catches a broken
download and no more. That the binary was built from this repository, by its
own workflow, is a second check, with GitHub's `gh`:

```sh
gh attestation verify ~/.local/bin/laicai --repo zauberstern/laicai
```

There are binaries for macOS on Apple silicon and for Linux on x86-64 and
arm64, with glibc 2.39 or newer. Elsewhere, build it from a clone with
`cargo install --path crates/laicai`; [`Dockerfile`](../Dockerfile) builds an
image.

## Keys and a first agent

```sh
# where capabilities are made: the seed that signs them, 64 hex digits
export LAICAI_ISSUER_SEED=…
laicai issuer-key              # the public half, for the server
TOKEN=$(laicai token --cell 1 --tools nav,exposure,transactions,verify_claims --ttl 3600)

# where agents connect: the public half, and two seeds of the server's own
export LAICAI_ISSUER_PUBLIC=… LAICAI_NOTARY_SEED=… LAICAI_PSEUDONYM_SEED=…
claude mcp add laicai -- laicai serve --token "$TOKEN" --archive answers.log
```

A server that is given the issuer's seed does not start: whoever broke
into it could sign themselves a capability for anything. To try things out
in one window, leave all four variables unset and add `--demo-keys` to each
command; those keys are public. `laicai <command> --help` says what a
command takes, and a flag it does not know is refused. Any MCP client works;
the [README](../README.md#quick-start) lists the tools.

## Many agents

The above is one agent over stdio. For many, run a server and hand each agent
its own token as a bearer credential:

```sh
laicai serve --listen 127.0.0.1:7878 --archive answers.log --journal books.journal
```

It speaks plain HTTP on loopback and expects whatever fronts it to hold
the certificate ([why](decisions/0011-one-writer-many-agents.md)). On any
other address it wants `--behind-proxy`, your word that something in front
does.
`/metrics` is there for Prometheus and `laicai load` for curiosity.
`laicai_request_seconds` is a request from the moment it was read to its
answer on disk, and `laicai_wait_seconds` the part of that spent waiting for
the books.

`laicai load` normally asks again as soon as it is answered, and while the
server stands still nobody asks. `--per-second 2000` has a call due every
half a millisecond whether or not the last one was answered, and measures
from when it was due. Those are the figures to plan with. Each comes with
an interval.

An agent that asks for more than its share waits up to five seconds and then
gets a 429 with `retry-after`. On `SIGTERM` or `SIGINT` the server takes no
new requests, answers those it has, and exits with 0, after eight seconds at
the latest; a second signal stops it at once.

There is a [`Dockerfile`](../Dockerfile) and a hardened
[systemd unit](../packaging/laicai.service) for keeping it running.

## Taking a capability back

A capability can be taken back before it expires. The server looks at the
list before every request, and serves nobody while it cannot read it:

```sh
touch revoked
laicai serve --listen 127.0.0.1:7878 --revoked revoked …
laicai revoke --revoked revoked --token "$TOKEN"     # this one, or the id `token` printed
laicai revoke --revoked revoked --holder copilot     # everything made out to an agent
```

## Company login

People and agents can also come in by your company's own login. laicai is
then what OAuth calls a resource server: a client that arrives without a
token is told which provider to ask, as the
[MCP specification](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization)
has it, and your rules turn a group into a client and a list of tools:

```sh
laicai serve --listen 127.0.0.1:7878 --sso sso.json …
```

[`examples/sso.json`](../examples/sso.json) has the shape Entra needs. The
provider's public keys are a file too, read again when it changes; laicai
does not fetch them itself, so give that to cron, writing to a temporary
name and moving it into place. A login for several clients picks one with
`/mcp/2`. The token an agent calls tools with never opens `/review`,
whoever it belongs to. RS256, ES256 and EdDSA are understood. We have
tested against a provider of our own making and not yet against Entra,
Okta or Keycloak.

## Your own policy

Who may do what is a Cedar policy, and you can bring your own. Whatever
it says, agents never post, nobody approves their own proposal and nobody
reaches a client who is not theirs:

```sh
laicai policy > rules.cedar           # the shipped rules, to start from
laicai check-policy rules.cedar       # who may do what under them
laicai serve --listen 127.0.0.1:7878 --policy rules.cedar …
```

## The review queue

What agents propose waits for a person, and the person needs a token of
their own. It opens no tool, and an agent's token decides nothing:

```sh
BEN=$(laicai token --cell 1 --reviewer ben)
curl -H "Authorization: Bearer $BEN" localhost:7878/review
curl -H "Authorization: Bearer $BEN" localhost:7878/review \
     -d '{"reservation": 7, "decision": "approve", "reviewed": true}'
```

Some proposals take two people. A capital call proposed from its notice
is one of them unless the notice asks for payment into an account the
office file lists for that holding, and into no other:

```json
{ "id": 40, "name": "Kiefernweg Buyout Fonds III", "currency": "EUR",
  "pay_to": ["DE89 3704 0044 0532 0130 00"] }
```

Every such call shows its reviewers the `notice` that was searched and
`asks_payment_to`, the accounts it names; one that takes two also shows
`second_person` with the reason and, once it has one, `first_approval_by`.
The first approval answers `waits_for_a_second_person` and books
nothing; the second has to come with a token for another login name.
laicai counts names, so give each reviewer one token. Either may
decline. `pay_to` takes
IBANs; a holding paid by account and routing number has none to list,
and its calls always take two.

Under `completes` a reviewer finds the shapes a call or a fee would be the
last part of, among the client's payments since thirty days before their latest
statement line:

```json
"completes": { "all_payments_read": true, "shapes": [ {
  "shape": "gathering",
  "says": "this is covered by several smaller payments that came in just before",
  "payments": [
    { "date": "2026-04-27", "amount": "900.00", "currency": "EUR",
      "from": "Mieter Nord", "to": "Familie Adler at Nordsee Privatbank" }, … ] } ] }
```

A `loop` is money that would come back to where it started, a `spread` one
source that reaches the same account by several ways. Most of them have
good reasons, so it is there to be read: the approval has to carry
`"reviewed": true`, for the shapes as the list of what waits had them when this
reviewer last asked for it, with their own token. If they have changed since, or
the server was started again, the approval is refused until the same reviewer
has asked for the list once more. Where it takes two people and the shapes
change after the first approval, that one no longer counts and the next is
the first. The agent is not told, and
it is better not to tell it: it talks to the client.

Two more things stand there. `paid_before` lists payments of the same amount
to the same holding, booked or still waiting, whichever account they went to: a reminder of a call looks much like another call. And if a payment goes to an
account the office watches, or can be made of money that came from one, that
is shown, with the most of it that can have come from there. The accounts are
listed in the office file:

```json
"watched_accounts": [
  { "account": "DE02 1203 0000 0000 2020 51", "why": "frozen, court order of 3 December" }
]
```

Beside the accounts a notice asks to be paid into, a reviewer reads whose
they are said to be, and whether that is the name on file, close to it, or
another.

A payment marked `"waits_too"` is another call that waits, and
`and_earlier_ones` counts what a long list leaves out. `others_like_it` is
how many more loops or spreads there are than the one shown.

`"all_payments_read": false` means that there was more than could be read,
too many payments or too many accounts in the notice, and there may be more
shapes: that has to be approved as reviewed too. `loops_not_looked_for`
says why, where nothing tells whom a call would pay, and
`payments_that_name_nobody` how many statement lines of the window have no
`counterparty`. A loop is found best where the counterparty is an IBAN.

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
$ laicai shapes --payments payments.csv --within 604800
{"line":4,"loops":{"3":1},"spreads":0,"shapes":[{"shape":"loop","lines":[2,3]}],"whole":true}
```

`--within` is how far back to look (a day of seconds unless told
otherwise), `--spread-within` the same for spreads, `--longest-loop` from 2
to 8 (6), `--steps` how many earlier payments may be read for each shape
(20,000). `"whole":false` says that this was not enough. `--figures` prints
a row of counts for every payment, for whoever trains a model on them.

To look for something else, draw it. A pattern is a list of payments between
names of your choosing, with limits on time and amount, and on what share of
an earlier payment the next one carries.
[`examples/patterns.json`](../examples/patterns.json) has a mule that passes on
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
partners does](benchmarks/payments.md#following-money).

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
needs cash, approve it when the cash is there: it is booked as paid.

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

The last two move nothing.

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
money it took beside the least and the most it could have. `--plan <orders>`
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
[`examples/house-signed.json`](../examples/house-signed.json) does. Each keeps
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

## Other vendors' servers

Other servers your agent uses can sit behind the same log:

```sh
laicai proxy --pin -- some-vendor-mcp > pins.json     # read it, keep what you approve
laicai proxy --pins pins.json --archive vendor.log -- some-vendor-mcp
```

`--sensitive <file>` names strings, one to a line, that no answer of the
vendor's may bring back.

The agent then sees a vendor's tool only while its definition is the one
you approved, byte for byte. A description that grows a second sentence
next month stops being listed, and the log says which.

Several servers, for several agents, go behind laicai's own. They then
share its address, tokens, log and review queue:

```sh
laicai serve --listen 127.0.0.1:7878 --servers servers.json …
```

[`examples/servers.json`](../examples/servers.json) shows the file. It says
which clients and agents a server is for and gives each tool its pin, as
`laicai proxy --pin` prints it, and a rule: `allow`, or `review` for a
call that a person should see first. An agent needs a token that says so,
as in `laicai token --cell 1 --tools nav,exposure,servers`, and finds the
tools as `prices__quote` and `mail__send`. A held call
shows up in `/review`
beside the bookings:

```sh
curl -H "Authorization: Bearer $BEN" localhost:7878/review \
  -d '{"call": 41, "decision": "release", "reviewed": true}'
```

The agent repeats it, and that call goes out once. A slow vendor holds up
only those who called it. Servers are run as commands and spoken to over
stdio; for a remote one, give the command of a bridge.

A tool with the rule `allow` is a way out: an agent that has been talked into
it can send a client's data through it, a call at a time. `"bytes_a_day":
100000` beside a server's `command` is how much it may be sent in a day for one client.
What goes beyond waits for a person, like a tool with the rule `review`. What a
person released does not count.

## Your own office

Without `--office` it serves the fictional demo office. With it, it
serves the office in a file: clients, their opening cash and holdings,
instruments, and what the funds among them hold. It goes on with what
came after: the lines of the custodians' statements, memos and all, and
the notices they sent. What third parties wrote in either reaches an
agent only as a handle.
[`examples/office.json`](../examples/office.json) is the demo office in
that format, and the reader is strict: amounts are strings, an unknown
key is an error, and every error names its place. A client whose assets
sit at several banks lists them bank by bank;
[`examples/three-banks.json`](../examples/three-banks.json) is a family
with three, one of them in dollars, a buyout fund part-way through its
life, a young fund under water and a farm nobody has valued.

```sh
laicai check-office examples/office.json
laicai serve --listen 127.0.0.1:7878 --office examples/office.json \
    --archive answers.log --journal books.journal
```

A line added at the end of a client's `transactions` is booked at the next
start; a notice under `documents` is not booked until an agent proposes
it and a person agrees.

Three commands read an office file and serve nothing. `check-office` also names
exchange rates that contradict each other. `owners` says who controls each
company, through however many others, and who owns a quarter of it or more.
`leans` says how much of each client's securities is behind one fund, at any
depth:

```sh
laicai owners --office examples/office.json
laicai leans --office examples/office.json
```

In the demo office, Europa Substanz Fonds turns out to be behind 65.85% of
the Adlers' securities.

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

## A bank's files

A custodian's own files need no restart. Give each custody entry in the
office file the account number the bank uses, and the server a directory
to watch:

```json
{ "at": 2, "account": "4400-118-07", "cash": { "EUR": "12500.00" }, "holdings": [] }
```

```sh
laicai serve --listen 127.0.0.1:7878 --office examples/three-banks.json \
    --archive answers.log --journal books.journal --inbox incoming/
cp examples/inbox/*.fin incoming/
```

It reads SWIFT MT535 (statement of holdings), MT536 (statement of
transactions) and MT940 (the closing balance of a cash account), and
camt.053, which takes MT940's place in ISO 20022
([an example](../examples/iso20022/nordsee-20261223-cash.xml)); one
message a file and one account a file. It lists the directory, takes
every file that has lain unchanged for two seconds or
has changed since it was last taken, and says on standard error what
became of it: filed with a client, already known, or not read and why.
It never moves or deletes a file; clearing the directory is yours. Up
to 256 files are looked at before every request. If there are
more, it rests after each look for twenty times as long as the look took,
a second at most, and an answer given meanwhile does not know of a file
that came. Tens of thousands of files still slow it down. A file is recognised by
its content, so a second copy under another name changes nothing, and
after a restart the files still in the directory are read again and
logged once. A file taken out of the directory is gone from the next
start on; what was proposed from it stays.

The directory is trusted as the office file is: laicai goes by the
account a file names and does not check who sent it. Let only the
banks' transfer write there.

A filed file books nothing. `transactions` lists it among `documents`
with its bank. `reconcile` with `document` sets a statement against the
book and says which lines differ and what the book has there; the
file's own figures are for the person who opens it. `read_document`
with `movement` reads one movement of an MT536 so that a plan can hand
it to `propose_booking`. A purchase or a sale read this way waits for a
person, and each movement can be proposed once. A reversal, a corporate
action, a transfer free of payment or a bond counted by face amount is
not read yet: enter those by hand.

[`examples/inbox`](../examples/inbox) is one day from two of the three
banks of `three-banks.json`: the first bought twenty units that the book
does not know of yet.

## Prices

An instrument's `price` in the office file is what it cost on the day the
file is `as_of`. Give the days since as `prices`:

```json
{ "id": 1, "isin": "DE000RHW0017", "name": "Rheinwerk AG", "price": "120.00", "currency": "EUR",
  "prices": [{ "date": "2025-03-31", "price": "116.00" }, { "date": "2025-06-30", "price": "124.50" }],
  "issuer": 1 }
```

and from then on drop each day's prices into the directory the banks'
files go in. A file of prices is text: a first line that names the four
columns, and a line for each price.

```text
date;isin;currency;price
2026-12-23;DE000RHW0017;EUR;131,40
2026-12-23;US00ATLAS005;USD;226,10
```

Semicolons or commas part the columns, whichever the first line uses;
between semicolons a price may have a decimal comma. A file is taken
whole or not at all, and standard error says which line stood in the
way. A line for a security the office file does not have is counted and
left. A price finer than a cent is refused: laicai cannot keep one yet.

`nav` values every holding at its latest price. `nav` with `on` says
what the client was worth at the close of a day: what the book has for
that day, each holding at the last price given for that day or one
before it, and `oldest_price` is how far back it had to reach.
`performance` is measured on these values, on every day a price was
given for something held or money came or went; `carried_forward` counts
the times a holding was valued at an earlier day's price, and `values`
lists the days. A client with no `valuations` on file is measured when
the question says how money is timed, `"flows_at": "close"` or `"open"`.

To correct a price, drop a file with the right one for the same security
and day. The log keeps both, and what the client was told for a day
(`valuations.reported`) is set against the new value when `performance`
is asked. With `--archive`, the prices that came are in the log: the
directory can be cleared, and a restart has them. Without it, the
directory is read again at every start in the order of the names.

The first `performance` for a client after a start values every day
once. After that the days are kept: a question asked again values
nothing, a corrected price values its day and the days up to the
security's next price, and a booking its day and those after. `refresh`
in the answer says which it was (`kept`, `patched`, `swept` or
`rebuilt` where valuing every day in one go was cheaper, `first` after a
start, `definition` if what a value means has changed) and how many days were valued and linked
again. The figures do not depend on it.

After a split, give the security a price for the day of the split: until
it has one, that day and those after it are refused and not valued at
the old price. A price is not checked against the one before it or
against the calendar, so a slip in a year stands until a file gives that
same day the right price.

## What funds hold

A fund's `holds` in the office file is what it held on the day the file
is `as_of`. When it files anew, drop the filing into the same directory:
a first line that names the four columns, and a line for each thing a
fund holds, with its share of the fund.

```text
date;fund;isin;weight
2026-12-31;DE000EUF1003;IE00WQETF011;0,50
2026-12-31;DE000EUF1003;DE000ALP0012;0,25
```

The lines for a fund are all it holds from then on, and what they leave
out of the whole is reported as unmapped. The date is the day the fund
held this. A filing for a later day replaces one for an earlier day,
whichever file comes first; a second one for the same day corrects the
first. A file is taken whole or not at all. Only the funds it changes,
and the funds that hold those, are looked through again. As with prices,
the filings are in the log, and a restart has them.

Funds may hold each other. What each of them holds in the end is then
solved for, and answers that went through them name them under
`funds_holding_each_other`. What cannot be looked through is funds that
hold nothing but each other: a file that would leave such a ring is
refused, and so is an office file that has one, with their names. A file
refused for that is not tried again; if two funds' filings only make
sense together, put them in one file. An office file that is `as_of` a
later day than a logged filing is newer than it. If you change
the office file so that it and the logged filings together leave funds
holding nothing but each other, the server does not start and names them.
Take the change back, or, if a filing is what is wrong, start without one
of those funds in the office file, file the correction, and put the fund
back.

The directory is trusted here too. Whoever can write a file there can
say what a security is worth.

## A long history

A book of millions of transfers wants `--history <directory>` as well.
Settled transfers then live in files there instead of in memory, and a
restart reads the journal from the last checkpoint instead of from the
first transfer:

```sh
laicai serve --listen 127.0.0.1:7878 --archive answers.log \
    --journal books.journal --history books.history
```

The signed log is held to its own record at every start. It writes down its
digest every 2,048 entries, and a start that finds the file unchanged up to
the last of those checks the signatures after it: 0.2 seconds for a log of
200,000 answers on a four-core machine. If the file has changed, or an
earlier version wrote it, all of it is audited, which takes about 5 seconds
for the same log and once only. `verify-log` always audits all of it.

The history directory can be deleted while the server is stopped; it is
built again from the journal. The same happens at the first start after an
upgrade that changes its format. The server says so, takes about a second
for each million transfers, and keeps the old files until the new ones
count, so there has to be room for both.

## What an auditor runs

With the notary's public key and copies of the two files, an auditor can
run these. Whoever witnesses a log signs with a seed of their own,
`LAICAI_WITNESS_SEED`:

```sh
laicai verify-log answers.log --notary <public key>
laicai read-log answers.log --notary <public key> --agent copilot
laicai witness answers.log --notary <public key> --state witness.state
laicai check-journal books.journal --archive answers.log --notary <public key>
```

`read-log` prints who asked what, for which client, and what they were
told. `witness` is for an auditor who wants to be sure they are being
shown the same history as everyone else. `check-journal` replays a
journal without touching it and prints one digest for the whole book.
Both files only ever grow, so a backup is a copy, and a copy is good when
these commands say of it what they say of the original. What `verify-log`
alone cannot see is a log cut off just after a signed head: compare its last
head with one you kept, which is what `witness` does.

A journal put back from an older copy lacks commands the log vouches for,
and `serve` refuses it. If that copy is all there is, `--adopt-journal`
takes it as it is and writes in the log that it did.

To know what one account holds, nobody has to wait for all the others:

```sh
laicai balance books.journal --history books.history --account <number>
```

`laicai report`, below, prints the numbers of a client's accounts.

It takes the account from the last checkpoint and looks through what the
journal has since, which takes a millisecond or so however long the history
is. Where that is not enough to be sure, it reads the whole journal, and it
says which of the two it did. It writes nothing and a server can be running.
It does not look at the signed log; `check-journal` does.

And when somebody asks about a figure from last spring, the books can be
asked again as they stood. `reproduce` takes an archived answer, replays
the journal to the moment it was signed and puts the same question;
`report` gives what a client held on a day, as known then, and says what
has been restated since. For a quarter's end, `--every-client` in place of
`--cell` prints them all, one after another, from one reading of the
journal. `read-log` numbers the entries:

```sh
laicai reproduce answers.log --entry 2 --notary <public key> --journal books.journal
laicai report --journal books.journal --cell 1 --on 2026-03-31 --known-at 2026-04-01
```

Prices and names are not in the journal, so add to both the `--office` file
that was being served, unless it was the demo office. If a price the answer rests on has changed since,
`reproduce` fails and shows both answers.

## A standby copy

A second machine can keep a standby copy that grows only by what it
has checked: the journal must replay, the archive must audit, and both
must still begin with what was copied before.

```sh
laicai follow --journal books.journal --archive answers.log \
    --notary <public key> --to /var/lib/laicai-standby --every 5
```

## Machines that must agree

A standby copy is made after the fact. For a record to be on more than
one machine *before* anyone is told of it, start a replica on each of
the others:

```sh
laicai replica --listen 10.0.0.2:7800 --to /var/lib/laicai
```

and name them to the server, which needs both `--journal` and
`--archive`:

```sh
laicai serve ... --journal books.journal --archive answers.log \
    --replicas 10.0.0.2:7800,10.0.0.3:7800
```

It answers once more than half of the three machines hold the record,
itself included, so one replica may be away. `--agree all` waits for
every machine. With machines in two places, name each one's with `@`
and the server's own with `--group`, and `--agree group` waits only for
more than half of the server's own place:

```sh
laicai serve ... --group fra --agree group \
    --replicas 10.0.0.2:7800@fra,10.0.0.3:7800@fra,10.1.0.2:7800@muc
```

If too few machines answer within `--agree-within` seconds (5 unless
you say), the server stops and says which machines had the last
records. Nobody was told of them. A replica that was away is sent what
it missed when it is back, and nobody waits for a slow one where the
rest are enough. A server also waits for enough machines before it
serves anyone: one started alone, with the others away, does not start.

A replica keeps the two files and a note, `replica.held`, of how much
of both it last told the server it holds. Only that much counts; what
a broken line left beyond it is the beginning of the next flush and
no part of the copy yet. To see what a copy holds:

```sh
laicai replica --to /var/lib/laicai
```

That changes nothing and can be asked while the replica runs. A server
with nothing to send asks each replica every second whether it is
there, so a line that broke overnight is mended before it is needed.

A replica that is far behind is brought up in the background. Where it
is needed for enough machines to agree, as when a server is started
with only that one reachable, the server waits `--agree-within`
seconds and stops; start it again, or give more seconds for that
start. What the replica was sent is kept between the two.

**Taking over is your decision, and laicai does not make it for you.**
Stop the old server, or be sure it is gone. Ask enough machines what
they hold, with `laicai replica --to` as above, that every agreeing set
has one among them: under `majority` any two of three, under `all` any
one, under `group` more than half of the old server's own place,
however many machines elsewhere you can reach. Take the one that holds
the most: of two copies of one server's files one always holds all the other
does. A machine that was itself the server before an earlier takeover is no
such copy until it has been emptied and sent everything again (see below),
and is not asked. Stop the
replica process on that machine, then start `laicai serve` there with
`--journal` and `--archive` naming `books.journal` and `answers.log` in
its directory, and `--replicas` naming the others. The server takes the
copy as the replica last said it was, removes the note, and serves once
enough of the others have caught up with it.

If the old server comes back, **empty its directory** (move the two files
away) and start it as a replica: the new server sends it everything. Its
old files may end in a last flush that nobody was told of, which can make
them the longest and still not the right ones. If you start it with them,
and there is such a flush, the new server says that it holds more or another
history, does not write to it and does not count it.

One replica counts once, by however many addresses it is reached, and one
process keeps a directory: a server does not start on the files of a
replica that still runs, nor a replica on a server's. The line between the machines is neither encrypted nor checked
for who is at the other end; keep it on a network of your own.

## Working a figure out again

A receipt proves what was said. To prove it was *right*, an auditor can
work the figure out again from what each bank and price source signed,
with nothing of laicai's but the arithmetic:

```sh
laicai recheck examples/recheck/pack.json --trust examples/recheck/trust.json
```

The claim can come from any system. A bank the client listed and the pack
left out is a refusal. This needs signed inputs, which you will have to
ask for; [what it shows and what it cannot](concepts/recheck.md) is
one page. [`site/recheck.js`](../site/recheck.js) does the same in another
language, so that one program need not be believed.

A single receipt needs none of this: [`site/verify.js`](../site/verify.js)
checks one in a browser, against nothing but the notary's public key.
