# 0063: Threads take turns as a seed says

Status: accepted (2026-12-31), and built (`threads.rs` in `laicai-market` and
in `laicai`).

The simulator replays everything except threads. The two threads of a market,
the pool that works several instruments, and the server's queue were tested by
running them and hoping that the operating system would try the bad order.

## Decision

**In their unit tests these threads run under Shuttle.** `threads.rs` is the
standard library in the program, and in tests [Shuttle](https://github.com/awslabs/shuttle)'s
copy of it: one thread runs at a time, and at every lock, message and wait a
seed says who is next. A test runs in 300 to 3,000 such orders, and one that
fails prints what replays it. The test of a server that answers over HTTP is slow
and runs in twenty. Three tests of the queue and the seating run in one, because
no two threads meet in them.

**The time is drawn too.** In the tests of the server a clock goes on by up to half
a millisecond each time somebody looks at it. With the real clock, a busy
machine made one of these tests fail that had nothing wrong with it.

**The orders are drawn by weight.** A plain random walk seldom lets one thread
run far while another stands still. Zhao and others (*Selectively Uniform
Concurrency Testing*, ASPLOS 2025) weigh each thread by what it has still to
do. Shuttle's `UrwRandomScheduler` is the uniform walk from that paper, without
its choice of which events matter.

Batches, loads and queues are a few entries long in these tests, so that full
and empty happen within a few steps.

## What it found

No fault in the code that was there. Twelve defects were planted: a wake-up
left out, a notice given before what it is about, a load sent twice, a wait
that asks only once. Ten were caught at once, and two after a test was added
for each.

## What it does not do

- It runs every atomic as if it were the strictest kind. A `Relaxed` that
  should be more is not found.
- Shuttle never lets a wait with a time limit run out. In tests such a wait looks
  at the drawn clock each time it is its turn, so whether a wake-up reaches it is
  not tested.
- It is a sample, and no proof.

## What it costs

`shuttle`, a development dependency of `laicai` and `laicai-market`. Two tests of the server also
use `stacker`, which the policy engine brings along anyway. Nothing of Shuttle is
in the binary.
