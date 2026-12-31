# 0072: Judges that share nothing with what they judge

Status: accepted (2026-12-31), and built (`scripts/campaign`).

laicai has thousands of tests, a simulator, proofs and planted defects. All of it
is Rust, in this repository, and mostly by whoever wrote the code. A rule
misread once is misread twice, and both agree.

## Decision

**The binary is held to second tellings in another language.** Each is written from
the manual and the invariants and not from the code, or hands the question to a
solver by somebody else. They see files in and lines out.

**Every judge is judged.** Small defects are switched on in a copy of laicai, and
what a judge does not notice is listed. A judge without that list says nothing.

**It is not a gate.** It needs Python with SciPy and says more the longer it
runs. `make verify` stays what it is.

The plan, what it found and what it does not cover:
[design/0007](../design/0007-the-campaign.md).
