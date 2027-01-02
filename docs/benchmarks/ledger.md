# The ledger, raced and timed

Ten million real payments, beside TigerBeetle, PostgreSQL and SQLite.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## The same race on real payments

Invented transfers spread themselves evenly. Real ones do not. So the race
was run again on USDT and USDC payments from Ethereum, which AWS publishes
in its public blockchain data. `scripts/race/stablecoins.py` fetches 60
days of them, from 1 June 2025: 30.3 million transfers between 5.1 million
accounts. The busiest thousand accounts have half of all movements, and
one account in six moved once. Only totals are kept here, no address and no
transfer.

Three things were made harder for laicai than in [the race on invented
transfers](#four-ledgers-one-race).

- **It also runs behind a socket**, in a process of its own like
  TigerBeetle and PostgreSQL, with history on disk.
- **SQLite and PostgreSQL also run with an index for statements**, by
  account and time, which laicai and TigerBeetle always keep. Without it
  they do less work for each transfer.
- **Each engine is asked for statements** after its restart: the ten latest
  movements of each of a thousand accounts.

![Real payments a second, each batch on the disk](../bench/race-real-post.svg)

All 252 comparisons at once, from every workload and every way laicai runs.
Opened by itself, [the picture](../bench/race-real-all.svg) says what each dot
is. `scripts/race/pictures.py` draws it from
[`bench/race-real.json`](../bench/race-real.json).

![Every comparison, one dot each: 241 won, 3 level, 8 lost, all to SQLite at the first balance after a kill](../bench/race-real-all.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | 2,197 balances back | A statement | On the disk |
|---|---:|---:|---:|---:|---:|---:|
| laicai | 2,413,702 | 7.5 ms | 77 ms | 4.1 s | 2.2 µs | 118 MB |
| laicai, history on disk | 1,110,338 | 21 ms | 1.3 ms | 356 ms | 9.8 µs | 636 MB |
| laicai, behind a socket | 1,059,164 | 21 ms | 3.4 ms | 352 ms | 14 µs | 638 MB |
| TigerBeetle | 218,811 | 73 ms | 30 s | 30 s | 1.2 ms | 15,468 MB |
| TigerBeetle, 4 clients | 222,874 | 264 ms | 32 s | 32 s | 1.3 ms | 15,564 MB |
| SQLite | 168,023 | 76 ms | 1.7 ms | 10 ms | no index | 322 MB |
| SQLite, indexed | 43,732 | 663 ms | 4.1 ms | 13 ms | 23 µs | 698 MB |
| PostgreSQL | 177,734 | 78 ms | 17 s | 17 s | no index | 3,862 MB |
| PostgreSQL, indexed | 86,054 | 154 ms | 33 s | 34 s | 80 µs | 6,297 MB |

"2,197 balances back" is until that many, from all over the book, are out. laicai
brings back every account for it, and SQLite reads those it is asked for.
It is a separate column because laicai answers for one account before it has
brought back the rest ([decision
0035](../decisions/0035-one-account-before-the-rest.md)), and the first
payment has to wait for that rest. Until then laicai behind a socket is 85
times as fast as TigerBeetle, and not the thousands of the next table.

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.8 (4.5 to 5.1) | ×3.5 (3.3 to 3.8) | ×8854 (8121 to 9855) | ×89 (83 to 108) |
| TigerBeetle, 4 clients | ×4.8 (4.5 to 5.0) | ×13 (12 to 14) | ×9552 (8529 to 10481) | ×94 (87 to 113) |
| SQLite | ×6.3 (6.0 to 6.7) | ×3.7 (3.5 to 3.9) | ×0.51 (0.46 to 0.60), **slower** | no index |
| SQLite, indexed | ×24 (23 to 26) | ×32 (25 to 47) | ×1.2 (1.1 to 1.3) | ×1.7 (1.6 to 2.2) |
| PostgreSQL | ×6.0 (5.7 to 6.3) | ×3.8 (3.6 to 4.0) | ×5068 (4565 to 5808) | no index |
| PostgreSQL, indexed | ×12 (11 to 13) | ×7.4 (6.7 to 7.9) | ×9957 (9022 to 11038) | ×5.8 (5.4 to 7.0) |

And **laicai with history on disk, in the client's process**, beside the one
engine that is there too:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| SQLite | ×6.6 (6.2 to 7.0) | ×3.7 (3.4 to 3.8) | ×1.3 (1.2 to 1.5) | no index |
| SQLite, indexed | ×25 (24 to 27) | ×32 (24 to 47) | ×3.1 (2.7 to 3.2) | ×2.4 (2.1 to 2.9) |

Small batches, in transfers a second, against laicai behind a socket. These
are the first 200,000 payments, between 80,706 accounts, and the first 4,000,
between 3,003:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,017,840 | 17,873 |
| laicai, history on disk | 767,153 | 16,481 |
| laicai, behind a socket | 690,475 | 15,842 |
| TigerBeetle | 49,635 · ×14 (12 to 15) | 2,364 · ×6.7 (5.8 to 7.4) |
| TigerBeetle, 4 clients | 54,776 · ×13 (11 to 14) | 2,613 · ×6.1 (5.3 to 6.7) |
| SQLite | 179,557 · ×3.9 (3.4 to 4.2) | 10,086 · ×1.6 (1.3 to 1.7) |
| SQLite, indexed | 49,252 · ×14 (13 to 15) | 8,970 · ×1.8 (1.5 to 2.0) |
| PostgreSQL | 99,917 · ×6.9 (6.4 to 7.8) | 3,406 · ×4.7 (4.0 to 5.4) |
| PostgreSQL, indexed | 65,118 · ×11 (9.7 to 11) | 3,275 · ×4.8 (4.1 to 5.4) |

Medians of ten rounds after one thrown away, with the same tests as
[there](#four-ledgers-one-race). There are 252 comparisons in [`race-real.json`](../bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. **laicai is faster in 241, slower in 8 and
tied in 3**, and all eleven of those are against SQLite. Against TigerBeetle
and PostgreSQL it is faster in every one of the 171. The
time until every account is back is held to the others separately, 54 more
comparisons: laicai is faster in 36, and SQLite in the other 18. After every
round all nine agreed on every balance, and on the statements, except that
TigerBeetle's four clients post in no fixed order, so its statements were not
compared then.

**Twice as many.** The first 20 million payments, between 3.7 million
accounts, seven rounds, on `cbefb57`. The indexed databases and the second TigerBeetle
were left out to keep it near an hour:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | Killed, and 2,197 balances back | A statement | On the disk |
|---|---:|---:|---:|---:|---:|---:|
| laicai | 2,852,527 | 4.3 ms | 112 ms | 6.7 s | 2.1 µs | 238 MB |
| laicai, history on disk | 1,580,559 | 16 ms | 1.6 ms | 535 ms | 8.0 µs | 1,151 MB |
| laicai, behind a socket | 1,367,488 | 17 ms | 3.0 ms | 555 ms | 11 µs | 1,171 MB |
| TigerBeetle | 208,558 | 118 ms | 3.9 s | 4.0 s | 1.1 ms | 35,745 MB |
| SQLite | 182,656 | 84 ms | 2.3 ms | 14 ms | no index | 633 MB |
| PostgreSQL | 203,876 | 61 ms | 30 s | 31 s | no index | 7,602 MB |

And against laicai behind a socket:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×6.6 (5.9 to 7.0) | ×6.9 (4.7 to 7.2) | ×1295 (1228 to 1465) | ×102 (98 to 134) |
| SQLite | ×7.5 (7.0 to 8.2) | ×4.8 (3.1 to 5.4) | ×0.77 (0.72 to 0.90), **slower** | no index |
| PostgreSQL | ×6.7 (6.3 to 7.0) | ×3.6 (2.4 to 3.7) | ×9991 (9193 to 10979) | no index |

The lead in speed is larger than at half the size. Of the 39 comparisons in
[`race-real-20m.json`](../bench/race-real-20m.json) laicai is faster in 37 and
slower in 2: the first balance against SQLite, behind a socket and with everything in
memory. Until every account is back it also loses to TigerBeetle with everything in
memory, 6.7 s against 4.0.

**The wait after a kill depends on when the kill comes.** TigerBeetle was back
in 30 s at 10 million payments and in 4 s at 20. It takes a checkpoint every 960
requests, and after a kill it does every request since the last one again before it
answers anyone. The race at 10 million stopped 539 requests after a checkpoint. The one
at 20 million stopped on the very request that sets one off. So neither figure
says how TigerBeetle grows with its books. The same payments again, on a machine like the
race's, killed at four moments, once each:

| TigerBeetle killed after | Requests since its checkpoint | One balance |
|---|---:|---:|
| 5.4 million payments | 940 | 27 s |
| 5.9 million | 41 | 4.2 s |
| 7.9 million | 291 | 25 s |
| 9.9 million | 539 | 29 s |

Part of that is its client, which waits longer and longer between attempts. In three
more restarts at the last of these the server was ready after 25 to 27 s, and the
race's client had its answer after 27 to 31. Several copies would not
make anyone wait for this, because another one takes over.

PostgreSQL's 17 s depends on it too, and on our settings. The race asks for a checkpoint
once the accounts are open, and `max_wal_size=16GB` lets it put off the next one until after
the last payment, so it does all ten million again. This time that took 15.9 s. Killed
once more right after the checkpoint that ends its recovery, it was back in 0.15 s.

laicai behind a socket, killed at eight moments between 4 and 10 million payments and
started three times after each, had one balance after 2.7 to 4.9 ms, and 2,197 after 0.24 to 0.44 s.

**Where laicai loses.**

- *The first balance after a kill, to SQLite, behind a socket.* That is 5 of
  the 8. laicai takes 2.9 to 3.4 ms, and most of that is a server process
  starting. SQLite runs in the client's and answers in 1.0 to 2.0.
- *The same with everything in memory.* That is the other 3. Without
  `--history` there is no checkpoint, so the whole journal is looked
  through: 77 ms after 10 million payments, 2.5 ms after 200,000. The three
  ties are first balances as well.
- *Every account after a kill, to SQLite, always.* laicai needs 0.36 s with
  history on disk and 4.1 s without. SQLite reads the ones it is asked for
  in 10 ms. laicai has them all in memory from then on, and that is where its
  speed comes from. At 20 million, in memory, it loses this to TigerBeetle too.
- *Disk space, to SQLite without its index, with history on disk.* 640 MB
  against 322, and such an SQLite has no quick way to a statement. With the
  index it needs 698. With history in memory laicai needs 118.

**Read this with it.** The server behind that socket is a small one written
for the race (`scripts/race/src/served.rs`). It passes batches to the book
and answers. `laicai serve` also checks each caller's rights and signs and
logs every answer, and none of that is timed. The rest of what is said
about [the race on invented transfers](#four-ledgers-one-race) holds here too: one shared virtual machine whose syncs
stop at the virtual disk, no replication anywhere, and a book of accounts beside databases that can do
much else.

**What changed since the last runs.** These tables are of 31 December 2026, of
`e6b6dff`, on a machine whose disk takes 100 µs for a small sync. The run before, on
0.2.0, had 83 µs, and laicai ahead in 237 comparisons. Everybody whose accounts are on the disk posts more slowly here,
TigerBeetle by a quarter and laicai with history on disk by a fifth. That is why engines are
compared within a run and never between two. Part of laicai's fifth is its own
doing: since [decision 0066](../decisions/0066-everybody-waits-a-little-for-history.md)
it takes 3 to 4% longer, so that no single batch waits for all the history. Single payments over the socket
were nearly level with SQLite's and are now 1.6 times as fast.

The first of these tables had laicai behind in 24 of the 252 comparisons. [Decision
0032](../decisions/0032-where-laicai-still-lost.md) and [decision
0035](../decisions/0035-one-account-before-the-rest.md) say what was done. The
server of the race listens on a Unix socket, as PostgreSQL's always did.

For decision 0032 the two builds of laicai were also raced against each other,
taking turns, with history on disk and these 10 million payments:

| | Before | After |
|---|---:|---:|
| Transfers a second, 7 rounds | 1,693,000 | 1,628,000 |
| Slowest batch in a hundred, 7 rounds | 13.5 ms | 14.9 ms |
| Killed, and answering again, 5 rounds with the build of the race | 367 ms | 237 ms |
| A statement, in the same 5 rounds | 20 µs | 6.4 µs |

So the new one loads 4% slower. That is the price of packing the journal and
the history more tightly and of writing down each movement's predecessor. It
was 7% in the build that ran the race above; packing a batch has become
quicker since. With history in memory nothing was lost: 1,883,000 before and
1,941,000 after, in three rounds.

## Four ledgers, one race

The book copies [TigerBeetle](https://docs.tigerbeetle.com)'s data model,
so TigerBeetle is the opponent that matters. `scripts/race/run.py` races
the two of them, SQLite and PostgreSQL on the same transfers, and
`scripts/race/report.py` rewrites [`bench/race.json`](../bench/race.json)
and the two charts here. laicai runs with settled history in memory and with
it on disk (`serve --history`).

**This replaces an unfair comparison.** An earlier version of this page
said laicai posted transfers 2.8 times as fast as PostgreSQL and 7.9
times as fast as SQLite. The two databases were driven from Python and
laicai from Rust, and TigerBeetle was not there. Those figures are
withdrawn. Every engine is now driven by one Rust program through its
native client.

![Transfers a second, each batch on the disk](../bench/race-post.svg)

| | laicai | TigerBeetle | TigerBeetle, 4 clients | SQLite | PostgreSQL |
|---|---:|---:|---:|---:|---:|
| A million accounts, full batches | 1,360,488 /s | 144,474 /s · ×9.42 (9.04 to 10.7) | 138,490 /s · ×9.82 (9.42 to 10.7) | 110,928 /s · ×12.3 (11.6 to 12.9) | 79,626 /s · ×17.1 (16.1 to 18.1) |
| the same, history on disk | 808,794 /s | ×5.6 (5.37 to 6.34) | ×5.84 (5.63 to 6.4) | ×7.29 (6.93 to 7.64) | ×10.2 (9.59 to 10.8) |
| Ten thousand accounts, full batches | 3,528,547 /s | 430,010 /s · ×8.21 (7.35 to 9.4) | 498,182 /s · ×7.08 (6.43 to 8.14) | 1,018,776 /s · ×3.46 (3.07 to 3.99) | 245,622 /s · ×14.4 (13 to 16.8) |
| the same, history on disk | 1,399,157 /s | ×3.25 (2.98 to 3.35) | ×2.81 (2.6 to 2.91) | ×1.37 (1.26 to 1.44) | ×5.7 (5.28 to 6.06) |
| Batches of a hundred | 997,808 /s | 88,263 /s · ×11.3 (10.4 to 13.9) | 100,200 /s · ×9.96 (8.51 to 12.1) | 211,760 /s · ×4.71 (4.05 to 5.91) | 84,783 /s · ×11.8 (10.1 to 14.3) |
| the same, history on disk | 869,763 /s | ×9.85 (9.1 to 11.4) | ×8.68 (7.68 to 9.81) | ×4.11 (3.58 to 4.82) | ×10.3 (9.03 to 11.7) |
| One transfer at a time | 17,305 /s | 2,283 /s · ×7.58 (6.45 to 8.22) | 2,739 /s · ×6.32 (5.42 to 6.97) | 10,280 /s · ×1.68 (1.43 to 1.89) | 3,218 /s · ×5.38 (4.49 to 5.72) |
| the same, history on disk | 16,481 /s | ×7.22 (6.34 to 7.87) | ×6.02 (5.33 to 6.71) | ×1.6 (1.41 to 1.81) | ×5.12 (4.38 to 5.49) |
| Slowest full batch in a hundred, a million accounts | 10 ms | 93 ms · ×9.09 (6.15 to 10.9) | 346 ms · ×34 (23.1 to 40.6) | 108 ms · ×10.6 (6.98 to 12.3) | 177 ms · ×17.4 (11.6 to 22.6) |
| the same, history on disk | 22 ms | ×4.2 (3.89 to 4.64) | ×15.7 (14.5 to 16.8) | ×4.9 (4.26 to 5.33) | ×8.04 (7.12 to 10.2) |
| Ten thousand accounts | 5.1 ms | 37 ms · ×7.14 (6.12 to 8.49) | 121 ms · ×23.7 (21.8 to 28.6) | 14 ms · ×2.72 (2.56 to 3.25) | 57 ms · ×11.1 (10.5 to 13.2) |
| the same, history on disk | 16 ms | ×2.35 (1.88 to 2.62) | ×7.8 (6.47 to 8.88) | ×0.89 (0.75 to 0.99), **slower** | ×3.64 (3.06 to 3.98) |
| Batches of a hundred | 350 µs | 16 ms · ×44.3 (38.5 to 65.8) | 24 ms · ×68.7 (57.6 to 101) | 1.4 ms · ×3.96 (3.18 to 7.85) | 2.6 ms · ×7.38 (6.19 to 11.2) |
| the same, history on disk | 397 µs | ×39.1 (17.9 to 43.4) | ×60.6 (27.7 to 64) | ×3.49 (1.58 to 5.32) | ×6.51 (2.96 to 7.41) |
| One at a time | 195 µs | 2.6 ms · ×13.1 (9.71 to 16) | 4.7 ms · ×24.1 (17.5 to 30) | 448 µs · ×2.29 (1.62 to 2.71) | 926 µs · ×4.74 (3.12 to 5.57) |
| the same, history on disk | 227 µs | ×11.2 (9.41 to 13.7) | ×20.7 (16.7 to 26.1) | ×1.97 (1.49 to 2.31) | ×4.07 (2.82 to 4.73) |
| Killed, and one balance, a million accounts | 8.3 ms | 21 s · ×2,550 (2,215 to 2,897) | 20 s · ×2,418 (2,108 to 2,720) | 6.6 ms · ×0.79 (0.69 to 0.86), **slower** | 8.0 s · ×958 (853 to 978) |
| the same, history on disk | 1.2 ms | ×17,545 (15,147 to 20,114) | ×16,632 (14,469 to 19,080) | ×5.44 (4.72 to 6.11) | ×6,591 (5,751 to 7,052) |
| Killed, and a thousand balances from all over | 1.5 s | 21 s · ×14.2 (12.8 to 16.4) | 20 s · ×13.4 (12.2 to 15.5) | 11 ms · ×0.0071 (0.0065 to 0.0081), **slower** | 8.0 s · ×5.36 (4.99 to 5.87) |
| the same, history on disk | 320 ms | ×66.2 (61 to 75.5) | ×62.7 (58 to 71.1) | ×0.033 (0.031 to 0.037), **slower** | ×25.1 (23.9 to 26.6) |
| On the disk after two million transfers | 19 MB, or 143 MB with history on disk | 3,487 MB | 3,543 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. The run also had laicai behind a socket and the databases with
an index for statements, as [on real payments](#the-same-race-on-real-payments), so there are 336 such
comparisons in [`race.json`](../bench/race.json). The p values are corrected for
all of them (Holm), and "tie" means the corrected p is above 0.05. laicai is
faster in 318, slower in 17 and tied in one, all of them against SQLite. It posts more transfers a second
than every other engine on every workload, all three ways; the weakest of
those 72 results has a corrected p of 0.0036. Batch times with four clients
include waiting behind the other three.

**Read this before the ratios.** They do not say laicai is a better
database than TigerBeetle, because the two are not doing the same work.

- laicai is a library in the client's own process. This is its book and
  journal. A laicai server also signs, logs and syncs a record of every
  answer, which is not measured here. TigerBeetle and PostgreSQL are
  servers, so each batch crosses a socket.
- TigerBeetle writes a replicated log and then its storage, with indexes,
  on pages it can evict. Run as one replica, it pays for that design and
  gets none of the replication. laicai writes one journal and keeps
  everything else in memory, or its accounts and the latest history if the
  rest is on disk.
- The SQLite and PostgreSQL ledgers do less per transfer. They write each
  account once per batch, with its changes added up, keep 64-bit amounts
  and check no limits. laicai and TigerBeetle check every transfer in
  turn. That is why SQLite does so well on a book of few accounts.
- TigerBeetle is built for servers with fast disks and more cores than
  this machine's four, which it shares here with the client.

**Where laicai loses.**

- *The first balance after a kill, to SQLite.* That is 15 of
  the 17. One is the book with a million accounts all in memory, 8.3 ms
  against 6.6; with its history on disk laicai is five times
  as fast. The others are small books. With ten thousand it takes 1.1 to 8.3 ms, or 36 in
  memory after a million transfers, and SQLite 0.9 to 2.3, or up to 8.1 with its index.
- *All balances after a kill, to SQLite.* It reads only what it is asked
  for. laicai replays its history and takes 1.5 s, or with history on disk
  reads every account and takes 0.3 s. The second follows from keeping all
  accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 16 ms, with a socket or without, against 14 ms for SQLite. Those
  are the other two. At full speed the threads
  that write history cannot keep up on four cores, and now and then a batch
  waits for them.
- *Disk space, with history on disk.* 143 MB against 84 for SQLite, which
  has no index for statements here. Without that history laicai needs 19 MB.
  Invented transfers are kind to it, because they pack well; real ones take
  more, as [the race on them](#the-same-race-on-real-payments) shows.

**What changed.** The table was made again on 31 December 2026 with `e6b6dff`;
the one before it, of 0.2.0, had 319 wins. Since [decision
0035](../decisions/0035-one-account-before-the-rest.md) laicai answers for one
account before it has all of them back. Before that the first balance took
1.4 s, or 196 ms with history on disk. A day earlier the same race had laicai's history on disk at 917,000 transfers a second between a
million accounts, 431 ms to restart and 1,403 MB.

A run before that had laicai level with SQLite
on hot accounts and single transfers, and slower than three of the four on
pauses. [Decision 0030](../decisions/0030-five-upgrades-chosen-by-measurement.md)
says what was done about it and what each part was predicted to do. The old
build against the new, alternating, six rounds each:

| | In memory, before | after | On disk, before | after |
|---|---:|---:|---:|---:|
| A million accounts, full batches | 533,000 /s | 1,494,000 /s | 465,000 /s | 896,000 /s |
| Ten thousand accounts, full batches | 1,371,000 /s | 2,461,000 /s | 843,000 /s | 1,314,000 /s |
| Batches of a hundred | 535,000 /s | 1,056,000 /s | 411,000 /s | 796,000 /s |
| One transfer at a time | 13,600 /s | 26,800 /s | 13,300 /s | 23,500 /s |
| Slowest full batch in a hundred, a million accounts | 59 ms | 6.3 ms | 33 ms | 21 ms |
| The same, ten thousand accounts | 50 ms | 4.1 ms | 27 ms | 19 ms |
| Slowest batch of a hundred transfers | 3.1 ms | 6.2 ms | 3.3 ms | 8.5 ms |
| Killed, and answering again, a million accounts | 3.9 s | 1.6 s | 0.81 s | 0.45 s |

All of these differences have p = 0.002, the least that six rounds against
six can give. One got worse: when the zeroed space in the journal ran out,
one small batch paid for four more megabytes of it. It is one megabyte now.

![From killed to answering again](../bench/race-restart.svg)

**Kept fair.** One batch in flight per client. Nothing is acknowledged
before it is on the disk: `fdatasync` for laicai, SQLite
(`synchronous=full`, write-ahead log) and PostgreSQL
(`synchronous_commit=on`), direct I/O for TigerBeetle. Each database
stores a transfer as a row that can be found by its identifier, updates
two balances and refuses unknown accounts. PostgreSQL gets one stored
procedure call per batch and four gigabytes of shared buffers;
TigerBeetle gets a four-gigabyte cache and a second entry with four
clients, because it can work on several requests at once. Rounds are
interleaved and each starts with a different engine. After every round
the engine is killed with SIGKILL and started again, and every
account's balance is held to the other engines'. They agreed every time.

**Not claimed.** The machine was a shared virtual one: four Intel Xeon
cores, 15 GiB, Linux 6.18, ext4. One small `fdatasync` there takes
70 to 100 µs, far less than on the laptop. The reason is
that the machine mounts its disk with `nobarrier`: a sync hands the data to
the virtual disk and does not ask it to empty its own cache. That is the
same for every engine, and it flatters them all. "On the disk" in both races
means as far as that. Where a sync goes all the way, it takes a larger share
and single transfers draw together. SIGKILL
tests a crash of the program and not a power cut. The transfers are
invented, from a fixed seed. Versions:
TigerBeetle 0.18.2, SQLite 3.55.0, PostgreSQL 16.16.

## Ten times the history

`scripts/race/growth.py` posts two million transfers between a million
accounts and then twenty million, once with everything in memory and once
with settled history on disk ([decision
0017](../decisions/0017-settled-history-lives-on-disk.md)). It rewrites
[`bench/growth.json`](../bench/growth.json).

| | In memory, 2 M | 20 M | On disk, 2 M | 20 M |
|---|---:|---:|---:|---:|
| Killed, and one balance | 9.2 ms | 72 ms | 1.2 ms | 1.0 ms |
| Slowest batch | 11 ms | 16 ms | 28 ms | 53 ms |
| Slowest batch in a hundred | 9.5 ms | 8.1 ms | 19 ms | 25 ms |
| Memory | 0.32 GB | 1.8 GB | 0.28 GB | 0.33 GB |
| Transfers a second | 1,427,000 | 1,441,000 | 850,000 | 752,000 |
| On the disk, journal included | 0.02 GB | 0.18 GB | 0.14 GB | 0.93 GB |

Medians of three rounds, on the machine of the race. With history on disk,
ten times the transfers cost 12% of the speed, a sixth more memory and
nothing at the first balance after a kill. Pauses do follow it: the slowest
batch is 1.9 times as long, because the merges get bigger and a client
posting as fast as it can has to wait for them. The price in disk space is
five times the journal alone, because each transfer is kept in the journal,
by identifier and under both of its accounts.

[Every batch waits a little](../decisions/0066-everybody-waits-a-little-for-history.md)
now for a run that is late, and not one batch for all of it. Before that the
slowest batch with twenty million was 62 ms, 2.3 times that with two.

The first time this was measured, before rows were [packed by
column](../decisions/0031-rows-are-packed-by-column.md) and a balance was
[found before the rest](../decisions/0035-one-account-before-the-rest.md),
ten times the history on disk cost 30% of the speed, took 9.7 GB and was
back after half a second.

**This is the book alone, and so is every restart figure above.** A server
waits for every account and also audits its signed log at a restart. It used
to check every signature in it, which took about 16 s for 1.18 million entries. Now the log records its
own digest as it grows, and a restart that finds the file unchanged up to
there checks only what follows. For a log of 200,000 answers, on the
four-core machine of the race, that took 0.12 to 0.17 s where the full audit
took 4.2 to 5.4. A file that differs by one byte gets the full audit.

## The ledger

![Transfers per second, by batch size](../bench/ledger.svg)

| | batch | time | rate |
|---|---:|---:|---:|
| Posted transfers, in memory | 8,190 | 0.74 ms | 11 M /s |
| Reservations, in memory | 8,190 | 0.79 ms | 10 M /s |
| Posted transfers, in memory | 1 | 1.3 µs | 0.75 M /s |
| Posted transfers, flushed to disk | 1 | 59 µs | 17 K /s |
| Posted transfers, flushed to disk | 100 | 91 µs | 1.1 M /s |
| Posted transfers, flushed to disk | 8,190 | 1.8 ms | 4.6 M /s |
| Restart: read, checksum and replay a journal | 1,000,000 | 184 ms | 5.4 M /s |

Ten thousand accounts on four shared cores in the cloud, `e6b6dff`, every transfer checked
against the balance rules. A large batch is worked on by several of them. The disk there takes a
sync in 0.1 ms or less; on a laptop's that took 2.3 ms, single transfers came to 427 a second. For laicai beside other ledgers, see [the
races](#the-same-race-on-real-payments).

A batch helps twice. In memory a transfer among eight thousand costs a fifteenth of what
it costs alone, and on disk the flush costs the same for one as for a hundred.

## The log

![Proofs stay small as the log grows](../bench/proofs.svg)

| | size | time |
|---|---:|---:|
| Append, and sign once for all | 10,000 entries | 6.2 ms, 1.6 M entries/s |
| Append 256 entries and sign, a million questions before them | | 1.6 ms |
| Sign a tree head | | 14 µs |
| Verify a tree head | | 36 µs |
| Build an inclusion proof | log of 1,000,000 | 1.0 µs |
| Check an inclusion proof | log of 1,000,000 | 2.7 µs |
| Check that a log only grew | log of 1,000,000 | 3.7 µs |
| Audit a whole archive, every signature | 185,465 answers, 118 MB | 1.8 s |
| Restart a server on that archive | the same | 1.9 s |

A thousand times more entries costs a proof a few more hashes. The audit
and the restart check every head's signature, on every core; on one
core the same audit takes about three times as long.
