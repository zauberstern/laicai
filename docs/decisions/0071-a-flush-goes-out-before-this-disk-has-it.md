# 0071: A flush goes to the other machines before this disk has it

Status: accepted (2026-12-31), and built (`agree.rs`, `agree/replica.rs`).
Changes one part of
[0039](0039-kept-means-on-enough-machines.md): the server's disk
and the replicas' disks work at the same time.

With `--replicas` an answer waited for four syncs, one after the other. The
server synced its log. Then it sent the flush, and the replica synced its journal, its
log, and its note of how much it holds. On disks that need 5 ms for a sync, one client
waited 22 ms for an answer. BtrLog (Kuschewski and others, PVLDB 2026) names the cure:
a log that is kept in several places should cost one wait and not a sum of them.

## Decision

**A flush is sent while the server's own disk is still at it.** The replica
writes and syncs it, and says nothing. It does not count it either. Once
the server's sync is through, the server says so. Only then does the replica write its note, and
its word that it holds the flush. That leaves two syncs in a row: the two
machines' at the same time, and the note's.

**The note still comes last, and that wait stays.** It would be quicker to let the flush count as soon as
the replica has it. But the server can lose a flush its disk never finished, start
again, and answer something else in its place. If the replica had counted
the lost one, its copy could be the longest of all and still not know what was
answered. "The longest copy has everything" is how an
operator picks the machine that takes over, so it has to stay true.

**What was sent ahead is never more than a piece of 4 MB.** A replica that comes
back shows how much it has beyond its note, and the server compares
all of that with its own files. It compares one piece. A larger flush
waits for the server's disk as before. So does a replica that is behind.

**A file with nothing new is not synced.** An answer that books nothing adds to
the log alone, and the replica used to sync its journal for it too.

The line between the machines did not change, so either end may be of the
older version.

## What it bought

RESULTS

## How it was tried

`scripts/threads/power.py` runs a server and two replicas, kills some of them
under load, and then takes away what no sync had covered: the end of a file, all
of it, or single sectors. After WHAT cuts, everything a client was answered was on two of the three
machines, no replica was turned away, and every booking could be approved. With the sync taken out of the
server, or out of the replica, the same script complains within a few rounds.

## What would change our minds

A note that says "this too, if the server says so" would save the last sync. It
needs a rule for taking over that asks more than which copy is longest.
