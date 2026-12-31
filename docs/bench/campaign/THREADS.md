# Rules of the campaign after the parallelism papers, written 2026-12-31 10:20 UTC, before any run

What changed since the figures now on the pages: the books answer while the disk
syncs, history waits in small pieces, a flush goes to the replicas while this
machine's disk is still at it, and the freshness map is hashed once for each
signature. None of it changes an answer.

"Before" is `4049601`, the main branch without any of it. "After" is the last
commit of the branch that changes the program; each page names it. If the
program changes after a race, that race is run again if the change is on its path.

## Does it hold?

Each of these has to come out clean. What does not is mended, gets a test, and
the whole list starts over for the part that changed.

1. Every test in the workspace, `make gates` with its planted defects, `make
   lint`, the documents and the site.
2. The simulator, `laicai sim`: 1,000 seeds in `make verify`, and 2,000 it has never
   been run on, from 100,000 up, 500 steps each.
3. `scripts/threads/power.py`: 240 power cuts on a server and two replicas, from
   ten seeds. Nothing a client was answered may be missing from two of three
   machines, no replica may be refused, and every booking reserved can be
   approved afterwards.
4. The same script on three programs with a planted defect (a log that is not synced by
   the server, one that is not synced by a replica, a flush that counts before
   the server holds it). It has to notice the first two; a test has to notice
   the third.
5. Planted defects in every piece of code that is new. Each has to be caught by a
   test in the repository.

Not possible here: `make fuzz`, which needs cargo-fuzz and a nightly compiler. The
readers' tests with harmed bytes run instead. And a real plug pulled from a
real machine.

## How fast is it?

- Machine: four cores, 15 GB, Linux, a virtual machine in the cloud. One race at a time
  and nothing else that uses a core beside it. Figures from another machine
  are not put in one table with these.
- Rounds are in turns, in an order that changes. Medians. The first round is thrown away
  where the script says so. Every engine has to agree on the answers.
- Whatever comes out is published, also where laicai loses or got slower. No
  option of any engine is changed after seeing a number.

| Race | Data | Script |
|---|---|---|
| Two builds of the server | the example office | `scripts/threads/race.py`, 7 rounds |
| Ledgers | 60 days of stablecoins: the first 10 million payments | `scripts/race/run.py`, 10 rounds |
| Ledgers | invented transfers, four workloads | the same |
| Ten times the history | invented, 2 and 20 million | `scripts/race/growth.py` |
| Funds beside databases | N-PORT, second quarter of 2025 | `scripts/real/bench.sh`, 10 rounds |
| Funds that hold each other | N-PORT, all 28 quarters, and planted rings | `scripts/real/rings.sh all` |
| Shapes beside Snap ML | AMLworld HI-Small and LI-Small, two days of stablecoins | `scripts/race/shapes.py race` |
| Following money, two builds | a day of stablecoins | `scripts/race/trace.py` |
| The small parts, load and office size | invented | `scripts/bench.sh` |

The order book, the settled market, the gym, strategies and clearing are raced
on another branch at the same time, and their pages say on which commit.

## What I expect

- Server: 256 clients get 10 to 20% more answers than before, one client within 5%.
- Replicas: on a disk that takes 5 ms more, one client waits about half as long. On this
  machine's own disk, 10 to 35% more answers.
- Ledgers: the same ranking everywhere. laicai with history on disk 3 to 4% slower than it
  would have been, and its slowest batch shorter.
- Funds, shapes and following money: no change beyond noise, because nothing on
  their path became faster. The look-through shares out its work through another
  helper; it should cost nothing.
