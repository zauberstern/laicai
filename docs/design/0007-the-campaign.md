# 0007 · A campaign of tests: judges that share nothing with laicai

*Status: built and run, in `scripts/campaign`. Why it exists is
[decision 0083](../decisions/0083-judges-that-share-nothing.md).*

laicai's tests are written by whoever wrote the code, in the same language and
often on the same day. If a rule was misread once it was misread twice, and the test
says yes. So this page asks: who would notice?

## The plan

It was written down before any of it ran. Five questions, each with its own kind of
evidence:

1. **Is the answer right?** Ask somebody else. A second telling of the rules in
   another language, or a solver that has never heard of laicai.
2. **Does it stay right when the power goes?** Kill the process at random moments,
   start it again, and hold it to what it had already said.
3. **What if the file is damaged?** Spoil it in a hundred ways. laicai may refuse. It may
   not crash or hang, and the journal it leaves behind has to open again.
4. **Would the tests notice a mistake?** Make small ones on purpose and see.
5. **Is it proven where it can be?** For the few lines on which everything rests, no
   example is enough.

Every judge sees the binary as you do: files in, lines out. A case has a number,
and the same number makes the same files, so what went wrong once can be looked
at again. Only how far a process got before it was killed is up to the machine.

## The judges

| | What laicai is asked | Who judges |
|---|---|---|
| `market` | A day of 300 orders, killed several times on the way | A second telling in Python, order by order: trades, both queues, every purse, after every kill |
| `net` | The most debt that can go, whose first cent does how much, whom to lend to | HiGHS, SciPy's linear solver |
| `odds` | Which prices contradict what the venue says | HiGHS |
| `deleverage` | Who gives up what, by both rules, account by account | HiGHS |
| `pay` | A day of payments that wait for each other, killed on the way | The answers booked again: nobody has less than nothing, what is kept back stays, and the day ends as if nobody had killed it |
| `owners` | Who owns a quarter, and who controls whom | A table of equations, and going round until nothing changes |
| `drafts` | A letter with some figures on the wrong day, through the server, and after a restart | Which figure was given for which day |
| `hostile` | 17 commands with a spoiled file each | It may answer or refuse, and nothing else |

```sh
cargo build --release
python3 scripts/campaign/run.py --minutes 5              # needs numpy and scipy
python3 scripts/campaign/run.py --only net --seed 1234 --cases 1
```

## What came of it

**One mistake, on the first evening.** The judge of `drafts` read "on the tenth and the
twentieth it returned 4 % and 5 %" as people do, and laicai marked it, because it took the two dates
for a period. A line in [decision 0082](../decisions/0082-a-figure-belongs-to-its-day.md)
says what it does now. No other judge has caught laicai so far.

**On the code of this release:** 926 fresh cases for each of the eight judges, 7,408 in all,
and none wrong. Before that over 12,000 on the code while it was being written.

**Four readers found what no judge asked.** Each was new to the code, and some
wrote a model of their own and ran it against laicai on thousands of made-up cases. They found
statements that count twice, a year put on the wrong date, a sum of payments
marked beside the quarter it fell in, and more of the kind. Each is mended, with a test.
A judge knows only the questions its writer had.

**The judges are good, and not all-seeing.** `scripts/campaign/judges.py` spoils laicai in one
place at a time and asks each judge again:

| Judge | Spoiled places its 40 cases walk past | Noticed |
|---|---:|---:|
| `market` | 225 | 169 |
| `net` | 211 | 155 |
| `odds` | 44 | 32 |
| `deleverage` | 30 | 23 |
| `pay` | 202 | 134 |
| `owners` | 67 | 41 |
| `drafts` | 255 | 146 |

What they miss is mostly what no answer can show: a slower way to the same
result, what a journal does only when it is torn, the wording of the help. Asking also
found a hole in the judges themselves. A laicai that never
answered kept them waiting for ever. Now they give up after half a minute, and count it as
wrong.

**The tests we had** caught 550 of 634 defects planted in the files that
papers six to ten touched. We read those of the other 84 that were in new code and wrote tests
for the six that could have told somebody something untrue. The rest choose
a faster way to the same answer, guard what cannot happen, or are in older code.

## What it does not cover

- The judges were written by whoever wrote laicai. They share no code, but a
  rule misread in the same way twice would pass.
- Made-up days are small: 300 orders, a few dozen debts. Large ones are what the
  [races](../BENCHMARKS.md) are for, where other engines have to agree on every trade.
- Killing a process is not cutting the power. What the disk had not written is still in
  the machine's memory.
- `drafts` checks dates, and its letters are plain.
