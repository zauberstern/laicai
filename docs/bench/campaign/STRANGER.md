# Rules of the campaign after the architecture papers, written 2026-12-31 11:07 UTC, before any run

What changed since 0.3.0: log entries have secret salts and name what came before them,
an agent can try bookings on a copy, a reviewer hears whose words shaped a
proposal, and a good deal is proved that was only tested.

"Before" is `b1c04ba`, the main branch. "After" is the last commit of the
branch that changes the program. The threads on markets and on parallelism
have campaigns of their own, which cover the ledger, the order book, the gym, clearing,
funds and payments with every dataset we have. This one covers the
gateway, and everything that can say that an answer is wrong.

## Does it hold?

Each of these has to come out clean. What does not is mended, gets a test, and
the list starts over for the part that changed.

| | What | How much |
|---|---|---|
| 1 | every test, clippy, the documents, the site | once, on the last commit |
| 2 | the simulator, on seeds it has never had | 3,000 from 500,000 up |
| 3 | the crowd: ten people, a real server, kills | ten minutes for each of the three ways to keep files |
| 4 | the proofs, in Kani and cvc5 | all |
| 5 | planted defects: `make gates`, `prove_gates.py`, `crowd_gates.py` | each has to be caught |
| 6 | new planted defects in the code of papers 6 to 10 | at least 20, each caught by a test in the repository |
| 7 | fuzzing the readers and the simulator's choices | 15 minutes each |
| 8 | attacks on the binary from outside, as an agent has it | the four leaks of 0.3.0, on both programs: "before" has to give the figure away |

Not possible here: a real plug pulled from a real machine, and another
architecture than x86-64.

## What does it cost?

- Machine: four cores, 15 GB, Linux, a virtual machine in the cloud. One race at a
  time and nothing else beside it.
- Rounds in turns, before and after, in an order that changes. Medians, and the
  smallest and largest round beside them.
- Whatever comes out is published, also where laicai got slower.

| Question | How |
|---|---|
| Did the server get slower? | `laicai load`, `nav`, 1, 8 and 64 connections, 7 rounds |
| What does a trial cost beside a proposal and `nav`? | `laicai load` with one connection |
| How large is a log, for the same answers? | bytes for each answer |
| What does a history cost? | time and size for 100, 1,000 and 10,000 answers |
| How long do the proofs take? | seconds for each crate |

## What I expect

- The server answers 0 to 5% less: a salt, a lookup and some bytes more for each answer.
- The log grows by 10 to 20% for each answer.
- A trial costs less than twice a `nav`.
- A history grows with its answers and hardly with the log.

## What came of it: the costs

Written after the races. The figures are on [the server's page](../../benchmarks/server.md#what-it-costs-that-a-stranger-can-check),
the rows in [`stranger.jsonl`](../stranger.jsonl). Added to the plan: 256
connections, a thousand real funds, three days of real orders on the market, and a third
program, ours with [the parallelism thread's](https://github.com/zauberstern/laicai/pull/67) merged in.

| I expected | It was |
|---|---|
| 0 to 5% fewer answers | wrong for one connection: 7%. 4 to 5% with more of them, 3 to 5% on the real funds |
| a log 10 to 20% larger for each answer | 13 to 16%, and 4% where answers are longer |
| a trial for less than two `nav` | about one |
| a history that hardly grows with the log | right for its size and for checking it. Writing it reads the whole log: 2.2 s for 115 MB |

## What came of it: does it hold?

On the program of `2d5d8ac`, which later commits do not change.

| | What | It gave |
|---|---|---|
| 1 | every test, clippy, the documents, the site | 113 test programs pass. `no_reader_is_slowed_down_by_repetition` times itself: it fails beside other work and passes alone |
| 2 | the simulator | 3,000 seeds from 500,000 and 1,000 from 0, no promise broken |
| 3 | the crowd | 216 runs, 1,411 deaths of the server, 1.76 million calls: one book explains what everybody was told |
| 4 | the proofs | 47 by Kani and 8 by cvc5, all hold, and each of Kani's reaches what it says. Beside the simulator: core 22 s, book 10 s, seal 247 s, flow 383 s, gate 191 s, market 221 s |
| 5 | planted defects, the older lists | `make gates` at `c657e57`, `prove_gates.py` all 18, `crowd_gates.py` both: each defect is caught |
| 6 | 32 new planted defects (`scripts/stranger_gates.py`) | 27 caught. The code was right in the other five places and no test said so; now one does for each |
| 7 | fuzzing, 15 minutes each | 460,984 inputs to the readers and 213 steered runs of the simulator, nothing found |
| 8 | attacks from outside | five, one more than planned. 0.3.0 gives way to each, this program to none |

The test of the replicas failed in 20 of 96 runs on a busy machine: it stopped the first
machine before the second had everything. The test was wrong, and is mended.

The crowd test then failed on GitHub, on a disk so slow that a dozen answers came in three seconds.
They were right, and too few for the test to call it a crowd. A run now goes on until 200
answers are in, and passes with a disk slowed to 120 ms for each sync. The half hour above ran
before this change.

`crowd_gates.py` had been lucky, too. An answer that leaves before the second machine has it is
lost only if the server dies in that instant, and in its 40 seconds the gate noticed this about
every second time. It has three minutes of a faster build now, and the defect was
noticed in six of six tries, each within 71 seconds.

One run of the simulator with the fuzzer takes about four seconds, so 15 minutes of that is
little. The seeds are where the simulator gets its time.
