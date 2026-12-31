# A payment house, raced

Four programs get the same payments and the same money, and have to say the
same: which payments settle, and with which one each did. Payments of one
payer go in the sequence they were given, and nobody is lent anything.

| | Commit | Licence | |
|---|---|---|---|
| laicai | this one | Apache-2.0 | |
| [unjam](https://github.com/Fipsicipsi/unjam) | `7dab9bb` | MIT | Rust. Answers which payments of a queue settle together, and keeps no accounts |
| [tidelock](https://github.com/iMaNno7/tidelock) | `db50e64` | MIT | Go and C#; the Go one runs here. An engine with accounts, queues and a search every so many payments |
| [gridlock](https://github.com/vantacorehq/gridlock) | `7ae03a1` | MIT | Rust. An engine that searches for the settlement worth the most by branch and bound |

```sh
python3 scripts/real/payday.py fetch <dir>       # twenty days
python3 scripts/race-paying/run.py build <dir>
python3 scripts/race-paying/run.py race <dir>    # needs a machine with nothing else to do
python3 scripts/race-paying/run.py report <dir>
```

**One question.** All payments of a day wait, everybody has half of the
least with which the day settles whole, and what can settle together does.
Timed is the way from payments in memory to the answer, eleven times, the
first not counted; gridlock, which mostly gives up, once. tidelock cannot be asked this alone: it takes the payments
in one by one, settles those there is money for, and searches once at the
end. That gives the same answer, and both its whole time and that of its
search are kept.

**A day.** The payments come one after the other, and after each whatever
can settle does. tidelock searches after every payment (`cycleEvery` 1).
unjam keeps nothing between two questions, so `src/main.rs` keeps the
balances and the queue for it and asks again when a payment can have set
something free. A program has 30 s for a day.
Three rounds, taking turns; one that took more than five seconds, or did not
get through, is not asked again.

Rules, written before any of the twenty days was run:

- The days are the twenty of `payday.py`, drawn by a seeded generator. The
  drivers were tried on 1 and 2 June 2025, which count for nothing.
- Every program that gets through has to give the same answer to the last
  payment, or the race stops.
- Reading files and commands is not timed for anybody. laicai's time has the
  double-entry book and its journal in it, in memory, and a proof of every
  release. The others keep a balance for each party. tidelock also writes its
  record of events, in memory.
- Nothing is written to the disk by anybody, so this says nothing about how
  fast any of them is when it has to survive a crash.
- A figure is the middle one of the days, with the least and most.

**Run three times.** After the first race a review found that unjam was asked too
often: also where nothing could have changed. That was our driver's doing and
not unjam's. It was mended, and laicai, unjam and tidelock ran all twenty
days again, taking turns as before.
A third race of all four, on 31 December 2026 with commit b29b59b, gave the
figures that are published now, and they are close to the second.
In all of them every program that got through a day gave the same answer.
