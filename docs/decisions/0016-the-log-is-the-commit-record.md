# 0016: The signed log is the commit record for the journal

Status: accepted (2026-12-23)

A deployment writes two files. The journal is what the book is rebuilt
from; the log is what was said and decided, signed. A flush writes and
syncs the journal, then writes and syncs the log, then lets answers go.
Nothing compared them, and two things went wrong.

**A damaged last record looked like a crash.** The journal dropped any bad
frame with nothing valid after it. One flipped bit in the last frame was
enough to lose an approved booking, and `check-journal` then reported that
every invariant held, which was true of what was left. A crash leaves the
beginning of a write. A frame that is all there and fails its checksum was
finished once, and is now refused.

**A crash between the two syncs left a booking nobody had signed for.** The
posting was in the journal and the approver's name was in the log's
buffer. The restart believed the journal.

So the log now records the journal's position: the number of commands and
a digest chained over all of them. It is one entry per flush that changed
the book, signed like every other, and it is written after the journal's
sync. A position in the log means the commands are on the disk. A restart
reads the last one and holds the journal to it.

| The journal | means | the restart |
|---|---|---|
| ends at the position | a clean stop | carries on |
| has one more batch | a crash between the syncs; nobody was told | drops the batch and logs that it did |
| is shorter, or different | acknowledged history is gone | refuses |
| has more than one more batch | the log is an old copy, or gone | refuses |

Dropping, and not keeping, is the point. The batch could be kept and
marked, but the approver's name is lost with the log's buffer, and a
posted booking without one is what the product promises cannot happen.
Nobody was told it had been posted.

An operator who has restored a file from a copy says so with
`--adopt-journal`. The journal is then taken as it is, and that is an
entry in the log too. It does not excuse damage.

The journal also learned to say which frames were written together, which
is how one batch is told from two, and to chain its frames, so one taken
out of the middle is missed.

**Costs.** A log entry and a signature per flush that changed the book, and
no extra sync. The entries share one key, so the freshness map does not
grow with them. Journal frames are 37 bytes longer. A deployment that
keeps a journal and no log cannot tell a lost end from a crash;
`check-journal` says so when it is asked without the log.

**Not covered.** A disk that acknowledges a sync it did not do can lose the
end of both files, and if they lose the same flush they agree. A witness
([0005](0005-witnesses-countersign.md)) or a standby copy sees that. If the
machine dies during the restart itself, after the unsigned batch is cut
and before the log's note of it is written, the note is missing; the
position is still right.

Would change if: the two files became one. A journal that carried the
answers as well would need no comparison, and would make every read a
write to the file the book depends on.
