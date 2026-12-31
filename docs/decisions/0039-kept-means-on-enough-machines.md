# 0039: A record is kept once enough machines hold it, and what is enough is one function

Status: accepted (2026-12-24), and built. Since
[0071](0071-a-flush-goes-out-before-this-disk-has-it.md) a flush is sent while
the server's disk is still at it.

A server answered once its records were on its own disk. `laicai follow`
kept a standby copy, after the fact: whatever was answered since its
last pass was on one disk and nowhere else, and a machine lost in that
window took acknowledged bookings with it. The architecture document
put synchronous copies under "deliberately not yet", and
[0030](0030-five-upgrades-chosen-by-measurement.md) turned down
replicating *for speed*, which this is not. This is what was decided
when an office asked what happens to this morning's bookings if the
machine does not come back.

## What was decided

1. **Nothing is answered until enough machines hold its record.** The
   server writes a flush to its journal and its log and syncs, as it
   always did. With `--replicas` it then sends the same bytes to each
   machine named there, which appends them to its copies, syncs,
   notes how much it now holds, and says so. `persist` returns when
   the machines that hold the flush are enough. No answer leaves before
   `persist` returns: that was already so, and nothing else had to
   change. A server does the same once before it serves anyone, so one
   that starts with records the others lack waits for them or does not
   start.

2. **What is enough is one function.** `Agreement` takes the machines
   there are and the machines that hold a record, and says yes or no.
   `--agree majority` is more than half of all machines. `--agree
   group` is more than half of the server's own group of machines (a
   data centre, named with `--group` and `@group`), which is FlexiRaft's
   way of not waiting on the line between two cities (Yao et al.,
   SIGMOD 2021). `--agree all` is all. A fourth is a function of five
   lines and a name.

3. **The same function says who may take over.** A machine may take
   over from a set of machines if every set that is enough to
   acknowledge has a member in it: then all that was acknowledged is on
   one of them, and the longest copy among them has it. `may_take_over`
   is made from the agreement and nothing else, so the two cannot drift
   apart, and a test goes through every set of five machines to say so.
   Under `group`, two of three machines in one city acknowledge, and
   taking over needs two of those three, however many answer from the
   other city: that is the price FlexiRaft names, and here it is
   computed and not remembered.

4. **There is no vote.** Which machine takes the bookings is the
   operator's word, and so is the moment another takes over. A wrong
   automatic takeover is two machines that both think they take
   bookings, which is the one failure a ledger cannot repair afterwards.
   What laicai gives the operator is the rule for which copies they may
   start from, and a server that starts from a replica's two files as
   from its own.

5. **A server that cannot reach enough machines stops without
   answering.** It does what it does when its own disk fails. The flush
   is on its disk and nobody was told of it. One machine of three away
   is not in the way under `majority`.

6. **A copy is a state the server was in, never a piece of one.** A
   flush goes over in pieces, and a line can break between two of
   them. A replica keeps a note, `replica.held`, of how much of both
   files it last said it holds, written after the files are synced and
   before it says so. What lies beyond the note does not count. It is
   kept all the same, since it is the beginning of what comes next: a
   replica that is a long way behind and is cut off goes on from
   where it was. It is cut away when the server that comes holds
   something else there, or when a server is started on the copy. So
   of two copies of one history one holds all the other does, journal
   and log together, "the longest" means something, and a server
   started from any copy drops nothing. `laicai replica --to
   <directory>` with no address says what a copy holds, and changes
   nothing: it can be asked of a replica that is being written to.
   Each line of the note carries a digest of itself, so one the power
   went out over is not believed. A replica syncs each piece before it
   takes the next, and what it has beyond the note is gone on from
   only if all of its last piece is what the server holds there: after
   a power cut that is the only stretch the disk may have wrong.
   Copies put there by hand are synced and noted when the replica
   starts, before any server hears of them, and the note's name in its
   directory is synced with it. A piece whose sync fails is taken away
   and sent again. A server is not started on one of a replica's two
   files without the other, by whatever name or link it is reached; a
   copy of one file carried elsewhere is the operator's own doing and
   nothing here can know it.

7. **Each replica has a worker of its own in the server.** One that is
   slow, far behind, hung or switched off is waited for only by its own
   worker. A flush waits for enough machines, not for every machine,
   and not for a turn.

   A worker with nothing to send asks its replica every second
   whether it is there. A line that a firewall dropped in a quiet
   night, or a replica that was restarted, is found and mended then,
   and not by the first booking of the morning.

8. **A replica writes for one server at a time, and one that is taken
   up takes the place of the one before.** A server that lost its power
   says nothing, and its connection can stay open for good; the
   replica must not wait on it while the next server knocks. Whoever
   only knocks, or is a server whose files these copies are not the
   beginning of, takes nobody's place.

9. **A machine that comes back says what it has and is sent the rest.**
   It sends the lengths of its copies and a digest of the end of each;
   the end of the log is a signed head over all that came before.
   Copies that are
   not the beginning of the server's files, or are longer than them,
   are not written to and do not count: that machine holds another
   history, and a person has to say which is the true one. This is what
   meets the server that stopped in point 5 when it returns as a
   replica of the machine that took over, with a flush nobody was told
   of at the end of its files.

10. **A setting under which the server alone is enough is refused.**
   `--agree group` with no replica in the server's group would answer
   with every record on one disk, and look as if not.

11. **The ledger is not touched.** The server already has one place
   where records become durable, and this stands behind it. The book,
   the journal's format and the gateway know nothing of other machines.
   What counts as agreement is arithmetic in `laicai-wire`; the sockets
   are in the binary.

## What this leaves out

- **Changing the machines while it runs.** They are named at the
  start. To add or remove one, stop and start with another list.
- **Taking over without a person,** and any check that the machine an
  operator starts was a safe one to start. The rule is in the code and
  in [RUNNING](../RUNNING.md); following it is the operator's.
- **Checking what a replica is sent as `follow` does.** A replica
  appends what follows what it has. It does not replay the journal or
  audit the log as it goes; a server started from its copies does both
  before it serves, and `check-journal` and `verify-log` do on request.
- **A replica that comes back empty counts for what it holds then.**
  One that lost its disk, or was pointed at an empty directory, is
  sent everything again, and until it has it, fewer machines hold the
  records than the rule supposes. A replica whose files are shorter
  than its own note says so and does not start.
- **A replica without its note,** which is a server's own files or a
  new directory, counts as far as the last whole record of its
  journal, and reads all of the journal once to find it.
- **Two processes on one directory.** Nothing stops a server from
  being started on a directory whose replica is still running, or a
  replica on a directory a server is writing. Stop the one first.
- **Waiting longer than `--agree-within` for a machine to catch up.**
  A server that needs a replica which is far behind, as after a
  takeover with a third machine that was away, waits that long and
  stops. What the replica was sent meanwhile is kept, so starting the
  server again goes on from there; or give a longer `--agree-within`
  for that start.
- **A start that fails leaves the copy a server's.** A server started
  on a replica's copy takes its note away and writes its own first
  records before it waits for the others. If it then stops for want
  of them, that directory is no longer a replica of the old server.
- **A replica that fails to write,** as with a full disk, says why and
  ends its line; it does not leave by itself.
- **Who is at the other end of the line is not checked,** and the line
  is not encrypted. The machines are taken to share a private network,
  as the journal's directory is taken to be the operator's.
- **`--history` is not copied.** It is built from the journal, and a
  server started from a replica builds its own.
- **Reading from a replica.** A replica holds files. It answers
  nothing.
