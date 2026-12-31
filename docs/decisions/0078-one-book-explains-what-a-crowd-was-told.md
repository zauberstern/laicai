# 0078: One book has to explain what a crowd was told

Status: accepted (2026-12-31), and built.

The simulator runs the gateway in one thread and breaks everything around it. It
does not run what lies between a socket and the gateway: the queue, a sync that many
answers share, replicas, starting again after a kill. Tests of those asked one
thing after another, and looked for the faults somebody had thought of.

Holt (2026, <https://arxiv.org/abs/2612.15270>) has the workload check itself.

## Decision

[A test](../../crates/laicai/tests/crowd.rs) starts the real binary. Six agents and
four reviewers of two clients ask as fast as they are answered, for the same
few securities and proposals, and the server is killed every third of a second. Afterwards a
search looks for one order of all calls in which
[a model of 100 lines](../../crates/laicai/tests/crowd/model.rs) would have given the same
answers. A call that was cut off may have happened or not, but not after the
server had died. The log is held against the same
answers, and has to have every decision that a reviewer was told of.

It runs with files, with settled history in files of its own, and with two machines of
which one is lost at each death. A server without files has to be found out, and
is. `scripts/crowd_gates.py` plants two defects, an approval confirmed before it is on
the disk and an answer sent before the second machine has it, and both are found.

## What was not taken from the paper

It proves its server by machine as well. There is no such tool for a threaded
server in Rust, so this tests, and says nothing of what did not happen in a run.

## What it does not show

A killed process loses nothing that it gave to the operating system. So a missing sync is
not found here, unless the machine is lost with it. The simulator's disk finds that.

## What would change our minds

A defect found in the field in this part of the server that a night of the crowd
does not find.
