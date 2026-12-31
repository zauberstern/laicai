# 0073: Some things have one door

Status: accepted (2026-12-31), and built.

`scripts/arch.py` stops one crate from using another it should know nothing of.
Inside a crate nothing did that. An edit could have posted a booking from a tool that
only reads, or read the clock where the simulator cannot set it, and whether a test
noticed was luck.

Constraint Decay (2026, <https://arxiv.org/abs/2605.06445>) measured agents that write
backends: the more rules of structure they are given, the more of them are
broken, while the program still seems to work. Most of laicai is written
by such agents.

## Decision

[A test](../../crates/laicai-sim/tests/doors.rs) lists twelve things, the files that
may do them, and why. It prints the reason where somebody else does one. It also
fails if a door is no longer used, since the code is then spelled some other way.

It compares text. That a call goes round it under another name is possible,
and a reviewer has to see that. A compiler plugin would see it too, and would need a
nightly compiler for every build.

A rule belongs there if breaking it leaves the other tests green. Rules of
taste do not.

## What would change our minds

A door that is widened every month. Then the rule is wrong, not the code.
