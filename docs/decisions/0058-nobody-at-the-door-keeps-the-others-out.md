# 0058: Nobody at the door keeps the others out

Status: accepted (2026-12-29). Changes parts of
[0011](0011-one-writer-many-agents.md): how requests queue, when a token is
checked and what is signed. Its one writer stays, and so does its answer on
TLS.

The books have a simulator and proofs to answer to. The HTTP server in front of them had been tried
with clients that say nothing, and with no other kind that means harm. Five
books on Rust were read against the code, and what they warn of was tried on
the running server.

## What was wrong

| Tried on the server | What happened |
|---|---|
| 512 clients that ask and never read the answer | nobody else got in for as long as they stayed |
| 60 clients with a forged token and a 1 MB body each | 3 GB of memory, and another agent's median call at 79 ms |
| One agent on 500 connections | another agent's median call at 306 ms |
| `SIGTERM` with 64 calls in flight | none was answered |
| More connections than the process may have files | one core spun, doing nothing |
| 200,000 questions | 384 bytes of memory for each, kept for good |

0011 says a full queue refuses the next request. The queue had 1,024 places
and there are 512 connections with one request each, so it was never full.

## What was decided

**A token is checked on the connection it came on, before the body is
read.** What comes of the check is an `Admitted`, which nothing else can
make, and the hub answers nobody without one. A capability taken back is
still found by the books' thread at each request, since that can change
between two of them.

**Agents take turns.** Each has a line of its own and the books take one
from each. An agent has at most 256 requests in the server and all together
448, so that out of 512 seats there is always one to give up. What is over
that waits outside up to five seconds and then gets a 429. Refused at once,
it was back at once: the first version answered 462,000 refusals a second,
and the neighbours were worse off than before.

**Seats and space are shared out by the crowd.** In a full room the crowd
with the most seats gives one up, and strangers are one crowd. Requests count
for their size, since JSON takes up to forty times its length once it is
read. Bodies on their way in and answers on their way out have 128 MB for one
agent and 512 MB for all.

**One signature covers a flush.** An answer is first a `Reply`, which cannot
be read. The notary signs once for all that wait, the record is stored, and
only that gives the `Receipts` that make a reply readable. An answer that
goes out before its record is stored does not compile. If one flush would hold
two different answers to one question, the notary signs between them: a
receipt proves its entry is the latest, and the first would not be.

**The log forgets what nobody can ask.** Receipts are made as soon as a head
is signed, so of the entries before it the log keeps the edge of its tree and
nothing else. The freshness map must know every key and stays, packed. The
archive has everything, and that is what witnesses and auditors read.

**Told to stop, the server answers what it was asked and leaves.** This takes
the first dependency on the operating system's signals, `signal-hook`, for
Unix alone. Catching a signal needs `unsafe`, which laicai does not allow
itself, and a stop request on the listener would have needed a token of its
own.

**Everything that reads bytes from outside is fuzzed,** nineteen readers, a
little in every test run and for as long as one likes with `make fuzz`.

## What was considered

| Idea | From | |
|---|---|---|
| A time limit on whoever does not read | Flitton and Morton, *Async Rust*, p. 33 | **Done** |
| Parse once, into a type that can only be valid | *Design Patterns and Best Practices in Rust*, p. 310 | **Done** for tokens and answers |
| A bounded queue that says when it is full | *Async Rust*, pp. 133, 229 | **Done**, one for each agent |
| Move values instead of copying them | Blandy and others, *Programming Rust*, ch. 3 | **Done**: `json!` had written every answer out three times |
| One signature for a batch | *Async Rust*, p. 133 | **Done** |
| The order of a restart in types | *Design Patterns*, p. 316 | No: it has one caller, and tests that end it at any byte |
| Reads on every core | Bos, *Rust Atomics and Locks*, p. 214 | Not now, see below |
| An async runtime | *Async Rust* | No: every fault above would still be there |

**Reads on every core** would need a book with shared structure, so that an
answer can be worked out on yesterday's copy while today's is written. In
return four cores answered 45,000 questions a second where one did 11,900, in
a trial with no log and no network. The server now answers 11,000 to 13,000 a
second on four cores that it shares with the clients that ask. It holds at
most 4,096 sessions. Each would have to ask more than twice a second, without
a pause, to need more. `laicai_wait_seconds` in `/metrics` is how long
requests wait for the books: when that is long though no single agent asks
for much, this is the next thing to build.

## What it costs

- A receipt no longer has a head of its own. Answers given together carry the
  same one, and the same question asked twice in a flush gets the later
  entry's receipt twice.
- An agent with very large requests has them read one or two at a time, and
  its small ones wait behind them.
- A stranger who opens many connections can take idle seats from an agent
  with more than that many. The agent's client connects again.
- Many machines with many tokens can still fill the server. The limits of the
  proxy in front are for that.

## What happened

The build before (`0d45f82`) and after, in turn, on a four-core machine with
the clients on it. Medians; the method and every row are in
[BENCHMARKS](../benchmarks/server.md#a-crowd-at-the-door).

| | Before | After |
|---|---:|---:|
| `nav` a second, 256 connections | 7,062 | 13,228 |
| One agent's call beside another on 500 connections | 306 ms | 1.7 ms |
| One agent's call beside 60 strangers | 79 ms | 5.7 ms |
| Memory with those strangers, at its peak | 3,014 MB | 14 MB |
| Memory kept for each call | 384 bytes | 102 bytes |
| Of 64 calls in flight at `SIGTERM`, answered | 0 | 64 |

The answers are the same bytes as before, but for their receipts.

Two independent readings found eight more faults, among them two that this
change had made: a connection shown out while it waited kept its thread for
five seconds, and a restart had gone back to checking the whole log. One had
been there all along, and one agent could stop the server with it: 250
requests of a megabyte took more than 6 GB. They now take 0.4.
