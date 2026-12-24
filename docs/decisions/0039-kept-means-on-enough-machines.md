# 0039: A record is kept once enough machines hold it, and what is enough is one function

Status: accepted (2026-12-24), and built.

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
   machine named there, which appends them to its copies, syncs, and
   says how much it holds. `persist` returns when the machines that
   hold the flush are enough. No answer leaves before `persist`
   returns: that was already so, and nothing else had to change.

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

6. **A machine that comes back says what it has and is sent the rest.**
   It sends a digest of its copies with their lengths. Copies that are
   not the beginning of the server's files, or are longer than them,
   are not written to and do not count: that machine holds another
   history, and a person has to say which is the true one. This is what
   meets the server that stopped in point 5 when it returns as a
   replica of the machine that took over, with a flush nobody was told
   of at the end of its files.

7. **The ledger is not touched.** The server already has one place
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
- **A replica far behind is brought up inside the flush that finds
  it,** so one answer waits while it is sent what it missed. A piece
  is at most 4 MiB of each file; a long absence is many pieces.
- **Who is at the other end of the line is not checked,** and the line
  is not encrypted. The machines are taken to share a private network,
  as the journal's directory is taken to be the operator's.
- **`--history` is not copied.** It is built from the journal, and a
  server started from a replica builds its own.
- **Reading from a replica.** A replica holds files. It answers
  nothing.
