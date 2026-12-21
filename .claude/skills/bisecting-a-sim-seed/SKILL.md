---
name: bisecting-a-sim-seed
description: Use when the deterministic simulator (laicai sim, or the laicai-sim tests) reports a violation for a seed. Turns the seed into a minimal reproduction and a regression test before any fix.
---

# Bisecting a simulator seed

The simulator is a pure function of its seed, so a failure is a
reproduction, not a flake.

1. **Replay it.** `cargo run --release -p laicai -- sim --seed <n>`.
   Confirm the same violation prints. If it does not, determinism is
   broken, and that is the bug to fix first (look for wall clocks,
   unordered maps, or randomness not drawn from the seeded generator).
2. **Shrink the ticks.** Halve `--ticks` until the violation disappears,
   then step back up. The last tick is now the one that breaks things.
3. **Read the story.** Print the action chosen on the last few ticks.
   Name the invariant from `docs/INVARIANTS.md` that broke.
4. **Write the regression test** in the crate that owns the invariant,
   reproducing just those steps without the simulator. Watch it fail.
5. **Fix, then** run the test, the original seed, and
   `laicai sim --seeds 1000`.
