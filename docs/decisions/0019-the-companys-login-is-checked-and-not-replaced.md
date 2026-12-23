# 0019: The company's login is checked, and not replaced

Status: accepted (2026-12-23)

A capability says who may do what for whom until when, and an office had
to hand one to every agent and every reviewer. It already had a system
that knows those people and closes their accounts when they leave.

**A resource server, and no more.** The MCP specification of 2026-07-28
has the server check access tokens and point at whoever issues them.
laicai does that. It does not issue tokens, register clients or show a
login page. Capabilities stay: they need no provider, and the demo, the
tests and a single agent over stdio use nothing else.

**A login becomes a grant.** The rules turn a token into the same grant a
capability carries, so the policy, the log and the list of revoked holders
apply without knowing the difference. Matching is by exact claims. There
are no wildcards, and a rule without a condition is refused.

**One token, one side of the desk.** With capabilities the agent and its
reviewer held different things by construction. With a login they may be
the same person's, and an agent holds the token it works with. If that
token could also review, the agent could approve what it proposed. So a
token that any rule gives a tool is refused at the review door. The usual
way to tell the two apart is the client the token was issued to.

**Keys come as a file.** Fetching them would make this the first
connection laicai opens, with a TLS stack to open it, and would put the
provider's uptime in the path of an answer. A line of cron does it as
well. When the file cannot be read, company tokens are refused and
capabilities go on working.

**`ring` checks RSA and P-256.** Entra signs with RS256 and nothing else.
The `rsa` crate carries an open advisory (RUSTSEC-2023-0071) about its use
of private keys; we would not use any, and would have to explain that to
every scanner. `ring` is C and assembly in part, which `forbid(unsafe)` in
our own crates does not reach. That is the price of this one.

What this costs: no introspection, so a closed account keeps its token
until it expires, unless its holder is put on
the revoked list. Changing the rules takes a restart.
