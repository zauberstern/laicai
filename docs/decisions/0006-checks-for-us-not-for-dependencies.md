# 0006: Overflow checks for our arithmetic, not for dependencies

Status: accepted (2026-12-21)

Release builds keep `overflow-checks = true` for the workspace's own
crates and switch it off for dependencies.

A ledger that wraps on overflow is worse than one that stops, so our
arithmetic is checked in release. The same flag applied to the elliptic
curve and hash crates bought nothing: they are written with explicit
wrapping operations where wrapping is meant, and tested without the flag.
It cost a great deal. Signing a tree head took 42 µs with it and 12 µs
without.

Would change if: a dependency we rely on for money arithmetic, as opposed
to cryptography, appeared. It would be brought inside the check.
