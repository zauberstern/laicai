# 0065: Everybody waits a little for history

Status: accepted (2026-12-31), and built (`Underway` in `store/mod.rs`).

With history on disk, a thread writes each run while transfers come in, and the
run takes its place after a fixed number of them
([0017](0017-settled-history-lives-on-disk.md)). A thread that is not done by
then is waited for. [0030](0030-five-upgrades-chosen-by-measurement.md) left this
as the next thing to measure: "the wait comes all at once".

## What a measurement said first

0030 suspected the merges of a long history. Of ten million transfers in
batches of 8,189, no merge of transfers or movements was waited for. The batches waited for the
newest stretch, mostly for its movements: writing them takes 37 milliseconds as a
rule and up to 87 while merges use the same cores and the same disk. They have
about 40.

## Decision

**Every batch waits for its share.** The thread says how far it has got, and a
batch goes on once the thread has done what the batches before it were worth,
less an eighth of the whole. Sorting counts as part of the work. When a run takes
its place is still decided by the commands alone, so what is in which run has not
changed.

This is the pacing that studies of log-structured stores ask for: Luo and Carey
(*On Performance Stability in LSM-based Storage Systems*, PVLDB 2019), and
*How Much Can RocksDB Chew?*, which sent us looking.

## What it bought

Ten million transfers between a million accounts, before and after in turn,
nine rounds, medians.

| | Before | After |
|---|---:|---:|
| Slowest batch | 38.1 ms | 27.1 ms |
| Slowest in a thousand | 32.4 ms | 25.6 ms |
| Slowest in a hundred | 22.1 ms | 20.8 ms |
| Typical batch | 7.1 ms | 7.7 ms |
| Transfers a second | 995,000 | 959,000 |

The slowest batch and the slowest in a thousand were shorter in nine rounds of
nine. In batches of a hundred (1.5 million transfers, eight rounds) there was no
difference beyond the noise: the slowest took 7.4 and 7.1 ms, and the speed was
901,000 and 916,000. The rows: [`bench/threads.jsonl`](../bench/threads.jsonl).

## What it costs

3 to 4% of the speed of full batches. Some batches now wait for a thread that
would have been done in time.

## What was tried and is not here

Waiting for all the work the earlier batches were worth, without the eighth. The
tail was no better, and the speed a little worse.
