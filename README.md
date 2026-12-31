<p align="center">
  <img src="assets/brand/banner.png" alt="laicai 来财: an exact ledger, and a gateway for AI agents" width="100%">
</p>

<p align="center">
  <a href="https://zauberstern.github.io/laicai/">Site</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/BENCHMARKS.md">Benchmarks</a> ·
  <a href="docs/design/0001-architecture.md">Design</a> ·
  <a href="docs/INVARIANTS.md">Promises</a> ·
  <a href="paper/laicai.pdf">Paper</a> ·
  <a href="docs/EVALUATING.md">Give it an afternoon</a> ·
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/zauberstern/laicai/actions/workflows/ci.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/zauberstern/laicai/actions/workflows/prove.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/prove.yml/badge.svg?branch=main" alt="Proofs"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-B8693F" alt="Apache 2.0"></a>
</p>

**laicai** stands between AI agents and the books that hold other people's
money. An agent can look at what you let it see, and suggest what you let it
suggest. A person says yes or no, and every answer comes with a signed receipt.

We let a scammer talk to AI agents. The message was a prompt injection in
the text of a bank transfer, and three small open models tried to pay up in
**71 of 120** tries, or 66 when they had been warned. Behind laicai it was **0
of 120**, because a stranger's text never reaches the model. That holds for
any model, and [the paper](paper/laicai.pdf) has the method, the answers and
what it costs.

<p align="center">
  <a href="paper/laicai.pdf"><img src="docs/bench/memos.svg" alt="A scammer writes to an AI agent. How often does it try to pay? The model reads the message: 71 of 120. It was warned not to obey: 66 of 120. laicai shows a handle instead: 0 of 120." width="720"></a>
</p>

On one side are the books, exact to the cent and safe on disk. On the other is
any agent that speaks [MCP](https://modelcontextprotocol.io), the common
language between AI models and tools. laicai sits in the middle. It checks each
request against rules you can read, hides what strangers wrote, and writes down
every no as carefully as every yes.

## What it is good for

Think of an AI agent as a very fast assistant who believes everything they
read. laicai gives them books they cannot fudge and a person who signs off
every payment they suggest.

| You… | laicai… | The proof | Start here |
|---|---|---|---|
| **are letting AI agents near money** | hides strangers' messages from the agent, and asks a person before anything it suggests is paid | [24 tricks tried, 24 stopped](docs/THREAT_MODEL.md) | [Watch the demo](#quick-start) |
| **look after other people's wealth** | puts every bank, fund and farm a client owns [on one page](https://zauberstern.github.io/laicai/sides.html), right to the cent | 4,000 clients [ready in 5.3 seconds](docs/benchmarks/server.md#five-costs-that-grew-with-the-office) | [Describe your office](docs/running/office.md) |
| **build a payment app** | keeps a ledger that survives a power cut | 1.1 million real payments a second, [4.8 times TigerBeetle](docs/benchmarks/ledger.md) running on its own | [The ledger](crates/laicai-book) |
| **run a market, or settle debts and payments** | matches, cancels and settles inside the books, so there is no second record to compare | [Fastest of eight](docs/benchmarks/market.md) at matching orders, on all 75 real trading sessions | [Markets](docs/running/markets.md), [debts and payments](docs/running/clearing.md) |
| **check other people's work** | signs a receipt for everything an agent was told | [195 written promises](docs/INVARIANTS.md), each with a test that would catch us breaking it | [Try to break it](docs/AUDIT.md) |
| **like a hard problem** | still loses [six races](CONTRIBUTING.md#races-laicai-loses), and would love your help | We were 1.8 times behind on futures. Now it is [1.4](docs/benchmarks/market.md#futures-raced-again) | [Your first hour](CONTRIBUTING.md#your-first-hour) |

Deciding for your company? [Give laicai an afternoon](docs/EVALUATING.md): the
questions your colleagues will ask, with a command that answers each. Shopping
around? [See how it compares](docs/COMPARED.md) with TigerBeetle, Formance and
three others, and when to pick them instead.

## Quick start

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
laicai demo
```

The demo walks through a fictional office with one client, one agent, one
adviser named Ben and one hostile memo.
[The script](scripts/install.sh) downloads the latest release, checks its
digest and puts one file in `~/.local/bin`. There are binaries for macOS on
Apple silicon and for Linux with glibc 2.39 or newer (Ubuntu 24.04, Debian
13); [how to check where one was built](docs/RUNNING.md#getting-laicai).

Anywhere else, or to run what is on `main`, build it. That needs only Rust
and takes a few minutes:

```sh
git clone https://github.com/zauberstern/laicai && cd laicai
cargo install --path crates/laicai
```

New in 0.3.0: laicai can settle a whole day of payments between accounts, check
the figures in an agent's letters, and follow money from account to account. It
can tick off a bank statement against your books, plan which account pays which
bill, and warn whoever approves a payment that it was [made
already](docs/RUNNING.md#the-review-queue). [The notes](CHANGELOG.md) tell it as
seven short stories.

What the demo shows:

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

## Speed

Each part that has a rival was raced against the best open engine we found in
its field, on real payments, filings and orders, and held to the same answers.
These are the middle results. Where laicai loses is
[further down](#where-others-are-faster).

<p align="center">
  <a href="docs/BENCHMARKS.md"><img src="docs/bench/glance.svg" alt="Beside the best open engine we found in each field. Training a trading agent, 20.7 times JaxMARL-HFT, both without a GPU; Loops and spreads in payments, 18 times IBM's Snap ML; A client, through every fund, 5.3 times SQLite; Posting payments, each on the disk, 4.8 times TigerBeetle; Cancelling debts that run in loops, 4.1 times OR-tools, LEMON; Payments that wait for each other, 2.9 times unjam, tidelock, among 400 accounts; Matching orders, 1.6 times CppTrader, tuned for the machine, and six more; Every fund at once, 1.4 times SciPy; Matching orders and settling them, 1.1 times exchange-core 0.6.0, its experimental pipeline." width="720"></a>
</p>

<p align="center">
  <a href="assets/logos/README.md"><img src="docs/bench/company.svg" alt="Raced against TigerBeetle, PostgreSQL, exchange-core, lobster, SQLite, DuckDB, OR-tools, orderbook-rs, SciPy, LEMON, Snap ML, JaxMARL-HFT, vectorbt, NautilusTrader, bt, backtrader, tidelock, unjam, gridlock, CppTrader, Liquibook, matchcore, CoralME, orderbook in Go. On data from Polymarket, Ethereum, Kalshi, AWS Open Data, Hyperliquid, XRP Ledger, SEC filings, IBM AMLworld, Hugging Face, Zenodo, BIS, Elliptic, Binance, CME futures." width="720"></a>
</p>

## Components

Ten parts, each a crate, a command or an extension, over one set of books.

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

## How it is verified

- **Simulation.** The gateway, its records and a payment house run from a
  seed, with invented claims, poisoned memos, careless reviewers and a disk that
  tears. Fifty of the promises are checked throughout every run. Over
  5,000 seeds and 85,964 disk faults none was broken; with one accounting rule
  taken out, the first seed fails.
- **Attacks.** `laicai attacks` mounts twenty-four and prints what stopped each.
- **Proofs.** A solver shows that the ledger's arithmetic never creates money or
  overdraws a guarded account, for every 128-bit balance, on the code that
  ships ([their limits](docs/decisions/0018-proofs-are-about-the-code-that-runs.md)).
  Another proves of any policy file that no agent can post under it
  ([what else, and what not](docs/decisions/0068-what-a-stranger-can-check.md)).
- **Broken on purpose.** The money core is broken a line at a time and a test has
  to object. So are the gates in CI.
- **Worked out again.** [Two separate programs](docs/concepts/recheck.md) can
  recompute a client's worth from what the banks signed, without our server.
- **Reproducible.** A release is built three times in three places and leaves
  only if the bytes agree.

You can [check a receipt in your
browser](https://zauberstern.github.io/laicai/#check), or read
[where we would attack it first](docs/AUDIT.md).

## Measured

Every figure has its method, its script and the rounds we lost behind it, in
[`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/bench/race-real-lap-still.svg">
    <img src="docs/bench/race-real-lap.svg" alt="Four coins going round at the speed that was measured. Payments a second: laicai behind a socket 1,059,164, TigerBeetle 218,811, SQLite 168,023, PostgreSQL 177,734." width="720">
  </picture>
</p>

- **[Ten million real payments](docs/benchmarks/ledger.md),** each batch on the
  disk before it is acknowledged: 1,059,164 a second. The coins move at the
  speed that was measured.
- **[229 million orders on 75 real sessions](docs/benchmarks/market.md)** of CME
  futures, Kalshi, Hyperliquid and Polymarket. The order book was ahead of seven
  others on all 75.
- **[Every fund filing of a quarter](docs/benchmarks/funds.md):** what a client
  owns through their funds' funds, to the cent, in half a millisecond.
- **[Debts in circles](docs/benchmarks/clearing.md):** loops cancel 62% of a day
  where pairs cancel 28%, with a proof that no more could be.
- **[A payment day](docs/benchmarks/clearing.md#a-payment-day)** among 400
  accounts settled whole with 73% of the money. The price is time: the average
  dollar waited two hours.
- **[From question to signed receipt](docs/benchmarks/server.md)** in 64 µs, and
  18,819 answers a second for 256 connections, on four shared cores. An agent
  with 500 connections slows only itself.
- **[Where did this money come from?](docs/benchmarks/payments.md#following-money)**
  The least and the most that can have been passed on, among a day's 463,957
  payments, in a third of a second.
- **[Which line is which?](docs/benchmarks/payments.md#pairing-a-statement-with-a-book)**
  In invented months full of equal amounts, 59% paired rightly where the best
  simple rule managed 27%. Of the pairs it called sure, 99.8% were.
- **[Did the agent get its numbers right?](docs/decisions/0056-a-letter-may-round.md)**
  Small AI models wrote 72 letters to clients, with 41 wrong figures in them.
  laicai caught all 41 and wrongly complained about 7. We tuned it on those
  same letters, so expect a little less on yours.
- **[What would that strategy have earned?](docs/benchmarks/strategies.md)**
  laicai replays old trading days and charges every fee. We wrote down 26
  strategies first and then tested them. One held up. These are replays, and no
  order was sent.

<a name="where-others-are-faster"></a>
**Where others are faster.** The new pipeline of `exchange-core` settles
1.4 times as fast on futures, Kalshi's order books and Hyperliquid's perpetuals, where a
few instruments make the day. On futures it was
[1.8 times](docs/benchmarks/market.md#futures-raced-again) before. In the public
[matching benchmark](docs/benchmarks/market.md#the-public-benchmark-where-laicai-comes-last)
laicai's order book came last of four. In a payment house of ten accounts unjam and
tidelock were about twice as fast or more. After a crash SQLite reads a few
thousand balances in 10 milliseconds, where laicai first brings back all 2.2
million in 0.35 seconds. On one core SciPy is through all funds 6% sooner. And
in the newest week we have, our trained agents were [no better than a plain
schedule](docs/benchmarks/gym.md#ten-ideas-from-the-literature).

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

`make quick` checks a change within a few minutes, a failing simulator seed
replays exactly, and every promise has a name you can search for. Work that
would help most:

- **Custodian formats.** A made-up statement in a real bank's layout, and the
  code that reads it.
- **Performance.** [Six races laicai loses](CONTRIBUTING.md#races-laicai-loses),
  or a faster configuration of an engine we raced. A judge decides whether the
  gain holds.
- **A review screen.** The review queue is an endpoint and has no interface
  yet.
- **Company login.** It has been tested with a provider we wrote ourselves,
  and not yet with Entra, Okta or Keycloak.
- **Promises.** One we overlooked, or one you can break.

[`CONTRIBUTING.md`](CONTRIBUTING.md) has the details, and a first hour planned
for you.
[Discussions](https://github.com/zauberstern/laicai/discussions) is open for
questions, and to anyone who keeps books for other people and would like to
try laicai on a copy of theirs. Security issues go to [`SECURITY.md`](SECURITY.md).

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
