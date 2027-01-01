# 0067: An instrument has two threads at the most

Status: accepted (2026-12-31). Nothing was built.

One instrument has one thread that matches and one that books
([0062](0062-the-matcher-runs-ahead-of-the-ledger.md)). Two papers say how to use
more. DORADD (Liu and others, PPoPP 2025) runs requests at once if they touch
different things, and still ends as if they had come one by one. But every
order moves money through one of two escrow accounts, so by that rule all of them
wait in one line. Groundhog (Ramseyer and Mazières, 2024) takes away that line:
sums do not care about their order.

## What a measurement said

A throwaway version gave each of two or three ledger threads a copy of the book
and the orders of its own traders. It had every advantage. Nobody joined the
copies into one book at the end, and what each escrow account held after each
transfer was not kept. Five million orders of one day, nanoseconds each,
medians of six rounds in turn:

| Threads | S&P | gold |
|---|---:|---:|
| 1 | 285 | 278 |
| 2, as it is | 254 | 254 |
| 3 | 207 | 217 |
| 4 | 210 | 230 |
| 2, with a ledger that does nothing | 171 | 191 |

Compared round by round, a third thread made it 1.26 and 1.16 times as fast
(medians of the six ratios), and a fourth added nothing.
Even a ledger that costs nothing would win only 1.3 to 1.5 times, because then
the thread that matches is what everybody waits for.

## Decision

**No third thread.** What the trial left out is what the book is for. Every movement
says what its account held before it, escrow included, and the digest covers
all of them in one sequence. To put that together again would cost some of the
gain. And the third thread is one that another instrument does not get.

## What would change our minds

- A matching thread that does half as much for each order. Then a ledger
  in parts could win up to twice.
- A machine with many more cores than instruments that are busy. This was
  measured on four cores.
