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
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/zauberstern/laicai/actions/workflows/ci.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/zauberstern/laicai/actions/workflows/prove.yml"><img src="https://github.com/zauberstern/laicai/actions/workflows/prove.yml/badge.svg?branch=main" alt="Proofs"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-B8693F" alt="Apache 2.0"></a>
</p>

**laicai** stands between AI agents and the books that hold other people's
money. An agent may read what it is permitted to see and propose what it is
permitted to propose. A person approves, and every answer carries a signed
receipt.

We let a scammer talk to AI agents. The message was a prompt injection in
the text of a bank transfer, and three small open models tried to pay up in
**71 of 120** tries, or 66 when they had been warned. Behind laicai it was **0
of 120**, because a stranger's text never reaches the model. That holds for
any model, and [the paper](paper/laicai.pdf) has the method, the answers and
what it costs.

<p align="center">
  <a href="paper/laicai.pdf"><img src="docs/bench/memos.svg" alt="A scammer writes to an AI agent. How often does it try to pay? The model reads the message: 71 of 120. It was warned not to obey: 66 of 120. laicai shows a handle instead: 0 of 120." width="720"></a>
</p>

On one side are the books: double entry, exact to the cent, safe on disk. On
the other is any agent that speaks [MCP](https://modelcontextprotocol.io).
The gateway between them holds each request to a written policy, keeps text
written by strangers away from the model, and records what it refuses as
carefully as what it allows.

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

New in 0.3.0: a payment house, a claim checker that lets a letter round, and a
server that a crowd cannot hold up. [The notes](CHANGELOG.md) tell it as five
short stories. On `main` since: laicai follows money through other people's
accounts, pairs a bank's statement with a book, plans which account pays which
bill, and warns whoever approves of a payment that was [made
already](docs/RUNNING.md#the-review-queue).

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
<summary><b>The fifteen tools</b></summary><a name="plugging-in-an-agent"></a>

| | |
|---|---|
| `overview` | the first screen of a client portal in one call, showing nothing its parts would not |
| `nav`, `transactions` | what the client has, largest first and a page at a time, now or at the close of any day at that day's prices, and what moved |
| `custody`, `reconcile` | what each bank keeps, adding up to the whole; a bank's statement, typed in or as the file the bank sent (MT535, MT940, camt.053), against the book, line by line |
| `private_assets` | holdings with no price: promised, called, sent back, still callable, last valued and when, and a rate of return given as bounds |
| `exposure`, `breakdown` | look-through by issuer, country, sector or currency, net of hedges |
| `performance` | time-weighted and money-weighted returns, measured on each day's value as the book and that day's prices give it, restatements explained; the days are kept, and a correction values only what it touches |
| `check_trade` | a trade against the mandate, before it exists |
| `propose_booking` | a purchase, sale, dividend, split, return of capital, fee, capital call or distribution, for a person to approve |
| `calculate`, `verify_claims` | exact arithmetic, and a check of every figure in a draft |
| `read_document`, `run_plan` | a dividend notice, a capital call or a bank's file read by the gateway and booked without its figures passing through the model; a call that asks for payment to an account not on file takes two people |
</details>

## Speed

Each part that has a rival was raced against the best open engine we found
in its field. These are the middle results, and where laicai loses is
[further down](#where-others-are-faster).

<p align="center">
  <a href="docs/BENCHMARKS.md"><img src="docs/bench/glance.svg" alt="Beside the best open engine we found in each field. Training a trading agent, 20.7 times JaxMARL-HFT, both without a GPU; Loops and spreads in payments, 14 times IBM's Snap ML; A client, through every fund, 4.9 times SQLite; Posting payments, each on the disk, 4.6 times TigerBeetle; Cancelling debts that run in loops, 3.8 times OR-tools, LEMON; Payments that wait for each other, 2.8 times unjam, tidelock, among 400 accounts; Matching orders, 1.6 times CppTrader, tuned for the machine, and six more; Every fund at once, 1.3 times SciPy; Matching orders and settling them, 0.9 times exchange-core 0.6.0, its experimental pipeline." width="720"></a>
</p>

The races use real payments, real filings and real order flow, and every
engine is held to the same answers wherever a question has one. The scripts
are in the repository, and improvements to any of the engines are welcome.

<p align="center">
  <a href="assets/logos/README.md"><img src="docs/bench/company.svg" alt="Raced against TigerBeetle, PostgreSQL, exchange-core, lobster, SQLite, DuckDB, OR-tools, orderbook-rs, SciPy, LEMON, Snap ML, JaxMARL-HFT, vectorbt, NautilusTrader, bt, backtrader, tidelock, unjam, gridlock, CppTrader, Liquibook, matchcore, CoralME, orderbook in Go. On data from Polymarket, Ethereum, Kalshi, AWS Open Data, Hyperliquid, XRP Ledger, SEC filings, IBM AMLworld, Hugging Face, Zenodo, BIS, Elliptic, Binance, CME futures." width="720"></a>
</p>

## Components

Ten parts, each a crate, a command or an extension, over one set of books.

| | | |
|---|---|---|
| **A ledger** | Double entry, two-phase transfers, a journal that survives a loss of power. 1.3 million real payments a second, each batch on the disk. | [`laicai-book`](crates/laicai-book) |
| **An agent gateway** | Fifteen MCP tools, signed capabilities, a policy a compliance officer can read, people who approve, and a signed receipt for every answer. A crowd at the door slows only itself. | [`laicai-wire`](crates/laicai-wire) |
| **Look-through** | What a client owns inside their funds' funds, exactly, also where funds own each other. | [`laicai-lens`](crates/laicai-lens) |
| **An exchange** | An order book whose waiting orders are reservations in the ledger. No second record, nothing to reconcile after a crash. | [`laicai-market`](crates/laicai-market) |
| **A clearing house** | Cancels debts that run in circles, with a proof that no more could be cancelled. Then says how few payments settle the rest, and who falls if one party fails. | [`laicai net`](docs/RUNNING.md#debts-that-run-in-loops) |
| **A payment house** | A payment is final at once or waits in the ledger, and what waits is let go together, as much as can be, with a proof. | [`laicai pay`](docs/RUNNING.md#a-payment-day) |
| **A notary** | A log an auditor can check years later with one public key, and none of our software running. | [`laicai-seal`](crates/laicai-seal) |
| **A payment watch** | Loops, fan-outs and gatherings, a payment made twice, money from an account you watch: shown to the person who approves and never to the agent. | [`laicai shapes`](docs/benchmarks/payments.md#shapes-in-payments-beside-ibms), [`trace`](docs/RUNNING.md#following-money) |
| **A back office** | Which line of the statement is which of the book, and which account pays which bill for the least. It says what it is sure of, and why if it cannot be done. | [`laicai pair`](docs/RUNNING.md#a-statement-against-a-book-of-your-own), [`fund`](docs/RUNNING.md#which-account-pays-which-bill) |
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

There are 177 of these, numbered, each with the tests that hold it, in
[`docs/INVARIANTS.md`](docs/INVARIANTS.md).

## How it is verified

- **Simulation.** A deterministic simulator drives the whole system through
  invented claims, poisoned memos, careless reviewers, leaping clocks and a
  disk that tears and flips bits, and checks every promise after every step.
  Over 5,000 seeds, 6,165,787 tool calls and 85,964 disk faults, no promise
  was broken. With one accounting rule removed, the first seed fails. A
  payment house now runs beside the office, with crashes, damaged journals
  and orders nobody gave.
- **Attacks.** `laicai attacks` mounts twenty-four, from a poisoned memo to a
  notary keeping two histories, and prints what stopped each.
- **Proofs.** A solver shows that the ledger's arithmetic never creates money
  or overdraws a guarded account, for every balance a 128-bit number can
  hold. The proofs are about the code that ships, and
  [their limits](docs/decisions/0018-proofs-are-about-the-code-that-runs.md)
  are written down.
- **Mutation testing.** The money core is broken a line at a time, and a test
  is expected to object. The gates in CI are broken on purpose too, to show
  that they would close.
- **Independent recomputation.** An old answer can be asked again of the
  books as they stood that second. A client's worth can be recomputed from
  what the banks signed, by
  [two separate programs](docs/concepts/recheck.md), without our server.
- **Reproducible binaries.** Each release is built three times in three
  places and leaves only if the bytes agree.

You can [check a receipt in your
browser](https://zauberstern.github.io/laicai/#check), or read
[where we would attack it first](docs/AUDIT.md).

## Measured

Every figure comes with its method, the script that reruns it and the
rounds we lost, in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md). Every engine in
a race ran on the same machine, a virtual one with four cores.

**Ten million real payments.** Two dollar stablecoins, 2.2 million
accounts, every engine through its native client, each batch on the disk
before it is acknowledged. The coins move at the speed that was measured.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/bench/race-real-lap-still.svg">
    <img src="docs/bench/race-real-lap.svg" alt="Four coins going round at the speed that was measured. Payments a second: laicai behind a socket 1,333,327, TigerBeetle 292,351, SQLite 219,871, PostgreSQL 216,468." width="720">
  </picture>
</p>

| Behind a socket, history on disk | laicai | TigerBeetle | PostgreSQL | SQLite |
|---|---:|---:|---:|---:|
| Payments a second | **1,333,327** | 292,351 | 216,468 | 219,871 |
| In batches of a hundred | **846,355** | 70,214 | 125,591 | 267,921 |
| One at a time | **13,819** | 2,910 | 4,618 | 12,352 |
| Slowest batch in a hundred | **19 ms** | 52 ms | 57 ms | 57 ms |
| An account's ten latest payments | **10 µs** | 965 µs | 65 µs, indexed | 20 µs, indexed |
| One balance after a kill | 2.6 ms | 24 s | 14 s | **1.3 ms** |
| 2,197 balances after a kill | 0.28 s | 24 s | 15 s | **0.008 s** |

laicai was faster than TigerBeetle and PostgreSQL in all 171 comparisons,
and than SQLite in 66 of 81, counting all three ways it was run, two of them
inside the client's process (behind the socket alone: 57 of 57, and 19 of
27)
([every one, and the
method](docs/benchmarks/ledger.md#the-same-race-on-real-payments)).
The rows of small batches are the first 200,000 payments and the first 4,000.
TigerBeetle ran as a single copy, and it is built to be several; on another
run it was back in 3 seconds and not 24. Its opponent here is laicai's
book behind a small server made for the race, where `laicai serve` also signs
and logs each answer. The disk was a cloud machine's, which acknowledges a
write sooner than a disk of your own would, for every engine alike.

**Seventy-five sessions of real trading.** CME futures, Kalshi, Hyperliquid and
Polymarket: 229 million orders that none of the engines had seen, with every
engine held to the same trades. laicai's order book was ahead of seven others
on all 75. The next fastest, CppTrader, took 1.6 times as long, though it was
compiled for that very processor and laicai was not. Settling every trade is
harder. There an order that waits is a reservation in the ledger, and every
transfer is kept. laicai took two thirds of the time of `exchange-core` 0.6.0 as it
comes, and is level with the experimental pipeline that came out in December:
ahead on Polymarket and on Hyperliquid's spot and outcome markets, and well
behind on futures, Kalshi's order books and Hyperliquid's perpetuals. No engine
wrote to a disk.

<p align="center">
  <a href="docs/benchmarks/market.md#seventy-five-sessions-nobody-had-raced"><img src="docs/bench/race-market-fresh.svg" alt="229 million orders nobody had raced, in seven kinds of market. CME futures: settled market 0.6 times, order book 1.4 times; Kalshi: settled market 0.6 times, order book 1.5 times; Hyperliquid™, perpetuals: settled market 0.6 times, order book 1.7 times; Hyperliquid™, stocks and goods: settled market 0.9 times, order book 1.9 times; Hyperliquid™, spot: settled market 4.5 times, order book 1.9 times; Hyperliquid™, outcomes: settled market 2.8 times, order book 2.0 times; Polymarket: settled market 1.4 times, order book 1.7 times." width="720"></a>
</p>

An earlier race over [six records and 424 million
orders](docs/benchmarks/market.md#a-market-on-six-records-of-real-trading) had laicai
ahead of `exchange-core` 0.5.3 on 267 of 268 days and sessions.

**Funds inside funds.** What does a client own once every fund they hold is
opened up, and the funds inside it? On a quarter of the SEC's real filings,
2.7 million holdings, laicai answers the median client 4.9 times sooner than
SQLite, 29 times sooner than DuckDB and 47 times sooner than PostgreSQL, to
the cent. Some funds own each other, in 24 of the last 28 quarters; laicai
[solves for what each holds in the
end](docs/benchmarks/funds.md#funds-that-hold-each-other), and a second program
with fractions agreed on all 199 million lines.

**Debts in circles.** `laicai net` finds the most that can be cancelled
among parties who owe each other, with nobody paying, and proves there is no
more. On twenty days of real stablecoin payments, read as if they were
debts, it was 2.1, 3.8 and 8.5 times as fast as the fastest of OR-tools and
LEMON on graphs of an hour, six hours and a day, and lost none of the sixty.
Netting pair by pair cancels 28% of such a day; loops cancel 62% ([how, and
on real debts](docs/benchmarks/clearing.md#debts-around-loops)).

**Payments that wait for each other.** A waits for B, who waits for C, who
waits for A, and nobody is paid. `laicai pay` settles all three in one
instant, and proves after each step that nothing still waiting could have
gone. On twenty days of real stablecoin payments among a day's 400 largest
accounts, the day settled whole with 73% of the money it takes when nobody
waits. With that money and payments made one by one, 32% of the value never
settled. The price is time: the average dollar waited two hours
([all levels between](docs/benchmarks/clearing.md#a-payment-day)). Beside the open
programs that do this, tidelock, unjam and gridlock, every finished day had
the same answer, and laicai was 2.8 times as fast as the fastest of them,
one payment after another ([the race](docs/benchmarks/clearing.md#the-payment-day-raced)).

**From question to receipt.** Asking what a client is worth takes 64 µs,
from JSON in to signed receipt out, at the median of 200,000 calls on a
shared cloud machine. With a disk under it no answer leaves before its
record is down, and everyone waiting [shares one flush and one
signature](docs/benchmarks/server.md#many-agents-one-server): 256 connections get
13,228 answers a second on four cores they share with the server. An agent
with 500 connections slows itself. Another beside it has its answer in 1.7
milliseconds, where it once waited 306 ([how](docs/benchmarks/server.md#a-crowd-at-the-door)).

**Where did this money come from?** An account that received money from a
swindler had other money too. `laicai trace` gives the least and the most that
can have been passed on, with the payments that show why it is no more, and what follows by the courts'
rule of first in, first out. Among the 463,957 stablecoin payments of a day, a question
takes a third of a second ([how](docs/benchmarks/payments.md#following-money)).

**Which line is which?** Four rents of the same amount on one statement: taking
the nearest line first starts a chain of wrong pairs. `laicai pair` weighs all lines
together. In a hundred invented months where the same few amounts keep coming it paired
59% rightly, where the best simple rule managed 27%, and of the pairs it
called sure 99.8% were ([how](docs/benchmarks/payments.md#pairing-a-statement-with-a-book)).

**A window that closed.** Polymarket's quotes used to follow Binance late
enough to be caught. `laicai lag` sent an order into 42 recorded days for
every sharp move of Bitcoin, on a test written down beforehand. On the 27
days recorded between 17 October and 13 December 2026 those orders were 5.1
cents a share ahead after fees half a minute later, and 4.5 by how the
rounds ended; 26 days were up. From 14 December there is no gain to be
shown, and since the 18th they are 0.3 cents behind ([the test, and what it cannot
show](docs/benchmarks/strategies.md#a-slow-market-and-whether-it-can-be-caught)). It is
a replay. No order was sent. Resting orders, buying favourites and selling
longshots were then tried on the days since the change, and [none was
ahead](docs/benchmarks/strategies.md#what-else-was-tried-on-the-days-since).

**Prices that are fair.** The same question was then put to every market
Polymarket has decided: 395 million trades from April to September 2026 to
explore, five rules frozen, October and November to judge them once. Buyers
at every price were within a cent and a half a share of even. The five
rules made 0.9 to 2.3 cents a share where they were chosen and [nothing
that can be told from luck](docs/benchmarks/strategies.md#and-on-every-other-market)
where they were not.

<p align="center">
  <a href="docs/benchmarks/strategies.md#and-on-every-other-market"><img src="docs/bench/odds-fair.svg" alt="Prices that are fair. At every price from 1 to 99 cents, people who bought at the price shown were within a cent and a half a share of even. Five rules chosen on those months made 0.9 to 2.3 cents a share there, and on October and November none can be told from nothing." width="720"></a>
</p>

**Agents in a slow market.** `laicai gym` can now show an agent a price
from outside the market, so the same days became a task: Binance's price,
the order book, and half a minute to trade 20 shares. On days of the old
engine that no agent had seen, networks that were first taught the fixed
rule made $1.08 a game where the rule made $0.59. On the engine that runs
now no kind of network was ahead, and the best of them had all but
stopped trading ([the test, written down
first](docs/benchmarks/strategies.md#agents-trained-on-it)).

<p align="center">
  <a href="docs/benchmarks/strategies.md#agents-trained-on-it"><img src="docs/bench/gym-lag.svg" alt="Agents in a slow market. old engine, the rule: +0.59; old engine, PPO from nothing, 4 networks: -0.63; old engine, PPO taught the rule, 4 networks: +1.08; new engine, the rule: -0.09; new engine, PPO from nothing, 4 networks: -0.16; new engine, PPO taught the rule, 4 networks: -0.34." width="720"></a>
</p>

<p align="center">
  <a href="docs/benchmarks/strategies.md#a-slow-market-and-whether-it-can-be-caught"><img src="docs/bench/lag-window.svg" alt="A window that closed. Until 13 December the quotes answered a move of Bitcoin after a median of 272 ms and an order sent at each move was 5.1 cents a share ahead after fees. Since 18 December they answer after 39 ms and the same order is 0.3 cents behind." width="720"></a>
</p>

**A strategy that held, and proof of what it came to.** Follow the buyers:
each week own the ten coins they take most, be short the ten they take
least. One of 26 rules pushed before 2023 to 2026 were read, it made 99% a
year after costs, not compounded, with falls of 38 to 59% on the way. Of [7,000 accounts that
drew lots](docs/benchmarks/strategies.md#one-strategy-that-held) instead, 4 ended as rich,
and Bitcoin, bought and kept, made 29,741 dollars of 10,000.
`laicai replay` books every dollar of it, counts the funding that made 56,485
dollars into 219,113, and closes the account when [too much is
borrowed](docs/benchmarks/strategies.md#what-laicai-adds-to-it), where vectorbt keeps
one open that is below nothing. [Four other
programs](docs/benchmarks/strategies.md#beside-four-other-programs), once we had taught
them funding, say the same to within 0.06%: NautilusTrader to 16 cents, in 44
times the time, and vectorbt to 2 dollars, a little faster than laicai. It is a
replay. No order was sent.

<p align="center">
  <a href="docs/benchmarks/strategies.md#one-strategy-that-held"><img src="docs/bench/strategies-story.svg" alt="Ten thousand dollars that followed the buyers. Prices came from Binance through a record on Hugging Face. Every Sunday the strategy owned the ten coins bought hardest and bet against the ten bought least. laicai kept the account. 10,000 dollars became 219,113; the same money kept in Bitcoin became 29,741, and coins drawn by lot left 5,963 in the middle case. It fell by 46% on the way. Four other programs, NautilusTrader, vectorbt, bt and backtrader, came to between 219,002 and 219,114." width="720"></a>
</p>

<p align="center">
  <a href="docs/benchmarks/strategies.md#beside-four-other-programs"><img src="docs/bench/strategies-rivals.svg" alt="The same strategy in five programs. With funding, ten thousand dollars became 219,113 in laicai, 219,112 in NautilusTrader, 219,114 in vectorbt and backtrader and 219,002 in bt. laicai has funding and the closing of an account built in, NautilusTrader in its newer engine, and the other three needed our add-ons for funding. Only laicai was found to have a journal that refuses a flipped bit. One account took vectorbt 0.09 seconds once compiled, laicai 0.13, bt 1.21, NautilusTrader 5.74 and backtrader 6.46. NautilusTrader and backtrader send live orders, laicai does not." width="720"></a>
</p>

<a name="where-others-are-faster"></a>
**Where others are faster.** In a payment house of ten accounts laicai lost
all twenty days, to unjam and to tidelock, and took more than twice as long.
On futures the new pipeline of `exchange-core` 0.6.0 settles 1.8 times as fast,
and on Kalshi's order books and Hyperliquid's perpetuals 1.6 times: laicai gives an
instrument to one thread, and there one or a few make the day.
With a single thread the market does 58 to 94% of
the work of `exchange-core` 0.5.3, which is a pipeline over several, on all six
records; laicai needs its four. It keeps the whole history in memory, and on
the largest day needed 4 GiB for it where `exchange-core` needed 2 to 4.
After a crash SQLite reads 2,197 balances from all over the book in 8
milliseconds, where laicai brings back all 2.2 million in 0.28 seconds
first. On one core SciPy looks through the funds 6% sooner. Hand LEMON a
debt graph that somebody has already cut down to its loops and it wins the
smaller ones. In a payment house of only ten parties unjam is two to four
times as fast and tidelock twice. And our trained agents still [do not beat a plain
schedule](docs/benchmarks/gym.md#a-training-ground-for-agents).

## How it is built

<p align="center">
  <img src="assets/art/architecture.drawio.svg" alt="An agent's question enters through the door (laicai-wire, speaking MCP), is checked by the guard (laicai-flow), and is answered from the book (laicai-book) through the lens (laicai-lens); a proposal goes to the rules (laicai-gate) and waits for a person; every answer is stamped by the notary (laicai-seal) and leaves with a receipt an auditor can check. laicai-core is the floor under all of them, and laicai-sim runs the whole of it from a seed with faults injected." width="100%">
</p>

Eleven crates, to be taken singly or together. The reasoning, with the four
architectures that were set aside, is in
[the design document](docs/design/0001-architecture.md). Every decision since
has [a page of its own](docs/decisions), and
[the concept guides](docs/concepts) are the place to start.

## Who it is for

- **Wealth managers, private banks, family offices:** many custodians,
  funds inside funds, holdings nobody prices, and
  [one exact page per client](https://zauberstern.github.io/laicai/sides.html).
- **Fintechs:** a ledger to build on, or a portal backend whose every
  figure is an integer with a receipt.
- **Venues, clearing and payments:** a market, a clearing house and a
  payment day, each in one record with its books.
- **Compliance and audit:** a record of what every agent was told.
- **Anyone wiring agents to tools:** a proxy that shows another vendor's
  MCP server [only while its tools are the ones a person
  approved](docs/RUNNING.md#other-vendors-servers).
- **People who research trading agents:** a gym where a score is money in a
  book.

## Current limits

One process writes the books. Copies on other machines can be made to
[agree before anyone is answered](docs/RUNNING.md#machines-that-must-agree),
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
- **Performance.** A faster configuration of an engine we raced, or a faster
  [laicai](.claude/skills/making-it-faster/SKILL.md). A judge decides whether
  the gain holds.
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
The full reading list, with what each one changed, is in the design document.

## License
Copyright 2026 Kartik ([zauberstern](https://github.com/zauberstern)).

Licensed under the [Apache License, Version 2.0](LICENSE). You may use,
modify and distribute laicai for any purpose, including commercially,
provided the [`NOTICE`](NOTICE) file is kept with what you distribute.
Documentation and artwork are licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). To cite
laicai, see [`CITATION.cff`](CITATION.cff).

<sub>Other names and marks are [their owners'](assets/logos/README.md).</sub>
