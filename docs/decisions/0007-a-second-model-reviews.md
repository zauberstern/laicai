# 0007: A second model reviews what the first one wrote

Status: accepted (2026-12-21)

`scripts/ai/critic.sh` pipes source to a different model, from a
different vendor, that has not seen the author's reasoning, and asks for
concrete defects only. Each finding is treated as a claim: a failing test
is written first, and the finding is fixed only if the test fails.

A reviewer who shares the author's blind spots finds the author's
mistakes at the author's rate. The first pass over this repository found
eleven real defects that the tests, the simulator and one security review
had all passed over, among them a dividend whose tax was in another
currency, a plain transfer filed under another transfer's accounts, and
three ways to abort the process with a number at the edge of `i128`. It
also raised points that were not defects, which is why the test comes
before the fix.

Cost: the code leaves the machine. Only source goes; nothing a client
could own ever does, because there is none in the repository.

Would change if: the hit rate fell to noise. It is measured each round.
