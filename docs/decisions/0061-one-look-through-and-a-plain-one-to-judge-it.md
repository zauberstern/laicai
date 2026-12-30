# 0061: One look-through, and a plain one to judge it

Status: accepted (2026-12-30), and built. Takes the place of
[0001](0001-two-kernels-for-many-portfolios.md).

laicai had five ways to look through a portfolio: one for each thread
(`lens::many`), one for vectors (`lens::batch`), a dense one for both, one that
touches only what it reaches, and one written down as the definition says it.
We compiled all crates as one program and asked the compiler what `laicai` can
reach. It reached the last two, and asked the wrong one: every answer about
exposure came from the plain one, which had been written for the tests. Our
published 976 million leaves a second were those of a kernel nobody ran.

## Decision

- `Graph::exposure` answers, in the gateway and in the view that is kept.
- `view::compute_cell`, the definition, judges it in the tests and in the
  simulator, and answers nobody.
- The other three are gone, and so is a walk over the graph for any semiring,
  which only its tests used.

One portfolio of 21,381 leaves, on a shared virtual machine with four Xeon cores:

| | Time |
|---|---:|
| Before, one leaf at a time into a tree | 1.23 ms |
| Now | 0.21 ms |
| Of that, the sum itself | 0.11 ms |
| The dense kernel that nobody ran | 0.09 ms |

## What it costs

- Ten thousand portfolios at once go on one core, unless whoever has them
  starts the threads. No command of laicai has ten thousand at once. If one
  does, `lens::many` was 65 lines and is in the history.
- The dense kernel is a fifth quicker where a portfolio holds most of its
  market, and far slower where it holds little of it.

## What would change our minds

A command that looks through many portfolios in one go, and is waited for.
