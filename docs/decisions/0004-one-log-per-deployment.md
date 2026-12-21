# 0004: One log per deployment, across restarts

Status: accepted (2026-12-21). Supersedes the earlier rule that every
session writes a new archive file.

`laicai serve --archive <path>` audits an existing archive in full, takes
up its entries and last head, and appends. A deployment has one history
however often the process restarts.

The earlier rule (a new file each time, never reopen) was a fix for a
real bug: a session used to overwrite the previous archive. But it made
every restart a new log, and a witness cannot follow a log that starts
again from nothing: each fresh start looks exactly like a notary
rewriting history.

A crash between writing an entry and writing its head leaves a tail no
head covers. The gateway answers only after both are flushed, so nobody
was ever told about that tail, and it is cut off on resume. Damage before
the last head is not a torn tail and is not forgiven: the archive is
refused and the operator decides.

Cost: start-up reads and re-hashes the whole archive. At a million
entries that is about a second. Checkpoints will bound it when it matters.

Would change if: nothing we can think of. Rotation, when it comes, will
chain files, not restart the log.
