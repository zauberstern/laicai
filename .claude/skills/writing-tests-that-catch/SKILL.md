---
name: writing-tests-that-catch
description: Use when asked to add tests, raise coverage or find what the tests miss in laicai. Plants small defects, shows which ones nothing catches, and pays a new test only for catching one of them.
---

# Writing tests that catch

A model asked for more tests writes tests that pass. Told which defects its
last ones caught and which they missed, it writes tests that fail when they
should. Five runs on seven files: 19.6 new defects caught when told, 6.6
when asked again, for fewer tokens.

1. **Survey.** `scripts/defects.py survey` builds one copy of laicai with a
   defect at every one-line `if`, and lists those no test catches. About
   forty minutes; the result stays in `target/defects`. Do it again after
   merging main.
2. **Draft.** Pick a few files in one crate. Read them and write a test
   file from what the code promises, before looking at the list. It finds
   about half, and the names come out as rules rather than line numbers.
3. **Score.** `scripts/defects.py score crates/<crate>/tests/<file>.rs`.
   It prints what the file earned and what is still missed.
4. **Second round,** with that output in hand. Then score again.
5. **Prune.** Take out each test that earned nothing.
6. **Read every test that is left.** The score can be had without testing
   anything. Take out a test that
   - pins a digest, a size or a layout to what today's code happens to give;
   - looks into `Debug` output or at private state;
   - would also fail after a change that keeps every promise.
7. **Leave some.** A defect that changes nothing anyone can see is not a
   gap. Do not bend the code to make it visible.

A test the real code fails is worth more than any score: check it by hand,
because it may be a bug. The first five runs found one, an amount of
`2000 EUR` taken for a year and never checked.
