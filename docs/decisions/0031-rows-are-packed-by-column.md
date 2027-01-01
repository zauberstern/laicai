# 0031: Rows are packed by column

Status: accepted (2026-12-23), and built. How rows are packed, and how a
statement finds them, has changed since: [0032](0032-where-laicai-still-lost.md).

After [0030](0030-five-upgrades-chosen-by-measurement.md) laicai led the
race on throughput with invented transfers, and lost on three things: the
space it takes, its pauses with history on disk, and restart. Then the race
got real transfers: every USDT and USDC payment on Ethereum over 60 days,
30.3 million between 5.1 million accounts
(`scripts/race/stablecoins.py`). Real accounts are nothing like invented
ones. The busiest thousand have half of all movements, and one in six
moved once. The old build, with that history on disk, took 16 GB, posted
632,000 transfers a second and once kept a batch waiting for 433 ms.

## Where the bytes and the time went

A transfer is 115 bytes in the journal, 124 in a run and 85 for each of two
movements, and every merge writes them again. Nearly all of it says the
same as the row above: the same currency and day, no deadline, and
identifiers and amounts of sixteen bytes with ten or more zeros in front.
Merging a row cost 170 to 225 ns even once packed, and is 90 to 145 now.
With three tables and several levels the threads that merge could not keep
up on four cores. What batches waited
for was that: 1.5 of 7.5 seconds.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Pack a page by column, and write a column that is the same in every row once (PAX: Ailamaki et al., VLDB 2001) | Pages stay 4 KiB, so nothing above them changes. No search, no dictionary. Fewer bytes to hash, write and merge | A row can no longer be read in place; a page is unpacked whole | **Yes** |
| The same for large batches in the journal | 115 bytes a transfer to about 20 | One more encoding to read forever | **Yes** |
| A general compressor (LZ4, zstd) | Smaller still, perhaps | Megabytes of somebody else's code in the path of every byte, pages of varying size, slower than comparing bytes | No |
| Choosing among encodings column by column (BtrBlocks: Kuschewski et al., SIGMOD 2023) | Best ratios | It samples and searches. The simplest of its encodings already takes most of what there is | Not now |
| Merge without asking every run about every row | One run often has the next several rows, and always when identifiers are given out in turn | None found | **Yes** |
| Move runs that do not overlap instead of merging them (one of the choices in Sarkar et al., PVLDB 2021) | No rewriting for identifiers given out in turn | Does nothing for movements, which are two thirds of the rows | Not now |
| Slow every batch a little so that none waits long (bLSM: Sears and Ramakrishnan, SIGMOD 2012; Luo and Carey, PVLDB 2019) | Bounds the pause | Treats the symptom. Merges that keep up need no brake | Not now |
| A filter over the accounts in each run of movements, as there is over identifiers | Real accounts are in few runs, and a statement went down the tree of every one | Two pages a run even so | **Yes**, after the first race |
| Answer before all accounts are read | The only way to come near SQLite's restart | Every read of an account could then fail. Large, for less than half a second | No |

DuckLake's authors put the reason to start with the merges in a sentence:
compaction competes with the writes going on at the same time.

## What was built

1. **`planes.rs`** turns a group of rows on its side: a bit for each column
   that varies, the others once, then those that vary, each whole. Pages of
   a run hold as many rows as fit. Batches of eight transfers or more are
   packed in the journal in groups of 256.
2. **A merge** remembers the least key any other run is at, and stays with
   one run until it gets there. Keys are compared as numbers.
3. **The order of accounts** is kept apart only for those that were not
   opened in order, so a restart no longer builds a tree of them all.
4. **A run of movements** has a filter over its accounts. The first race on
   10 million payments showed the need: a statement of ten movements from
   disk took 127 µs, against 19 for SQLite and 64 for PostgreSQL with an
   index made for it. With the filter it takes 21, in a second race where
   they took 20 and 66.

**The trap.** The journal takes a sector of zeros for one that never reached
the disk, and that is how it tells a crash from damage. A packed column can
be all zeros for as long as it likes. So each column ends in a byte that is
not zero and no group has more than 256 rows. No sector of a packed batch can
then be blank, and a test holds the worst case to that.

**The frame did not change**, only what a payload may say, so this is still
`LCJ4`. A laicai from before this change refuses such a journal as
undecodable and does not misread it.

## What it came to

One run each on all 30.3 million payments, history on disk, before and after:

| | Before | After |
|---|---:|---:|
| Transfers a second | 632,000 | 1,602,000 |
| Slowest batch in a hundred | 54 ms | 15 ms |
| Slowest batch | 433 ms | 26 ms |
| On the disk | 16.1 GB | 3.6 GB |
| Killed, and answering again | 1.7 s | 1.2 s |

This was measured before the filter, which was added later. No predictions
were written down for any of these, as they were for 0030.
The packing was tried first and recorded afterwards. The comparison with
other engines is in the
[benchmarks](../benchmarks/ledger.md#the-same-race-on-real-payments).

## What would change our minds

Books whose rows have little in common, such as random identifiers and long
references in every transfer. Those columns are then stored as they are,
and the packing costs a little time and saves less.
