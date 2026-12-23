---
name: finishing-a-change
description: Use when a change to laicai seems done, before committing the last of it, opening a pull request, or telling anyone it works. Also when merging main into a branch while other branches are in flight.
---

# Finishing a change

Tests passing is where this starts. The defects outsiders found in laicai
all sat behind passing tests: a feature only tests could reach, a restart
nobody tried, a claim nobody ran.

1. **Use it through the binary.** Build `laicai` and make the new
   behaviour happen from the command line or over `serve`, with
   `--office examples/office.json` rather than the demo's built-in world.
   If it keeps state, stop the process, start it again and look. Save the
   command and its output for step 5.
2. **Run the gates.** `make quick` while working. `make verify` once at the
   end if the change touches book, gate, flow, seal or wire; it takes the
   tree apart in places, so commit first.
3. **Get a review from someone who did not write it.** Give a fresh agent
   `git diff origin/main...HEAD` and one sentence on what the change
   claims. Leave out your reasoning. Each finding is a claim to check:
   write the failing test, fix it if the test fails, drop it if not. Repeat
   until a round finds nothing true.
4. **Merge main** (`git fetch origin main && git merge origin/main`), then
   run `make quick` again. Two branches that each pass can fail together.
   Decisions are numbered at this point: if main has taken your number,
   take the next one and fix the links to it.
5. **Open the pull request** with the template. "How you know it works"
   holds the command from step 1 and what it printed, and says what was
   not checked. If the change makes a sentence in the README, CHANGELOG or
   `docs/INVARIANTS.md` untrue, that sentence changes here too.
