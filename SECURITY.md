# Security

laicai exists to stop agents from doing things they should not with
money. If you find a way around that, we very much want to hear it, and
we would rather hear it privately first.

## Reporting

Use GitHub's [private vulnerability reporting](https://github.com/zauberstern/laicai/security/advisories/new)
for this repository. Please include the commit, what you did, what
happened, and what you expected. A failing test or simulator seed is the
best possible report.

We will acknowledge within three working days, agree a timeline with you,
and credit you in the advisory unless you prefer otherwise.

## What counts

Anything that breaks a promise in [`docs/INVARIANTS.md`](docs/INVARIANTS.md):
value created or destroyed, a post without a second person, untrusted
text steering a booking unreviewed, one client's data reaching another's
agent, a receipt that verifies for something not served, a log rewritten
undetected, a crash that invents or loses an acknowledged command. Also
panics or unbounded resource use triggered by input.

[`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) lists what is out of scope,
and [`docs/AUDIT.md`](docs/AUDIT.md) says where we would start.

## Supported versions

The latest release and `main`. Before 1.0, a fix comes as a new release and
is not carried back to older ones.
