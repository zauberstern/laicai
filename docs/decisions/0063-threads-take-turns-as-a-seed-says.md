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
seed says who is next. A test runs in several hundred such orders. One that
fails prints what replays it.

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
- A wait with a time limit never runs out. What happens at the limit is tested
  with the real clock, as before.
- It is a sample, and no proof.

## What it costs

A development dependency of two crates, `shuttle`, and `stacker` in one test.
Nothing of either is in the binary.
