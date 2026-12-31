# The market against other matching engines

Real orders through laicai's market and through eight other
engines, with every engine held to the same trades. The results and what
they do and do not show are in `docs/BENCHMARKS.md`.

## The orders

The Hugging Face dataset `gregyoung14/openmarket-btc-polymarket`
(Apache 2.0), at revision `74502466d1a7cef56395bfd8d0b465fbebc849cf`,
records Polymarket's bitcoin markets. Its table `polymarket_ticks_ms`
has, for each day, every change to the size waiting at a price. It does
not have the orders themselves, so they are rebuilt:

    python3 extract.py polymarket_ticks_ms_2026-03-09.parquet day.rows
    cargo run --release --bin flow -- day.rows day.ops

`extract.py` keeps the UP token of each market (DOWN is its mirror) and
writes prices in thousandths and sizes in hundredths. `flow` keeps a book
of its own and turns each change into orders. More size at a price is a
new order. Less size at the best price is a trade: an order from the
other side takes it. Less size behind the best price is cancels, newest
first. The second of these is a guess, and it guesses high: a cancel at
the best price looks the same in this data, so there are more trades here
than there were. Traders are invented too, a thousand who wait and a
hundred who take, because the data names nobody.

Nothing from the dataset is kept in this repository.

## The orders, from the record of trades

`TimeSeventeen/Polymarket-v1` on Hugging Face (CC BY-NC 4.0, for use that
is not commercial; arXiv 2606.04217), at revision
`d1e854bcba510064bd97aa758a825685d6eb7182`, has every fill of
Polymarket's first exchange with its maker and its taker. Its layer
`daily_aligned` is one file a day:

    python3 fills.py daily_aligned/2026_03_09.parquet day.ops

`fills.py` says at its head what it assumes. In short: every maker's
order is placed as it was filled, then the taker's one order takes them
all, so there is a trade for every row and nothing ever waits long or is
cancelled. The traders are the real wallets, as numbers.

The same file reads four more records of fills, told apart by their
columns, and for each of them the method is the one above:

- `TimeSeventeen/Polymarket-v2` (CC BY-NC 4.0, gated), at revision
  `726625334dbbb94410dda5bbae90195f8bee4659`: the same two layers for
  Polymarket's second exchange, from April 2026.
- `ieshuaganocry/polymarket-onchain-trades` (CC BY 4.0), at revision
  `fe905c1dc9b62a4ac9a7e22929940beb2114a2b1`: all of Polymarket's fills
  through October 2026, from another party's node.
- `Hydromancer/hyperliquid-reservoir` (CC BY 4.0), at revision
  `bd39d99988d8f8248898bb6bba36ea839bf63e36`: every fill on Hyperliquid's
  own perpetuals, nine more venues built on it, and its spot pairs, with
  the account on each side.
- `TrevorJS/kalshi-trades` (CC BY 4.0), at revision
  `5c622baffd0c8eeac8001ba05525803f544e4953`: every trade on Kalshi. It
  names nobody, so the traders are invented, and it is one set of files
  for all days, so the day is asked for: `fills.py DIR day.ops --day
  2025-12-25`.

`--most 10000000` keeps the first ten million asks of a day, cut between
two orders: a day of settled trades much longer than that does not fit
the memory of the machine these were raced on. A day with more than
65,535 instruments keeps its busiest 65,535. A taker's order that met
more than a thousand others goes in as two or more, to every engine,
because laicai's market stops one order at a thousand.

## The orders, as they were sent

One record has the orders themselves. "An Open Book: Level 4 Order Book
Data from the Hyperliquid Exchange" (Albers, Cucuringu, Howison and
Shestopaloff; Zenodo 10.5281/zenodo.18184441, CC BY 4.0) holds every
order Hyperliquid accepted for bitcoin, ether and solana in December
2025, every cancellation, and the wallet behind each:

    python3 orders.py DIR 20251201 day.rows
    cargo run --release --bin replay -- day.rows session.ops 5000000

`orders.py` merges the three contracts by time into rows, and `replay`
sends the rows through a book of its own and writes asks that every
engine can be given and must agree on. Both say at their heads what
they assume. In short: nothing is invented and nothing is guessed, but
the book starts empty where the exchange's did not, so the trades are
this replay's and not that day's. The orders, the cancellations and the
traders are that day's. A fifth argument passes over rows, so a day is
cut into sessions.

## The orders of a futures exchange

Four datasets on Hugging Face by ticksstart hold CME Globex market by order:
every order added, changed, cancelled and filled, for the S&P (`es`,
revision `b3340f386d78dd020bffefbfb78f0d18cba679d7`), micro Nasdaq (`mnq`,
`9d28081629b7ff367388b58aecc20a803aa034f6`), gold (`gc`,
`22e6545a2a1f2a5977f130b296bc4984921eef8a`) and micro gold (`mgc`,
`f7a93f5f1b40ae047921cf94b6b257d19246285d`). Their page says "Free for research
and learning. Do not resell or re-upload."

    python3 -I cme.py mnq.parquet mnq.rows
    cargo run --release --bin replay -- mnq.rows session.ops 5000000

The exchange names nobody, so traders are invented.

## Kalshi's order books, level by level

KalshiEye (CC BY-NC 4.0) has every change to the size waiting at each price, for seven
series on 25 October 2026. `kalshi_book.py` turns them into the rows that `flow`
reads, so what is said of `flow` above holds: orders are rebuilt, and a
size that shrinks at the best price is taken for a trade.

## Days nobody had raced

`hyperliquid-reservoir` at revision `07a48ec02af27c28c2927c880fed2dde40cf29c9`
has later days, and Hyperliquid's outcome markets as `hip4_fills`, a file a
month. There about one fill in a hundred has a price of zero, shares given
away. An order has a price, so `fills.py` leaves those out, and as
everywhere whatever is not one maker and one taker.

All 75 sessions at once, each held to the number of asks it was first raced with:

    python3 -I sessions.py DIR

## The race

    python3 run.py day.ops --out results.jsonl --rounds 8
    python3 report.py results.jsonl

`run.py` takes many days at once and races each in every round, and
`across.py` then asks whether one engine beats another day after day:

    python3 run.py days/*.ops --out wide.jsonl --rounds 5
    python3 across.py wide.jsonl

matchcore is a Rust crate like lobster and orderbook-rs. The other four are
fetched and built by `others/build.sh`, each at a fixed commit, with the few
lines that feed it the file beside it:

| | version | licence |
|---|---|---|
| [CppTrader](https://github.com/chronoxor/CppTrader) (C++) | `d9625c8` | MIT |
| [Liquibook](https://github.com/enewhuis/liquibook) (C++) | `c2bc8e6` | its own, open |
| [matchcore](https://crates.io/crates/matchcore) (Rust) | 0.4.1 | MIT or Apache 2.0 |
| [CoralME](https://github.com/coralblocks/CoralME) (Java) | `dd838b3` | Apache 2.0 |
| [orderbook](https://github.com/i25959341/orderbook) (Go) | `0d883ab` | MIT |

CppTrader and Liquibook are built twice, as their makers build them and with
`-march=native` and link-time optimisation. The faster of the two counts.
laicai is built as it is released, for any x86-64.

Looked at and left out: `brprojects/Limit-Order-Book` does not say which trades it
made, `philipperemy` has no licence, `openexch/match` is a cluster and not an
order book, and a few more are exercises that nobody keeps up.

`src/bin/race.rs` is the one client of the Rust engines: laicai's order
book alone, laicai's market with every trade settled in a book, `matchcore`, `lobster`
0.7.0 and `orderbook-rs` 0.16.1. `exchange-core/Race.java` is the same
for `exchange-core` 0.5.3, which needs Java 11, and `exchange-core-0.6/Race.java`
for 0.6.0 of December 2026, which needs Java 25 and has a second pipeline,
"revelator", that its makers call experimental. Each engine folds its
trades into a digest (`src/lib.rs`), and `run.py` stops if two digests
differ. A trader is given money in each instrument they come to before
the clock starts. `--writers 4` gives each of four threads its share of the
instruments, for the engines whose instruments share nothing.
`laicai-floor` is laicai's settled market with no instrument tied to a
thread: `--round N` orders are taken at a time, 65,536 if it is not said,
and the longest pile goes to the first free thread.

## Two versions of laicai

    python3 ../faster.py compare day.ops main my-branch

races two commits and says how much faster the second is. `../faster.py`
also judges patches one by one, and `src/bin/same.rs` is how it knows that
a patch still says what the code said before
([0042](../../docs/decisions/0042-hot-code-is-rewritten-by-search.md)).

## The public benchmark

`challenge/` puts laicai's order book behind the C interface of
[flash1-dev/matching-engine-benchmark](https://github.com/flash1-dev/matching-engine-benchmark)
(MIT), used at `424e4e5649652febb5b0c4c80859d74c4654131e`. In its folder, here called `BENCH`, build
the benchmark, the two engines it checks answers with, and the three that were raced.
CppTrader also wants the headers of fmt 11.1.4 and `-DFMT_HEADER_ONLY` in its
`build.sh`:

```sh
make && scripts/build_baselines.sh liquibook quantcup
for engine in lcv3 llc993 cpptrader; do additional_references/${engine}_adapter/build.sh; done
```

Then, from here:

```sh
RUSTFLAGS="-C target-cpu=native" cargo build --release --manifest-path challenge/Cargo.toml
SO=$PWD/challenge/target/release/liblaicai_challenge.so
(cd BENCH && ./harness --engine $SO --scenario normal --mode audit)   # are the answers right?
python3 challenge/run.py BENCH out.jsonl $SO BENCH/{lcv3,llc993,cpptrader}_adapter.so   # needs two quiet cores
python3 challenge/run.py BENCH out.jsonl --report
```

An engine may bring its own queue for the answers. `challenge/queue` is one that
goes under any of them, so that all are raced over the same:

```sh
RUSTFLAGS="-C target-cpu=native" cargo build --release --manifest-path challenge/queue/Cargo.toml
python3 challenge/run.py BENCH out.jsonl $SO BENCH/{lcv3,llc993,cpptrader}_adapter.so --queue challenge/queue/target/release/liblaicai_challenge_queue.so
```

`quantcup` was not valid on our machine and Liquibook takes minutes for one
scenario; neither was raced.
