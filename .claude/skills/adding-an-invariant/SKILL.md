---
name: adding-an-invariant
description: Use when adding or changing an accounting rule, policy rule or any promise in docs/INVARIANTS.md. Walks through writing the failing test, the rule, the simulator check and the mutation check that proves the test can fail.
---

# Adding an invariant

A rule nobody has seen fail is a rule nobody has tested.

1. **Write the promise down first.** Add it to `docs/INVARIANTS.md` in
   the right section: a bold one-sentence statement, then the tests that
   will hold it. Star it if the simulator will check it every tick.
2. **Write the failing test.** In the owning crate's `tests/`, named as a
   sentence. Run it and watch it fail for the reason you expect, not a
   compile error.
3. **Implement the rule** in the smallest place that owns the knowledge.
   Accounting rules live in `laicai-gate`, access rules in
   `policies/default.cedar`, storage rules in `laicai-book`.
4. **Teach the simulator.** If the situation can arise from agent
   behaviour, add an action to `crates/laicai-sim/src/run.rs` that
   provokes it and a check that it never succeeds.
5. **Prove the test can fail.** Comment out the rule, run the unit test
   and `laicai sim --seeds 50`. Both must fail. Restore the rule.
6. **Run the loop**: fmt, clippy, test, `sim --seeds 200`.
