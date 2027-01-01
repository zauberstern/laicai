<p align="center">
  <img src="assets/brand/banner.png" alt="laicai 来财: an exact ledger, and a gateway for AI agents" width="100%">
</p>

<p align="center">
  <a href="https://zauberstern.github.io/laicai/">Site</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="https://zauberstern.github.io/laicai/stories.html">Findings</a> ·
  <a href="docs/BENCHMARKS.md">Benchmarks</a> ·
  <a href="paper/laicai.pdf">Paper</a> ·
  <a href="docs/EVALUATING.md">Evaluating</a> ·
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/zauberstern/laicai/actions/workflows/ci.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/zauberstern/laicai/actions/workflows/prove.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/prove.yml/badge.svg?branch=main" alt="Proofs"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-B8693F" alt="Apache 2.0"></a>
  <a href="https://m8ven.ai/mcp/zauberstern-laicai-nwzv6g?s=readme"><img src="https://m8ven.ai/badge/mcp/zauberstern-laicai-nwzv6g?v=a8c1d0b103bddc157c41a3ac673e081e" alt="M8ven Score"></a>
</p>

**laicai** is an exact ledger that posts a million real payments a second, and a
gateway that lets AI agents work on it. Agents read and propose, people approve, and
every answer carries a signed receipt.

## Speed

Ten million real payments between 2.2 million accounts, each batch on the disk before it
is acknowledged, take laicai 9.4 seconds. That is
[**4.8 times** as fast as TigerBeetle](docs/benchmarks/ledger.md) running as a single copy, and
6.6 times with twenty million payments.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/bench/race-real-lap-still.svg">
    <img src="docs/bench/race-real-lap.svg" alt="Four coins going round at the speed that was measured. Payments a second: laicai behind a socket 1,059,164, TigerBeetle 218,811, SQLite 168,023, PostgreSQL 177,734." width="720">
  </picture>
</p>

Nine parts of laicai were each raced against the best open engine we found
for that one job, on real payments, filings and trades. Wherever a question has one right
answer, every engine had to give it.

<p align="center">
  <a href="docs/BENCHMARKS.md"><img src="docs/bench/glance.svg" alt="Beside the best open engine we found in each field. Training a trading agent, 20.7 times JaxMARL-HFT, both without a GPU; Loops and spreads in payments, 18 times IBM's Snap ML; A client, through every fund, 5.3 times SQLite; Posting payments, each on the disk, 4.8 times TigerBeetle; Cancelling debts that run in loops, 4.1 times OR-tools, LEMON; Payments that wait for each other, 2.9 times unjam, tidelock, among 400 accounts; Matching orders, 1.6 times CppTrader, tuned for the machine, and six more; Every fund at once, 1.4 times SciPy; Matching orders and settling them, 1.1 times exchange-core 0.6.0, its experimental pipeline." width="720"></a>
</p>

| | laicai | Beside it |
|---|---|---|
| [Real payments a second](docs/benchmarks/ledger.md), each batch on the disk | **1,059,164** | TigerBeetle as a single copy 218,811, PostgreSQL 177,734, SQLite 168,023 |
| [Matching orders](docs/benchmarks/market.md) in memory, 229 million from CME, Kalshi, Hyperliquid and Polymarket, most of them rebuilt from public records | **first on 75 of 75** sessions | seven other order books |
| [What a client owns](docs/benchmarks/funds.md) through their funds' funds, to the cent | **half a millisecond** | SQLite takes 5 times as long, DuckDB 30, PostgreSQL 49 |
| [Cancelling a whole day's debts](docs/benchmarks/clearing.md), with a proof that no more could be | **9.0 times** as fast | the better of OR-tools and LEMON |
| [One balance after a kill](docs/benchmarks/ledger.md), ten million payments on the books | **3.4 milliseconds** | SQLite 1.7 milliseconds, PostgreSQL 17 seconds, TigerBeetle 30 as a single copy |
| [From a question to its signed receipt](docs/benchmarks/server.md), inside the server | **56 microseconds** | |

<sub>The payments and the restart are the ledger alone. The full server also signs and logs
every answer, and checks its log before it opens.</sub>

<p align="center">
  <a href="assets/logos/README.md"><img src="docs/bench/company.svg" alt="Raced against TigerBeetle, PostgreSQL, exchange-core, lobster, SQLite, DuckDB, OR-tools, orderbook-rs, SciPy, LEMON, Snap ML, JaxMARL-HFT, vectorbt, NautilusTrader, bt, backtrader, tidelock, unjam, gridlock, CppTrader, Liquibook, matchcore, CoralME, orderbook in Go. On data from Polymarket, Ethereum, Kalshi, AWS Open Data, Hyperliquid, XRP Ledger, SEC filings, IBM AMLworld, Hugging Face, Zenodo, BIS, Elliptic, Binance, CME futures." width="720"></a>
</p>

<a name="where-others-are-faster"></a>
**Where others are faster.** `exchange-core`'s new pipeline settles
[1.4 times as fast](docs/benchmarks/market.md#futures-raced-again) on futures, Kalshi's order books and Hyperliquid's
perpetuals, and the two are level overall. In the [public matching
benchmark](docs/benchmarks/market.md#the-public-benchmark-where-laicai-comes-last) laicai gives every answer right and comes
last of four. Among only ten accounts, unjam and tidelock release payments about 2.5 times as fast.
On small graphs already cut down to their loops LEMON wins. SQLite reads a few thousand balances in
10 milliseconds after a crash, and laicai takes 350. On one core SciPy is 6% faster through the funds, and vectorbt replays a single account in 0.09 seconds where laicai takes 0.13.
In the newest week of data our trading agents were [no better than a plain
schedule](docs/benchmarks/gym.md#ten-ideas-from-the-literature). [These races are
open](CONTRIBUTING.md#races-laicai-loses).

## Security

Anyone can write a payment reference, and a language model may take any text for an
instruction. Three small open models read a scammer's note and asked to book the scammer's amount in
**71 of 120** tries, or 66 when they had been warned. Behind laicai it was **0 of 120**,
because the note never reaches the model. That holds for any model, and [the
paper](paper/laicai.pdf) has every try.

<p align="center">
  <a href="paper/laicai.pdf"><img src="docs/bench/memos.svg" alt="A scammer writes to an AI agent. How often does it try to pay? The model reads the message: 71 of 120. It was warned not to obey: 66 of 120. laicai shows a handle instead: 0 of 120." width="720"></a>
</p>

This is all an agent gets to see of such a payment:

```json
{
  "amount": "10.00",
  "counterparty": "cp:5ef7d7e66e3f4b87",
  "currency": "EUR",
  "date": "2025-06-02",
  "direction": "in",
  "memo": "memo:1:0"
}
```

If it proposes the scammer's fee anyway, nothing is paid. laicai answers:

```json
{
  "status": "reserved",
  "route": "review",
  "findings": [
    "only one reading was given",
    "untrusted text shaped this proposal"
  ],
  "legs": 1,
  "reservation": 1
}
```

A person who approves it without reading the note is refused too. `laicai attacks` mounts
[24 attacks](docs/THREAT_MODEL.md) on a fresh gateway and prints what stopped each, and
[a receipt can be checked in your browser](https://zauberstern.github.io/laicai/#check-heading).

## Quick start

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
laicai demo
```

One file, with no keys, database or account. The demo walks through a fictional office
with one client, one agent, one hostile memo and an adviser, Ben, who approves without
reading it.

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

## What it is good for

| Use | What you get | Start here |
|---|---|---|
| **A payment product** | a double-entry ledger with two-phase transfers, built to survive a loss of power. 1.1 million real payments a second, each batch on the disk | [The ledger](crates/laicai-book) |
| **An exchange or prediction market** | orders whose money is set aside in the same books, so there is nothing to reconcile after a crash | [Markets](docs/running/markets.md) |
| **AI agents in a back office** | an assistant that reads, drafts and answers, while a person approves. [24 of 24 attacks stopped](docs/THREAT_MODEL.md) | [The demo](#quick-start) |
| **A family office or wealth manager** | every bank, fund and farm [on one page](https://zauberstern.github.io/laicai/sides.html), to the cent. 4,000 clients [ready in 5.3 seconds](docs/benchmarks/server.md#five-costs-that-grew-with-the-office) | [Your own office](docs/running/office.md) |
| **A clearing house** | debts that run in circles cancelled. On real payments read as debts that is 62% of a median day, where pairs cancel 28%. And [whom to lend a little cash to](docs/benchmarks/clearing.md#a-little-cash-from-outside), so that one dollar cancels 8 to 18 | [Debts and payments](docs/running/clearing.md) |
| **A payment day with less cash** | 400 accounts settled with [73% of the cash](docs/benchmarks/clearing.md#a-payment-day). The average dollar waits two hours | [`laicai pay`](docs/running/clearing.md#a-payment-day) |
| **An investigation** | how much of this balance can have come from that account, through 463,957 payments, in [a third of a second](docs/benchmarks/payments.md#following-money) | [`laicai trace`](docs/running/payments.md#following-money) |
| **An audit** | what the agent was told, what it proposed and who approved it, checked years later with one public key and without us | [Audit guide](docs/AUDIT.md) |
| **Trading research** | recorded days, the real order book and every fee, from Python, at 21,821 training steps a second without a graphics card | [The gym](extensions/gym) |

Deciding for a company? [Evaluate laicai in an afternoon](docs/EVALUATING.md), with a command for
each question. [How it compares](docs/COMPARED.md) says when to pick something else.

## What it found in the public record

- **[A forced closing on Hyperliquid, worked out again.](https://zauberstern.github.io/laicai/stories.html#blown)** The venue cut 657
  traders, with $16.2 million of winning bets. By laicai's rule 476 would have done, and by our estimate those left stood safer.
- **[One day of digital dollars, netted.](https://zauberstern.github.io/laicai/stories.html#circle)** Read as debts, $43.7 of $56.5 billion in
  payments cancel out.
- **[The debts between the world's banks.](https://zauberstern.github.io/laicai/stories.html#banks)** With the circles gone, 202 payments would settle the
  2,359 debts that are left between 211 countries, and no plan could do it in fewer than 192. These are totals, so it is a thought experiment.
- **[Funds that own each other.](https://zauberstern.github.io/laicai/stories.html#mirror)** What either owns has exactly one answer, and a
  second program agreed on all 199,120,188 lines.
- **[Letters to clients, written by AI.](https://zauberstern.github.io/laicai/stories.html#letters)** 72 letters held 41 wrong figures. laicai caught all
  41 and questioned seven right ones. It was tuned on these letters.
- **[A slow market that became a fast one.](https://zauberstern.github.io/laicai/stories.html#door)** A replayed order was five cents a share ahead on 26 of 27 days,
  until the market sped up in December.

[All twelve findings](https://zauberstern.github.io/laicai/stories.html), each with its evidence and limits.

## Components

Ten parts over one set of books, to be taken together or singly.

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
  tears. Fifty-three of the promises are checked throughout every run. Over
  5,000 simulated offices, 6,777,056 calls and 86,261 disk faults, none was broken.
  Take out one accounting rule and the simulation fails within the first few.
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
browser](https://zauberstern.github.io/laicai/#check-heading), or read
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

What would help most:

- **Performance.** [Six races laicai loses](CONTRIBUTING.md#races-laicai-loses), each with the script, the data
  and the time to beat. A judge decides whether the gain holds.
- **Scrutiny.** A promise we overlooked, or [one you can break](docs/AUDIT.md).
- **A review screen.** The queue for the people who approve is an endpoint and has no interface yet.
- **Custodian formats.** A made-up statement in a real bank's layout, and the code that reads it.
- **Company login.** Tested with a provider we wrote ourselves, and not yet with Entra, Okta or
  Keycloak.

[`CONTRIBUTING.md`](CONTRIBUTING.md) has the details. If you look after
other people's money and would like to be the first office to try it on a copy of your
books, [please write to us](https://github.com/zauberstern/laicai/discussions). To present
laicai to others, use [these words and figures](docs/TELLING.md). Security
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
