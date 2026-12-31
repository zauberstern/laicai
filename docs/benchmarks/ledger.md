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

![Every comparison, one dot each: 237 won, 6 level, 9 lost, all to SQLite at the first balance after a kill](../bench/race-real-all.svg)

The first 10 million payments, between 2.2 million accounts, in full batches
of 8,189:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | 2,197 balances back | A statement | On the disk |
|---|---:|---:|---:|---:|---:|---:|
| laicai | 1,991,942 | 7.3 ms | 64 ms | 4.8 s | 1.8 µs | 118 MB |
| laicai, history on disk | 1,431,687 | 18 ms | 1.0 ms | 282 ms | 7.3 µs | 637 MB |
| laicai, behind a socket | 1,333,327 | 19 ms | 2.6 ms | 285 ms | 10 µs | 638 MB |
| TigerBeetle | 292,351 | 52 ms | 24 s | 24 s | 965 µs | 15,461 MB |
| TigerBeetle, 4 clients | 285,851 | 213 ms | 28 s | 28 s | 970 µs | 15,567 MB |
| SQLite | 219,871 | 57 ms | 1.3 ms | 7.8 ms | no index | 322 MB |
| SQLite, indexed | 54,458 | 467 ms | 2.9 ms | 9.6 ms | 20 µs | 698 MB |
| PostgreSQL | 216,468 | 57 ms | 14 s | 15 s | no index | 3,862 MB |
| PostgreSQL, indexed | 112,296 | 108 ms | 29 s | 29 s | 65 µs | 6,297 MB |

"2,197 balances back" is until that many, from all over the book, are out. laicai
brings back every account for it, and SQLite reads those it is asked for.
It is a separate column because laicai answers for one account before it has
brought back the rest ([decision
0035](../decisions/0035-one-account-before-the-rest.md)), and the first
payment has to wait for that rest. Until then laicai behind a socket is 84
times as fast as TigerBeetle, and not the thousands of the next table.

How many times as fast **laicai behind a socket** is, with 95% intervals:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×4.6 (3.9 to 5.2) | ×2.8 (2.4 to 3.5) | ×9114 (8515 to 10266) | ×93 (81 to 99) |
| TigerBeetle, 4 clients | ×4.7 (4.1 to 5.2) | ×11 (9.7 to 14) | ×10564 (9533 to 11745) | ×93 (80 to 105) |
| SQLite | ×6.1 (5.3 to 6.8) | ×3.1 (2.6 to 3.7) | ×0.48 (0.45 to 0.54), **slower** | no index |
| SQLite, indexed | ×24 (21 to 28) | ×25 (14 to 37) | ×1.1 (1.1 to 1.3) | ×1.9 (1.7 to 2.0) |
| PostgreSQL | ×6.2 (5.4 to 6.9) | ×3.0 (2.5 to 3.8) | ×5539 (5101 to 6378) | no index |
| PostgreSQL, indexed | ×12 (10 to 13) | ×5.8 (4.5 to 7.0) | ×11116 (10093 to 12745) | ×6.2 (5.5 to 6.6) |

And **laicai with history on disk, in the client's process**, beside the one
engine that is there too:

| | Transfers a second | Slowest batch in a hundred | Killed, and one balance | A statement |
|---|---:|---:|---:|---:|
| SQLite | ×6.5 (5.9 to 7.0) | ×3.1 (2.7 to 3.6) | ×1.2 (1.1 to 1.4), tie | no index |
| SQLite, indexed | ×26 (23 to 28) | ×26 (15 to 37) | ×2.9 (2.5 to 3.2) | ×2.7 (2.2 to 2.9) |

Small batches, in transfers a second, against laicai behind a socket. These
are the first 200,000 payments, between 80,706 accounts, and the first 4,000,
between 3,003:

| | Batches of a hundred | One at a time |
|---|---:|---:|
| laicai | 1,148,353 | 19,117 |
| laicai, history on disk | 949,819 | 19,104 |
| laicai, behind a socket | 846,355 | 13,819 |
| TigerBeetle | 70,214 · ×12 (10 to 13) | 2,910 · ×4.8 (4.3 to 5.9) |
| TigerBeetle, 4 clients | 74,253 · ×11 (9.6 to 12) | 3,255 · ×4.2 (3.9 to 5.2) |
| SQLite | 267,921 · ×3.2 (2.7 to 3.7) | 12,352 · ×1.1 (1.0 to 1.4) |
| SQLite, indexed | 67,103 · ×13 (11 to 15) | 10,980 · ×1.3 (1.1 to 1.6) |
| PostgreSQL | 125,591 · ×6.7 (5.8 to 7.5) | 4,618 · ×3.0 (2.6 to 3.9) |
| PostgreSQL, indexed | 89,190 · ×9.5 (8.1 to 10) | 4,329 · ×3.2 (2.8 to 4.0) |

Medians of ten rounds after one thrown away, with the same tests as
[there](#four-ledgers-one-race). There are 252 comparisons in [`race-real.json`](../bench/race-real.json),
which holds laicai's three ways to run against six setups, and the p values
are corrected for all of them. **laicai is faster in 237, slower in 9 and
tied in 6**, and all fifteen of those are against SQLite. Against TigerBeetle
and PostgreSQL it is faster in every one of the 171. The
time until every account is back is held to the others separately, 54 more
comparisons: laicai is faster in 36, and SQLite in the other 18. After every
round all nine agreed on every balance, and on the statements, except that
TigerBeetle's four clients post in no fixed order, so its statements were not
compared then.

**Twice as many.** The first 20 million payments, between 3.7 million
accounts, seven rounds, measured before [decision
0032](../decisions/0032-where-laicai-still-lost.md) and not again since. The
indexed databases and the second TigerBeetle
were left out to keep it near an hour:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement | On the disk |
|---|---:|---:|---:|---:|---:|
| laicai | 1,722,830 | 8.3 ms | 12 s | 1.3 µs | 388 MB |
| laicai, history on disk | 1,568,130 | 15 ms | 830 ms | 27 µs | 1,757 MB |
| laicai, behind a socket | 1,416,203 | 16 ms | 831 ms | 30 µs | 1,779 MB |
| TigerBeetle | 280,607 | 53 ms | 3.2 s | 941 µs | 35,745 MB |
| SQLite | 186,381 | 64 ms | 3.9 ms | no index | 633 MB |
| PostgreSQL | 210,023 | 53 ms | 29 s | no index | 7,602 MB |

And against laicai behind a socket:

| | Transfers a second | Slowest batch in a hundred | Killed, and answering again | A statement |
|---|---:|---:|---:|---:|
| TigerBeetle | ×5.0 (4.7 to 5.6) | ×3.3 (3.2 to 3.7) | ×3.9 (3.7 to 4.0) | ×31 (29 to 35) |
| SQLite | ×7.6 (7.1 to 8.3) | ×4.0 (3.7 to 4.2) | ×0.0047 (0.0041 to 0.0052), **slower** | no index |
| PostgreSQL | ×6.7 (6.3 to 7.1) | ×3.3 (3.2 to 3.6) | ×35 (34 to 37) | no index |

The lead over TigerBeetle and SQLite in speed is larger than at half the
size; the one over PostgreSQL is about the same. Of the 39 comparisons in
[`race-real-20m.json`](../bench/race-real-20m.json) laicai is faster in 35 and
slower in 4: restart against SQLite, all three ways, and **restart against
TigerBeetle with everything in memory**, 12 s against 3.2. TigerBeetle came
back in 22 s at 10 million and in 3.2 s at 20. Probably that depends on how
much it had written since its last checkpoint; it was not looked into.
With history on disk laicai is back in 0.83 s.

**Where laicai loses.**

- *The first balance after a kill, to SQLite, behind a socket.* That is 5 of
  the 9. laicai takes 2.6 ms, and most of that is a server process
  starting. SQLite runs in the client's and answers in 0.9 to 1.4.
- *The same with everything in memory.* That is the other 4. Without
  `--history` there is no checkpoint, so the whole journal is looked
  through: 64 ms after 10 million payments, 2.0 ms after 200,000.
- *Single payments over the socket are close.* SQLite posts them without one,
  and laicai is ahead by 12% (2 to 40). Three of the six ties are the time one
  such payment takes.
- *Every account after a kill, to SQLite, always.* laicai needs 0.28 s with
  history on disk and 4.8 s without. SQLite reads the ones it is asked for
  in 8 ms. laicai has them all in memory from then on, and that is where its
  speed comes from. At 20 million, in memory, it loses this to TigerBeetle too.
- *Disk space, to SQLite without its index, with history on disk.* 640 MB
  against 322, and such an SQLite has no quick way to a statement. With the
  index it needs 698. With history in memory laicai needs 121.

**Read this with it.** The server behind that socket is a small one written
for the race (`scripts/race/src/served.rs`). It passes batches to the book
and answers. `laicai serve` also checks each caller's rights and signs and
logs every answer, and none of that is timed. The rest of what is said
about [the race on invented transfers](#four-ledgers-one-race) holds here too: one shared virtual machine whose syncs
stop at the virtual disk, no replication anywhere, and a book of accounts beside databases that can do
much else.

**What changed since the last runs.** The first of these tables had laicai
behind in 24 of the 252 comparisons and the second in 22: eighteen first
balances after a kill, and four over the socket. [Decision
0032](../decisions/0032-where-laicai-still-lost.md) and [decision
0035](../decisions/0035-one-account-before-the-rest.md) say what was done. The
server of the race now listens on a Unix socket, as PostgreSQL's always did,
which took a statement from 17 µs to 3 or 4. The run before this one had
laicai faster in 243. This one is of the build that becomes 0.2.0, on another
machine of the same size whose disk takes 83 µs for a small sync instead of
71: nearly every engine posts more slowly here, TigerBeetle by a fifth and
laicai behind its socket by an eighth. That is why engines are compared
within a run and never between two.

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
| A million accounts, full batches | 1,707,918 /s | 202,563 /s · ×8.43 (7.85 to 9.32) | 198,932 /s · ×8.59 (7.83 to 9.35) | 144,093 /s · ×11.8 (10.9 to 12.5) | 101,215 /s · ×16.9 (15.7 to 17.8) |
| the same, history on disk | 1,115,543 /s | ×5.51 (4.93 to 6.27) | ×5.61 (5 to 6.24) | ×7.74 (6.88 to 8.39) | ×11 (9.86 to 12) |
| Ten thousand accounts, full batches | 3,415,616 /s | 677,308 /s · ×5.04 (4.87 to 5.24) | 705,340 /s · ×4.84 (4.63 to 5.12) | 1,314,418 /s · ×2.6 (2.51 to 2.7) | 318,841 /s · ×10.7 (10.4 to 11.4) |
| the same, history on disk | 2,150,525 /s | ×3.18 (2.94 to 3.47) | ×3.05 (2.79 to 3.4) | ×1.64 (1.51 to 1.79) | ×6.74 (6.27 to 7.49) |
| Batches of a hundred | 1,289,312 /s | 132,483 /s · ×9.73 (8.97 to 10.5) | 149,016 /s · ×8.65 (7.94 to 9.28) | 294,287 /s · ×4.38 (3.93 to 4.73) | 105,853 /s · ×12.2 (11.2 to 12.9) |
| the same, history on disk | 1,169,682 /s | ×8.83 (8.36 to 9.71) | ×7.85 (7.43 to 8.4) | ×3.97 (3.67 to 4.27) | ×11.1 (10.5 to 11.8) |
| One transfer at a time | 19,361 /s | 3,574 /s · ×5.42 (5.15 to 5.73) | 3,606 /s · ×5.37 (5.14 to 5.66) | 13,100 /s · ×1.48 (1.42 to 1.54) | 5,493 /s · ×3.52 (3.33 to 3.91) |
| the same, history on disk | 19,987 /s | ×5.59 (5.36 to 5.92) | ×5.54 (5.36 to 5.84) | ×1.53 (1.47 to 1.59) | ×3.64 (3.47 to 4.03) |
| Slowest full batch in a hundred, a million accounts | 5.9 ms | 65 ms · ×10.9 (8.58 to 13) | 260 ms · ×43.8 (33.3 to 49.8) | 80 ms · ×13.4 (10.1 to 14.7) | 143 ms · ×24.1 (17.9 to 26.4) |
| the same, history on disk | 20 ms | ×3.29 (2.8 to 4.57) | ×13.2 (10.7 to 17.2) | ×4.05 (3.46 to 5.09) | ×7.27 (6.27 to 9.14) |
| Ten thousand accounts | 4.5 ms | 23 ms · ×5.08 (4.77 to 5.28) | 87 ms · ×19.4 (17.9 to 20.6) | 10 ms · ×2.28 (2.08 to 2.41) | 38 ms · ×8.47 (7.86 to 9.09) |
| the same, history on disk | 13 ms | ×1.78 (1.67 to 1.97) | ×6.78 (6.32 to 7.55) | ×0.8 (0.73 to 0.9), **slower** | ×2.96 (2.76 to 3.41) |
| Batches of a hundred | 192 µs | 12 ms · ×61.6 (39.4 to 69.4) | 16 ms · ×85.6 (54.7 to 96.5) | 864 µs · ×4.51 (2.85 to 5.17) | 1.7 ms · ×8.68 (5.37 to 9.84) |
| the same, history on disk | 240 µs | ×49.3 (44.4 to 65.7) | ×68.5 (61.8 to 91.4) | ×3.6 (3.23 to 4.81) | ×6.94 (6.23 to 9.25) |
| One at a time | 119 µs | 1.8 ms · ×15.1 (13.7 to 17) | 3.5 ms · ×29.4 (27 to 32.6) | 216 µs · ×1.82 (1.56 to 1.99) | 388 µs · ×3.27 (2.78 to 4.05) |
| the same, history on disk | 113 µs | ×15.9 (13.7 to 17.5) | ×30.9 (26.8 to 33.6) | ×1.92 (1.58 to 2.04) | ×3.44 (2.82 to 4.22) |
| Killed, and one balance, a million accounts | 6.7 ms | 14 s · ×2,146 (1,734 to 2,625) | 18 s · ×2,754 (2,308 to 3,236) | 5.4 ms · ×0.8 (0.7 to 0.96), **slower** | 6.3 s · ×943 (821 to 1,098) |
| the same, history on disk | 907 µs | ×15,877 (13,577 to 19,377) | ×20,376 (18,170 to 24,035) | ×5.95 (5.52 to 7.02) | ×6,975 (6,501 to 8,154) |
| Killed, and a thousand balances from all over | 1.3 s | 14 s · ×11.4 (9.64 to 13.3) | 19 s · ×14.6 (12.9 to 16) | 8.6 ms · ×0.0068 (0.0062 to 0.0076), **slower** | 6.4 s · ×5.04 (4.68 to 5.7) |
| the same, history on disk | 222 ms | ×64.9 (53.2 to 77.1) | ×83.3 (70 to 94.1) | ×0.039 (0.033 to 0.044), **slower** | ×28.8 (24.8 to 33.4) |
| On the disk after two million transfers | 19 MB, or 143 MB with history on disk | 3,486 MB | 3,560 MB | 84 MB | 1,189 MB |

Medians of ten rounds after one thrown away. A ratio is the other
engine's time over laicai's with its 95% interval, so above one means
laicai was faster. Each is an exact Mann-Whitney test of ten rounds
against ten. The run also had laicai behind a socket and the databases with
an index for statements, as [on real payments](#the-same-race-on-real-payments), so there are 336 such
comparisons in [`race.json`](../bench/race.json). The p values are corrected for
all of them (Holm), and "tie" means the corrected p is above 0.05. laicai is
faster in 319 and slower in 17, all of them to SQLite. It posts more transfers a second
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

- *The first balance after a kill, to SQLite, on small books.* That is 15 of
  the 17. With a million accounts and history on disk laicai is six times
  as fast. With ten thousand it takes 0.9 to 4.5 ms and SQLite 0.7 to 1.7.
- *All balances after a kill, to SQLite.* It reads only what it is asked
  for. laicai replays its history and takes 1.3 s, or with history on disk
  reads every account and takes 0.2 s. The second follows from keeping all
  accounts in memory, and tuning will not remove it.
- *Pauses on a hot book, with history on disk.* The slowest batch in a
  hundred takes 13 ms, or 12 behind a socket, against 10 ms for SQLite. Those
  are the other two. At full speed the threads
  that write history cannot keep up on four cores, and now and then a batch
  waits for them.
- *Disk space, with history on disk.* 143 MB against 84 for SQLite, which
  has no index for statements here. Without that history laicai needs 19 MB.
  Invented transfers are kind to it, because they pack well; real ones take
  more, as [the race on them](#the-same-race-on-real-payments) shows.

**What changed.** The table was made again with the build that becomes 0.2.0;
the one before it had the same 319 wins. Since [decision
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
70 to 95 µs, far less than on the laptop. The reason is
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
| Killed, and one balance | 9.6 ms | 79 ms | 1.1 ms | 0.9 ms |
| Slowest batch | 12 ms | 16 ms | 27 ms | 62 ms |
| Slowest batch in a hundred | 10 ms | 11 ms | 20 ms | 28 ms |
| Memory | 0.33 GB | 1.8 GB | 0.28 GB | 0.34 GB |
| Transfers a second | 1,264,000 | 1,253,000 | 888,000 | 772,000 |
| On the disk, journal included | 0.02 GB | 0.18 GB | 0.14 GB | 0.93 GB |

Medians of three rounds, on the machine of the race. With history on disk,
ten times the transfers cost 13% of the speed, a fifth more memory and
nothing at the first balance after a kill. Pauses do follow it: the slowest
batch is 2.3 times as long, because the merges get bigger and a client
posting as fast as it can has to wait for them. The price in disk space is
five times the journal alone, because each transfer is kept in the journal,
by identifier and under both of its accounts.

Since then [every batch waits a little](../decisions/0066-everybody-waits-a-little-for-history.md)
for a run that is late, and not one batch for all of it. With ten million
transfers the slowest batch went from 38 to 27 ms, and the speed from 995,000 to
959,000 a second. The table above was not run again.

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
| Posted transfers, in memory | 8,190 | 1.93 ms | 4.3 M /s |
| Reservations, in memory | 8,190 | 2.18 ms | 3.8 M /s |
| Posted transfers, in memory | 1 | 268 ns | 3.7 M /s |
| Posted transfers, flushed to disk | 1 | 2.34 ms | 427 /s |
| Posted transfers, flushed to disk | 100 | 2.99 ms | 33 K /s |
| Posted transfers, flushed to disk | 8,190 | 6.83 ms | 1.2 M /s |
| Restart: read, checksum and replay a journal | 1,000,000 | 465 ms | 2.2 M /s |

One thread on the laptop, ten thousand accounts, every transfer checked
against the balance rules. For laicai beside other ledgers, see [the
races](#the-same-race-on-real-payments).

In memory a transfer costs about a quarter of a microsecond whether it
arrives alone or with eight thousand others. Batching buys nothing
there. On disk it buys everything, because the flush costs the same
for one transfer as for a hundred.

## The log

![Proofs stay small as the log grows](../bench/proofs.svg)

| | size | time |
|---|---:|---:|
| Append (hash, tree, freshness) | 10,000 entries | 7.5 ms, 1.3 M entries/s |
| Sign a tree head | | 11 µs |
| Verify a tree head | | 31 µs |
| Build an inclusion proof | log of 1,000,000 | 1.2 µs |
| Check an inclusion proof | log of 1,000,000 | 4.0 µs |
| Check that a log only grew | log of 1,000,000 | 5.4 µs |
| Audit a whole archive, every signature | 185,465 answers, 118 MB | 1.8 s |
| Restart a server on that archive | the same | 1.9 s |

A thousand times more entries costs a proof a few more hashes. The audit
and the restart check every head's signature, on every core; on one
core the same audit takes about three times as long.
