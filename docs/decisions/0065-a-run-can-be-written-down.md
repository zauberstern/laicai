# 0065: A simulated run can be written down

Status: accepted (2026-12-31), and built. Steering it by coverage is a
trial, see below.

The simulator makes all its choices from a seed. That replays a run exactly, and
nothing more: a seed cannot be shortened or changed a little, and no tool can aim
at code that no seed has reached.

## Decision

A run can also be played from a tape: bytes, one for each choice, in the order
they are made. `laicai sim --tape <file>` plays it. A run from a seed makes the
same choices as before. `scripts/fuzz.sh 3600 runs` hands the tape to libFuzzer,
which keeps those that reach something new and changes them, after Tamias (SOSP
2026). A tape that breaks a promise can be cut down by the same tool; one of 3,000
bytes lost a third in two and a half minutes.

## What it bought, measured

On one core, tapes of 300 bytes, starting from the same 500:

| ten minutes of | runs | edges of code reached |
|---|---:|---:|
| steering | 7,940 | 33,224 |
| chance | 8,192 | 33,155 |

So steering reached 0.2% more than chance. Four defects were also planted. Two
missing flushes to disk were found by both within three seconds. Two were
found by neither in 400 seconds. One of these, a first approval that a restart
forgets, was then found by chance in some fifteen runs once the tapes were 3,000
bytes long and the runs 400 ticks. The other cannot be found: the simulator never
gives a proposal a number that was used before.

What a run is allowed to do, and for how long, mattered. Which run comes next
did not. So seeds stay the gate in CI, the tapes are long, and the fuzzer
is there for whoever has a night to spare.

## What is left

Tamias also steers the order in which threads run. The simulator has one thread.

## What would change our minds

A defect that a night of steering finds and as many seeds do not. Or, the
other way, none in a year: then the target goes and the tape stays.
