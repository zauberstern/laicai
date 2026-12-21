# 0008: Gates prove they can fail

Status: accepted (2026-12-21)

`scripts/gates.py` plants a defect for each gate, expects the gate to
object, and removes the defect: a float in a test, a forbidden edge
between crates, an accounting rule deleted from the gate. CI runs it.

A check that has never been seen to fail is a belief. The no-floats lint
could be disabled by a refactor of the lint table; the simulator could
stop exercising dividends. Neither would turn anything red. This does.

The same thought is behind `scripts/hooks/gate-lock.sh`: a coding agent
may not edit the files that define green in order to reach it.

Cost: about a minute of CI, and the script has to be updated when a rule
it deletes moves. It says so when that happens.
