# The market against other matching engines

One day of real orders through laicai's market and through three other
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

## The race

    python3 run.py day.ops --out results.jsonl --rounds 8
    python3 report.py results.jsonl

`run.py` takes many days at once and races each in every round, and
`across.py` then asks whether one engine beats another day after day:

    python3 run.py days/*.ops --out wide.jsonl --rounds 5
    python3 across.py wide.jsonl

`src/bin/race.rs` is the one client of the Rust engines: laicai's order
book alone, laicai's market with every trade settled in a book, `lobster`
0.7.0 and `orderbook-rs` 0.16.1. `exchange-core/Race.java` is the same
for `exchange-core` 0.5.3, which needs Java 11. Each engine folds its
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
