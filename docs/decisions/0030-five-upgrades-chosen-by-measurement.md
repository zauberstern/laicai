# 0030: Five upgrades to the book, chosen by measurement

Status: accepted (2026-12-23). The predictions below were written before
any of the five was built; [What happened](#what-happened) holds them to
account.

The [race](../benchmarks/ledger.md#four-ledgers-one-race) left laicai ahead on
throughput for large batches, level with SQLite on hot accounts and on
single transfers, and behind on pauses and restart. This is the choice of
what to do about it.

## Where the time goes

Nanoseconds per transfer, four-core cloud machine, ext4:

| Work | encode and hash | write | sync | apply to the maps | longest apply |
|---|---:|---:|---:|---:|---:|
| 1M accounts, batches of 8,189 | 32 | 20 | 66 | 1,450 | 184 ms |
| 10K accounts, batches of 8,189 | 32 | 20 | 65 | 600 | 86 ms |
| 10K accounts, batches of 100 | 80 | 48 | 1,020 | 510 | 2 ms |
| 10K accounts, one at a time | 1,270 | 1,100 | 60,000 | 900 | 0.1 ms |

With large batches the disk is 8% of the work and memory is the rest. One at
a time, the sync is all of it. These are two problems, and nothing helps
both.

## The debate

| Idea | For | Against | Verdict |
|---|---|---|---|
| io_uring for the journal | Asynchronous writes | Its own evaluation (Jasny et al., PVLDB 2026) finds that linking a write and its fsync gains nothing over issuing them in turn, and says to show that I/O is the bottleneck first. At 8% it is not | No |
| `O_DIRECT`, `O_DSYNC` | Skips the page cache | Same time as `fdatasync` in our trial; the fsync study (Rebello et al., ATC 2020) shows direct I/O does not remove the failure cases | No |
| Execute accounts in parallel | Four cores | One order of commands is what the simulator, the journal and the log rest on; hot accounts serialise it anyway | No |
| Replicate for speed (FoundationDB, FlexiRaft) | Durable without a local sync | Another product. Adds a round trip to the case where the sync is the cost | Not here |
| Defer proofs (GlassDB) | Verification off the write path | The book's chain is 32 ns a transfer. The signed log is a separate question | No |
| Fewer, smaller maps | Memory is 92% of a large batch. Winand: every index is paid for on every insert | More code than a standard map | **1** |
| Tables that grow in place | A doubling map copies everything while a batch waits. Gregg: judge latency by its distribution, not its mean | As above | **2** |
| Write the journal into space already zeroed | No size change, so no file-system journal commit in the sync. In a trial 71 to 36 µs for one transfer, 99 to 54 for a hundred | Sectors of a torn write can then land in any order. Alagappan et al. (FAST 2018): recovery must not take that for damage, nor damage for that | **3** |
| Sync while applying | The two are independent until the answer | Useless one at a time; handing work to a thread costs microseconds (Bos) | **4** |
| Load accounts on all cores | Restart is one sequential read of every account | None found | **5** |

## The five, and what each is expected to do

1. **One small index.** Accounts and transfers lie in arrays in order of
   arrival, and a table of eight-byte entries finds them. The accounts of a
   batch are looked up together, so that the processor waits for many at
   once. *Prediction:* applying falls from 1,450 to at most 600 ns on a
   million accounts.
2. **No growth all at once.** The arrays grow a block at a time and the
   index in 256 parts. *Prediction:* the longest apply falls from 184 to
   under 15 ms, and p99 on hot accounts below SQLite's 8.7 ms.
3. **Zeroed journal space.** *Prediction:* single transfers at least 1.4
   times as fast as before and significantly faster than SQLite.
4. **Sync while applying**, for batches large enough to be worth it.
   *Prediction:* at least 10% on full batches, nothing on single ones.
5. **Accounts loaded on all cores.** *Prediction:* restart with a million
   accounts falls from 0.8 to under 0.3 s. SQLite, which loads nothing,
   still wins that row.

An upgrade that misses its prediction by so much that it is not worth its
code is taken out again.

## What happened

| | Predicted | Measured | |
|---|---|---|---|
| 1. One small index | applying a transfer in at most 600 ns, from 1,450 | 420 to 550 ns | met |
| 2. No growth all at once | longest apply under 15 ms, from 184; p99 on hot accounts below SQLite's | 5 ms; 4.2 ms against 9.3 | met |
| 3. Zeroed journal space | single transfers ×1.4, and significantly faster than SQLite | ×1.97; ×1.69 SQLite | met |
| 4. Sync while applying | at least 10% on full batches | 6 to 22%, and p99 on a million accounts from 6.4 to 9.5 ms | **taken out** |
| 5. Accounts on all cores | restart under 0.3 s, from 0.8 | 0.26 s to open the history, 0.43 to 0.45 s to the first answer | **missed** |

**Why the fourth was taken out.** The gain was in the predicted range and
the price was not. A write that failed would have found the book already
ahead of the disk, and today a failed write leaves the book as it was. That
promise is worth more than a tenth of a speed that already leads.

**What took its place.** Once the book was fast, writing history became what
batches waited for, up to 116 ms. A run held transfers and movements, one
after the other; now each is a run of its own, written and merged by its own
thread. With all the changes together, the slowest batch in a hundred on a
million accounts, with history on disk, went from 33 to 21 ms. This was not one of the five and had no
prediction. It is also where the next gain is: SQLite's slowest batches on a
hot book are still shorter.

**What got worse.** The batch that finds the zeroed space used up writes four
more megabytes of it. The slowest of 400 batches of a hundred went from 3 to
6 ms, while their p99 fell to a quarter.

With twenty million transfers on disk, the slowest batch went from 64 to
84 ms and the slowest in a hundred from 32 to 49, while the speed went from
522,000 to 653,000 a second. Batches arrive faster than the merges of a long
history can be written, and the wait comes all at once. Spreading that wait
over many batches, or merging only parts of a level, is the next thing to
measure.

**The format had to change.** Any sectors of a torn write can now be missing,
so a gap no longer proves that nothing came after it. A frame says which of
its batch it is, and a gap counts as a crash only if everything found after
it is the rest of the same batch. The new format is `LCJ4`: a test that flips
every bit showed that `LCJ3` is one flipped bit from both of the formats
before it.

The race itself, with every comparison, is in the
[benchmarks](../benchmarks/ledger.md#four-ledgers-one-race).

## What would change our minds

A disk on which writing into zeroed space is no faster than appending. Then
the zeros are waste, and the third upgrade can go while
the format stays.
