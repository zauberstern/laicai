# 0057: Five costs that grew with the office, chosen by measurement

Status: accepted (2026-12-28). The predictions were written before the
changes they are about were measured, except the first, whose prototype had
been timed once and is marked so. [What happened](#what-happened) holds
them to account.

The book, the look-through, the order book and the log have each been raced
and rewritten ([0030](0030-five-upgrades-chosen-by-measurement.md),
[0032](0032-where-laicai-still-lost.md),
[0041](0041-what-is-kept-is-a-copy.md),
[0042](0042-hot-code-is-rewritten-by-search.md)). This began from the other
end: four books on data structures and algorithms were read, and their
rules put to the whole of laicai, on real data at the size of a real
office. What was slow was never the core. It was what stands around it.

## Where the time goes

One quarter of the SEC's Form N-PORT gives a real list of securities and
real portfolios: every holding with a CUSIP, counted in shares and valued in
dollars. Each fund is a client. Four-core cloud machine, ext4.

| | measured before | why |
|---|---:|---|
| Open an office of 45,466 securities and 4,000 clients with 546,744 holdings | 215 s | each holding walks the list of securities for its ISIN |
| `performance`, asked again with nothing new, in that office | 12 ms, where `nav` takes 1.1 | each question describes and hashes every security |
| One client's `report` from that office's journal | 149 s, and 11 s once the first of the five below is done | a report replays the whole journal; 4,000 of them at 11 s take 12 hours |
| `nav` with 3,000 files in the inbox | 3.0 ms, with one file 0.27 | each request looks at every file ever received |
| 20,000 orders, made from real fills, to 190 markets | 20,000 flushes of the disk | orders answered together are not flushed together |

## What was considered

| Idea | From | For | Against | |
|---|---|---|---|---|
| Find a security by ISIN in a sorted index | Abirami and Priya, ch. 3, *Binary search*: "more efficient than linear search", log n against n | Every file from outside names securities by ISIN | None found | **1** |
| Many orders to one flush | Vickler, *Unrolled Linked Lists*: put many elements in a node, and its overhead is "amortized across the elements" | The flush is all of the cost | The journal then records which commands shared a flush. See below | **2** |
| All reports from one reading | Abirami and Priya, ch. 4, *Optimal storage on tapes*: what is stored in sequence is reached only through all that lies before it, so what is asked of it together should be read together | A journal is a tape | None found | **3** |
| Look at a large inbox now and then | Vickler, *Scapegoat Tree*: an O(n) repair done only once enough has happened to pay for it | A look is O(files), and files are never taken away | A file is seen up to a second later | **4** |
| Work out once what every question needs | Abirami and Priya, ch. 5: solve "each subproblem only once" and store the answer | The list of securities does not change while the server runs | None found | **5** |
| Prefix sums by day (Fenwick tree, segment tree) for balances on a past day | Vickler, *Fenwick Tree*, *Segment Tree* | A past balance is summed from the start | 2.4 ms for an account with 44,009 real payments, and 50 ms for ten years of daily closes of 95 holdings, once. Nobody waits for that | No |
| Sorted facts for `verify_claims` | Binary search again | Each number is held against every figure served | 2.6 ms at worst, for the largest text allowed after 1,431 holdings | No |
| Do not write out where each value of an office file stands until something is wrong there | Vickler, linked lists | Under a third of the instructions of opening | Smaller than any of the five | Next |
| Huffman coding, tries, heaps, disjoint sets | Both | | The columns are packed already ([0031](0031-rows-are-packed-by-column.md)); an ISIN is twelve characters, and a sorted map finds one in a microsecond | No |
| Classifiers, feature selection, drifting streams | Shi, *Advances in Big Data Analytics*, and Mohammad, *Advanced Machine Learning Algorithms for Complex Financial Applications* | Fraud, credit | A score that is a float, learned from labels nobody has here. laicai says what can be proved. Neither book led to a change | No |

## The five, and what each is expected to do

1. **A security is found by its ISIN.** *Prediction:* the office above
   opens in under 10 s (the prototype did, once), and a file of 19,444 real
   prices stops the server for at least fifty times less.
2. **Orders answered together are flushed together.** *Prediction:* one
   market with orders waiting is at least 5 times as fast on this machine,
   whose flush takes 0.1 ms, and at least 50 times where a flush takes 4 ms.
   Many markets gain less, since a round spreads over them.
3. **`report --every-client`.** *Prediction:* all 4,000 reports in under
   30 s, each byte for byte what a run for that client prints.
4. **Looking through a large inbox is rested from**, for twenty times as
   long as a look took and a second at most.
   *Prediction:* the median `nav` with 3,000 files under 0.5 ms.
5. **A question does not grow with the list of securities.** *Prediction:*
   `performance` asked again under 1.5 ms.

No answer may change, except that one given within that second does not
know of a file that has just come. Every measurement compares the answers too.

## What sharing a flush costs

A journal's batch is found whole or not at all after a crash, because the
sectors of one unfinished write can land in any order
([journal](../../crates/laicai-book/src/journal.rs)). Orders that share a
flush are therefore one batch, and each frame says how many are left in its
batch. Which orders were waiting together depends on who sent them when. So
K8 and K10 now promise the same commands, in the same sequence, chained to
the same digest, and no longer the same bytes. Keeping the bytes would have
meant excusing a gap in the middle of a journal, and that is how a journal
fails to notice damage.

A crash can take back all orders of an unfinished flush, at most a round,
where it was one. None of them had been answered.

Damage has more to take as well. A journal that loses its last sectors
looks like one a crash cut short (D2), and what goes is the last batch:
up to 256 orders, where it was one. `serve` holds its journal to a signed
log. A market has none, so whoever needs that keeps a copy.

## What happened

Old build (`main` at 812fd2f) and new, in turn, the first round thrown
away. The answers of the two were compared at every step and never
differed. The method, all intervals and what did not change are in
[BENCHMARKS](../benchmarks/server.md#five-costs-that-grew-with-the-office).

| | Predicted | Measured | |
|---|---|---|---|
| 1. Opening the large office | under 10 s | 165 s to 5.3 s | held |
| 1. A file of 19,444 real prices | at least 50 times less | 4,991 ms to 51 ms, 98 times | held |
| 2. One market, orders waiting | at least 5 times as fast | 8.3 to 8.8 times on four days | held |
| 2. The same where a flush takes 4 ms | at least 50 times | 121 times | held |
| 2. Many markets | less | 2.4 times on 190 | held |
| 3. All 4,000 reports | under 30 s | 10 s | held |
| 3. Byte for byte | every one | the 151 that were compared | held as far as looked |
| 4. Median `nav` with 3,000 files | under 0.5 ms | 3.23 ms to 0.37 ms | held |
| 5. `performance`, asked again | under 1.5 ms | 9.5 ms to 0.30 ms | held |

The reports of the large office were compared for one client only: the old
build needs 149 s for each. All 150 clients of a smaller office were
compared.

An independent reading of the change found no wrong answer. It found
sentences elsewhere that this had made untrue, and two tests too weak to
fail. One of them stayed too weak after its first repair: with the code
broken on purpose it still passed, because the flush that failed was always
the first of its round.
