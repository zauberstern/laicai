# 0007 · A campaign of tests: judges that share nothing with laicai

*Status: built and run, in `scripts/campaign`. Why it exists is
[decision 0072](../decisions/0072-judges-that-share-nothing.md).*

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

(results follow)
