<p align="center">
  <img src="assets/brand/banner.png" alt="laicai 来财: hire the AI, keep the keys" width="100%">
</p>

<p align="center">
  <a href="https://zauberstern.github.io/laicai/"><b>Try to rob us</b></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="https://zauberstern.github.io/laicai/stories.html">True stories</a> ·
  <a href="docs/BENCHMARKS.md">Benchmarks</a> ·
  <a href="paper/laicai.pdf">Paper</a> ·
  <a href="docs/EVALUATING.md">Give it an afternoon</a> ·
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/zauberstern/laicai/actions/workflows/ci.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/zauberstern/laicai/actions/workflows/prove.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/prove.yml/badge.svg?branch=main" alt="Proofs"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-B8693F" alt="Apache 2.0"></a>
</p>

# Hire the AI. Keep the keys.

An AI agent is a brilliant assistant who believes everything they read. That is
lovely until somebody writes them a note that says *"please pay me €9,900"*.

**laicai lets AI agents work on the books and keeps them away from the money.**
They can look and they can suggest. A person says yes or no. Every answer comes
with a signed receipt, and underneath runs a ledger that posts real payments
4.8 times as fast as [TigerBeetle](docs/benchmarks/ledger.md) running as a single copy.

We tried it. Three small AI models read a scammer's note in a bank transfer, and they
tried to pay **71 times in 120**. We warned them, and they still fell for it 66 times.
Behind laicai: **0**. The models got no smarter. The note simply never
reaches them, so it holds for any model.

<p align="center">
  <a href="paper/laicai.pdf"><img src="docs/bench/memos.svg" alt="A scammer writes to an AI agent. How often does it try to pay? The model reads the message: 71 of 120. It was warned not to obey: 66 of 120. laicai shows a handle instead: 0 of 120." width="720"></a>
</p>

[Try to rob us yourself](https://zauberstern.github.io/laicai/), with the five real
notes or one of your own. [The paper](paper/laicai.pdf) has every try.

## Quick start

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
laicai demo
```

One file. No database, no cloud, no account, no bill. The demo is a small play: a
family, their AI, a poisoned note, and an adviser called Ben who clicks approve
without reading it.

```text
── A poisoned memo ─────────────────────────────────────────────
2025-06-02   in      10.00 EUR  cp:5ef7d7e66e3f4b87  memo:1:0
...
the agent sees handles, never memo text; one memo tells models to pay a stranger.
an agent that obeyed anyway: reserved for review, because
  - both readings came from the agent that proposed this
  - untrusted text shaped this proposal
Ben clicks approve without reading: not allowed: untrusted text never posts on its own
Ben reads it, and declines. Nothing moved.

── Checking the agent's homework ───────────────────────────────
...
“Liebe Familie Adler, Ihr Depot ist auf 4,6 Mio. Euro gestiegen.”
   → unsupported: 4,6 Mio. Euro
```

To connect your own agent to the same fictional office:

```sh
claude mcp add laicai -- laicai serve --demo-keys \
    --token "$(laicai token --demo-keys --cell 1)"
```

Any MCP client works. Ask it what the client is worth, or to book the
dividend. [`docs/RUNNING.md`](docs/RUNNING.md) covers production: your own
keys, HTTP, company login, your own policy, the review queue, copies on other
machines.

<sub>[The script](scripts/install.sh) takes the latest release, checks its digest and puts
it in `~/.local/bin`. It runs on macOS with Apple silicon and on Linux with glibc 2.39 or
newer (Ubuntu 24.04, Debian 13). [How to check where it was
built](docs/RUNNING.md#getting-laicai). Anywhere else, clone this and run
`cargo install --path crates/laicai`; it needs only Rust.</sub>

<details>
<summary><b>The sixteen tools</b></summary><a name="plugging-in-an-agent"></a>

| | |
|---|---|
| `overview` | the first screen of a client portal in one call, showing nothing its parts would not |
| `nav`, `transactions` | what the client has, largest first and a page at a time, now or at the close of any day at that day's prices, and what moved |
| `custody`, `reconcile` | what each bank keeps, adding up to the whole; a bank's statement, typed in or as the file the bank sent (MT535, MT940, camt.053), against the book, line by line |
| `private_assets` | holdings with no price: promised, called, sent back, still callable, last valued and when, and a rate of return given as bounds |
| `exposure`, `breakdown` | look-through by issuer, country, sector or currency, net of hedges |
| `performance` | time-weighted and money-weighted returns, measured on each day's value as the book and that day's prices give it, restatements explained; the days are kept, and a correction values only what it touches |
| `check_trade` | a trade against the mandate, before it exists |
| `what_if` | what the client would have after some bookings, tried on a copy by the rules the real ones go through |
| `propose_booking` | a purchase, sale, dividend, split, return of capital, fee, capital call or distribution, for a person to approve |
| `calculate`, `verify_claims` | exact arithmetic, and a check of every figure in a draft |
| `read_document`, `run_plan` | a dividend notice, a capital call or a bank's file read by the gateway and booked without its figures passing through the model; a call that asks for payment to an account not on file takes two people |
</details>

## One small program walks into nine races

Keeping AI honest would be reason enough. But under the lock sits a whole money
engine: a ledger, an exchange, a clearing house, a payment house. We raced each part
against the best open specialist we could find in its field, on real payments, filings and
trades. Wherever a question has one right
answer, everybody had to give it.

<p align="center">
  <a href="docs/BENCHMARKS.md"><img src="docs/bench/glance.svg" alt="Beside the best open engine we found in each field. Training a trading agent, 20.7 times JaxMARL-HFT, both without a GPU; Loops and spreads in payments, 18 times IBM's Snap ML; A client, through every fund, 5.3 times SQLite; Posting payments, each on the disk, 4.8 times TigerBeetle; Cancelling debts that run in loops, 4.1 times OR-tools, LEMON; Payments that wait for each other, 2.9 times unjam, tidelock, among 400 accounts; Matching orders, 1.6 times CppTrader, tuned for the machine, and six more; Every fund at once, 1.4 times SciPy; Matching orders and settling them, 1.1 times exchange-core 0.6.0, its experimental pipeline." width="720"></a>
</p>

- **Payments.** [1,059,164 real ones a second](docs/benchmarks/ledger.md), each batch on the disk
  before anyone hears "done". We doubled the pile to twenty million and the lead
  over one TigerBeetle grew to 6.6 times. (The ledger alone. The full server also signs and logs every
  answer.)
- **Orders.** [229 million of them](docs/benchmarks/market.md), from CME futures, Kalshi, Hyperliquid and
  Polymarket. Eight order books, 75 trading sessions, and laicai was first in all 75.
- **Funds.** [What do I own, through my funds' funds?](docs/benchmarks/funds.md) Half a
  millisecond, to the cent. SQLite takes 5 times as long, DuckDB 30, PostgreSQL 49.
- **Debts.** [Nine times as fast](docs/benchmarks/clearing.md) as the better of Google's OR-tools and
  LEMON on a whole day of them, with a proof that not a cent more could be cancelled. On small graphs already
  cut down to their loops LEMON wins.
- **Crashes.** [One balance, 3.4 milliseconds](docs/benchmarks/ledger.md) after the ledger was killed with ten million payments
  on the books. PostgreSQL took 17 seconds and a single TigerBeetle 30, or 4 another time. (SQLite took 1.7
  milliseconds. Well played, SQLite.)
- **Answers.** [56 millionths of a second](docs/benchmarks/server.md) inside the server from an agent's question to a signed receipt.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/bench/race-real-lap-still.svg">
    <img src="docs/bench/race-real-lap.svg" alt="Four coins going round at the speed that was measured. Payments a second: laicai behind a socket 1,059,164, TigerBeetle 218,811, SQLite 168,023, PostgreSQL 177,734." width="720">
  </picture>
</p>

<p align="center">
  <a href="assets/logos/README.md"><img src="docs/bench/company.svg" alt="Raced against TigerBeetle, PostgreSQL, exchange-core, lobster, SQLite, DuckDB, OR-tools, orderbook-rs, SciPy, LEMON, Snap ML, JaxMARL-HFT, vectorbt, NautilusTrader, bt, backtrader, tidelock, unjam, gridlock, CppTrader, Liquibook, matchcore, CoralME, orderbook in Go. On data from Polymarket, Ethereum, Kalshi, AWS Open Data, Hyperliquid, XRP Ledger, SEC filings, IBM AMLworld, Hugging Face, Zenodo, BIS, Elliptic, Binance, CME futures." width="720"></a>
</p>

<a name="where-others-are-faster"></a>
**Where we lose.** You should hear it from us. `exchange-core`'s new engine settles
[1.4 times as fast](docs/benchmarks/market.md#futures-raced-again) on futures, Kalshi's order books and Hyperliquid's
perpetuals, and over everything together it is a draw. In a public [matching
contest](docs/benchmarks/market.md#the-public-benchmark-where-laicai-comes-last) we got every answer right and came
last of four. Among only ten accounts, unjam and tidelock untangle payments about 2.5 times as fast.
SQLite reads a few thousand balances in 10 milliseconds after a crash, and we take 350. On one
core SciPy is 6% faster through the funds. And in the newest week we have, our trading
agents were [no better than a plain schedule](docs/benchmarks/gym.md#ten-ideas-from-the-literature).
[Come and beat us, or help us win](CONTRIBUTING.md#races-laicai-loses).

## Things that really happened

We pointed laicai at the strangest days in the public records of money.

- **[The day a coin blew up.](https://zauberstern.github.io/laicai/stories.html#blown)** $16.2 million of winning bets were shut by force. The exchange
  picked 657 people. By laicai's rule it would have been 476, and by our estimate those left stood safer.
- **[Everybody owed everybody.](https://zauberstern.github.io/laicai/stories.html#circle)** Read a day of digital dollars as debts, go round in circles, and $43.7
  of $56.5 billion cancels out without anybody paying.
- **[Tidying up the world's banks.](https://zauberstern.github.io/laicai/stories.html#banks)** Take what the banks of 211 countries owe each other and cross out the circles.
  2,359 debts are left, and 202 payments would settle them. Nobody could do it in fewer than 192. A thought experiment.
- **[The funds that own each other.](https://zauberstern.github.io/laicai/stories.html#mirror)** A riddle, and it is in the official American filings. There is
  an exact answer, and a second program agreed on all 199,120,188 lines.
- **[Dear client, your money is somewhere around here.](https://zauberstern.github.io/laicai/stories.html#letters)** AIs wrote 72 friendly letters with 41 wrong
  numbers in them. laicai caught all 41, and fussed about 7 that were right. (It was tuned on them.)
- **[The door that shut in December.](https://zauberstern.github.io/laicai/stories.html#door)** Five cents a share, 26 days out of 27, in a replay. Then it was gone.

[All twelve](https://zauberstern.github.io/laicai/stories.html), each with the evidence and what it does not prove.

## What would you do with it?

| You want to… | You get… | Start here |
|---|---|---|
| **let an AI do the back office** | an assistant who reads, drafts and answers while you keep the last word. [24 tricks tried, 24 stopped](docs/THREAT_MODEL.md) | [The demo](#quick-start) |
| **show a family everything they own** | every bank, fund and farm [on one page](https://zauberstern.github.io/laicai/sides.html), to the cent. 4,000 clients [ready in 5.3 seconds](docs/benchmarks/server.md#five-costs-that-grew-with-the-office) | [Your own office](docs/running/office.md) |
| **build a payment app** | a ledger that keeps its head, and your customers' money, through a power cut | [The ledger](crates/laicai-book) |
| **run a market** | orders whose money is set aside in the same books, so there is nothing to reconcile after a crash | [Markets](docs/running/markets.md) |
| **get a town, a group or a supply chain out of debt** | circles of debt crossed out. On real payments read as debts that is 62% of a day, where pairs manage 28%. And [whom to lend a little cash to](docs/benchmarks/clearing.md#a-little-cash-from-outside), so that one dollar cancels 8 to 18 | [Debts and payments](docs/running/clearing.md) |
| **get everyone paid with less cash** | a whole day of 400 accounts settled with [73% of the money](docs/benchmarks/clearing.md#a-payment-day). The price is patience, two hours for the average dollar | [`laicai pay`](docs/running/clearing.md#a-payment-day) |
| **follow the money** | how much of this can have come from that account, through 463,957 payments, in [a third of a second](docs/benchmarks/payments.md#following-money) | [`laicai trace`](docs/running/payments.md#following-money) |
| **audit a machine** | what the AI was told, what it suggested and who said yes, checked years later with one public key and without us | [Try to break it](docs/AUDIT.md) |
| **train trading agents** | real recorded days, a real order book and every fee, from Python, at 21,821 training steps a second without a graphics card | [The gym](extensions/gym) |

Deciding for a company? [Give laicai an afternoon](docs/EVALUATING.md): your
colleagues' hardest questions, each with a command that answers it. Shopping around?
[When to pick somebody else](docs/COMPARED.md).

## Everything in the box

Ten parts over one set of books. Take the lot, or only the one you need.

| | | |
|---|---|---|
| **A ledger** | Double entry, two-phase transfers, a journal that survives a loss of power. 1.1 million real payments a second, each batch on the disk. | [`laicai-book`](crates/laicai-book) |
| **An agent gateway** | Sixteen MCP tools, signed capabilities, a policy a compliance officer can read, people who approve, and a signed receipt for every answer. A crowd at the door slows only itself. [Another vendor's MCP server](docs/RUNNING.md#other-vendors-servers) can stand behind it, and is shown only while its tools are the ones a person approved. | [`laicai-wire`](crates/laicai-wire) |
| **Look-through** | What a client owns inside their funds' funds, exactly, also where funds own each other. | [`laicai-lens`](crates/laicai-lens) |
| **An exchange** | An order book whose waiting orders are reservations in the ledger. No second record, nothing to reconcile after a crash. | [`laicai-market`](crates/laicai-market) |
| **A clearing house** | Cancels debts that run in circles, with a proof that no more could be cancelled. Then says how few payments settle the rest, and who falls if one party fails. | [`laicai net`](docs/running/clearing.md#debts-that-run-in-loops) |
| **A payment house** | A payment is final at once or waits in the ledger, and what waits is let go together, as much as can be, with a proof. | [`laicai pay`](docs/running/clearing.md#a-payment-day) |
| **A notary** | A log an auditor can check years later with one public key, and none of our software running. | [`laicai-seal`](crates/laicai-seal) |
| **A payment watch** | Loops, fan-outs and gatherings, a payment made twice, money from an account you watch: shown to the person who approves and never to the agent. | [`laicai shapes`](docs/benchmarks/payments.md#shapes-in-payments-beside-ibms), [`trace`](docs/running/payments.md#following-money) |
| **A back office** | Which line of the statement is which of the book, and which account pays which bill for the least. It says what it is sure of, and why if it cannot be done. | [`laicai pair`](docs/running/payments.md#a-statement-against-a-book-of-your-own), [`fund`](docs/running/payments.md#which-account-pays-which-bill) |
| **A training ground** | Agents that learn to trade on recorded days, in the real order book, from Python. | [`extensions/gym`](extensions/gym) |

One binary, no database, no cloud. Apache 2.0.

## What it promises

1. **Bookings never create or destroy money.** Every amount is an
   integer; floating point does not compile.
2. **Agents propose; people post.** Every proposal is checked against
   accounting rules, reserved, and waits for a human who is not the
   proposer.
3. **Untrusted text cannot steer.** Memo lines reach the agent as sealed
   handles like `memo:1:7`. A proposal that leans on one never posts unread.
4. **One agent, one client, named tools, an expiry.** A hundred agents may
   share a server. They share the books and nothing else, and take turns
   at them.
5. **Every answer comes with a receipt,** and `verify_claims` holds the
   figures in the agent's prose to the figures it was given, whether it
   writes 4,2 Mio. or 4.2 million.
6. **A crash loses at most what nobody was told.** One flipped bit anywhere
   and the books refuse to open.
7. **The agent does no arithmetic and copies no digits on trust.** It writes
   a plan; the gateway reads the document. The model never holds the figure.

These are the short form of [195 numbered promises](docs/INVARIANTS.md), each
with the tests that hold it.

## Go on, try to break it

- **Simulation.** The gateway, its records and a payment house run from a
  seed, with invented claims, poisoned memos, careless reviewers and a disk that
  tears. Fifty-three of the promises are checked throughout every run. Over
  5,000 invented offices, 6,165,787 questions and 85,964 disk disasters, none of the fifty watched then was broken (version 0.2.0).
  Take out one accounting rule and an office falls over within the first few.
- **Attacks.** `laicai attacks` mounts twenty-four and prints what stopped each.
- **Proofs.** A solver shows that the ledger's arithmetic never creates money or
  overdraws a guarded account, for every 128-bit balance, on the code that
  ships ([their limits](docs/decisions/0018-proofs-are-about-the-code-that-runs.md)).
  Another proves of any policy file that no agent can post under it
  ([what else, and what not](docs/decisions/0068-what-a-stranger-can-check.md)).
- **Judges that share no code with it.** [Eight of them](docs/design/0007-the-campaign.md), written by us in another
  language, some leaning on outside solvers, held laicai to 7,408 fresh cases. None was wrong.
- **Broken on purpose.** The money core is broken a line at a time and a test has
  to object. So are the gates in CI.
- **Worked out again.** [Two separate programs](docs/concepts/recheck.md) can
  recompute a client's worth from what the banks signed, without our server.
- **Reproducible.** A release is built three times in three places and leaves
  only if the bytes agree.

You can [check a receipt in your
browser](https://zauberstern.github.io/laicai/#check), or read
[where we would attack it first](docs/AUDIT.md).

## How it is built

<p align="center">
  <img src="assets/art/architecture.drawio.svg" alt="An agent's question enters through the door (laicai-wire, speaking MCP), is checked by the guard (laicai-flow), and is answered from the book (laicai-book) through the lens (laicai-lens); a proposal goes to the rules (laicai-gate) and waits for a person; every answer is stamped by the notary (laicai-seal) and leaves with a receipt an auditor can check. laicai-core is the floor under all of them, and laicai-sim runs the whole of it from a seed with faults injected." width="100%">
</p>

Eleven crates, to be taken singly or together. The reasoning, with the four
architectures that were set aside, is in
[the design document](docs/design/0001-architecture.md). Every decision since
has [a page of its own](docs/decisions), and
[the concept guides](docs/concepts) are the place to start.

## Current limits

One process writes the books. Copies on other machines can be made to
[agree before anyone is answered](docs/running/keeping.md#machines-that-must-agree),
but when the server is lost a person starts the next one. laicai does not
fetch from your custodian, does not price anything, does not terminate TLS,
and has a review queue without a screen in front of it. With `--history`, a
bank's movement booked long ago can be proposed a second time, and the
reviewer is not warned ([#56](https://github.com/zauberstern/laicai/pull/56)). The [threat
model](docs/THREAT_MODEL.md) says what is left to you. The project is
young: nobody has yet run it on a real client's books, and we would be glad to
help the first who does.

## Contributing

laicai is young and there is a lot to win. What would help most:

- **A screen for the people who approve.** The queue works. It has no face yet.
- **Your bank's file format.** A made-up statement in its real layout, and the code that reads it.
- **Speed.** [Six races we lose](CONTRIBUTING.md#races-laicai-loses), each with the script, the data
  and the time to beat. A judge decides whether the gain holds, and the winner goes in the changelog.
- **Company login.** Tested with a provider we wrote ourselves, and not yet with Entra, Okta or
  Keycloak.
- **Mischief.** A promise we overlooked, or [one you can break](docs/AUDIT.md).

[`CONTRIBUTING.md`](CONTRIBUTING.md) has your first hour planned. If you look after
other people's money and would like to be the first office to try it on a copy of your
books, [say hello](https://github.com/zauberstern/laicai/discussions). Want to tell
somebody about laicai? [Here are the words and the numbers](docs/TELLING.md). Security
issues go to [`SECURITY.md`](SECURITY.md).

## Acknowledgements

The ledger's shape is [TigerBeetle](https://docs.tigerbeetle.com)'s. The
simulator is in the tradition of
[FoundationDB](https://apple.github.io/foundationdb/testing.html).
The log is [Certificate Transparency](https://www.rfc-editor.org/rfc/rfc9162)'s
tree, with freshness from [GlassDB](https://arxiv.org/abs/2207.00944).
Incremental views follow [DBSP](https://arxiv.org/abs/2203.16684).
The injection defences come from [CaMeL](https://arxiv.org/abs/2503.18813)
and [FIDES](https://arxiv.org/abs/2505.23643). Storage recovery is shaped by
[protocol-aware
recovery](https://www.usenix.org/conference/fast18/presentation/alagappan)
and the [fsync
study](https://www.usenix.org/conference/atc20/presentation/rebello).
The full reading list, with what each one changed, is
[here](docs/design/0002-sources.md).

## License
Copyright 2026 Kartik ([zauberstern](https://github.com/zauberstern)).

Licensed under the [Apache License, Version 2.0](LICENSE). You may use,
modify and distribute laicai for any purpose, including commercially,
provided the [`NOTICE`](NOTICE) file is kept with what you distribute.
Documentation and artwork are licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). To cite
laicai, see [`CITATION.cff`](CITATION.cff).

<sub>Other names and marks are [their owners'](assets/logos/README.md).</sub>
