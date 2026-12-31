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
