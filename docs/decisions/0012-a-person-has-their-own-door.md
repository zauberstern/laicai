# 0012: A person has their own door

Status: accepted (2026-12-21)

Agents propose and people post. Over stdio the host program held the
gateway and could call `decide` itself. Over HTTP there was no host
program in that sense, and so no way for anyone to post anything: every
reservation an agent made would simply lapse.

Reviewers now have a capability of their own. `laicai token --reviewer
ben --cell 1` signs a grant with a bit no tool has and no list of tools
can produce. `/review` hears only such grants: `GET` lists what waits in
the reviewer's cell, with who proposed it, where the gate routed it and
why; `POST` approves or declines one reservation. `/mcp` turns the same
token away, and `/review` turns an agent's away.

The policy is asked exactly as before. A reviewer's token gets a person
to the question; whether they may post this booking, in this cell, having
read it or not, is still Cedar's answer. A decision must state all three
of its fields. `reviewed` in particular has no default: it is the
reviewer's statement, and the server will not make it for them.

Every decision goes into the signed log with the reviewer's login:
posted, declined, and also denied, which is the one an auditor will ask
about.

Cost and limits:

- One token, one cell. An adviser with six clients holds six tokens. This
  is the same rule agents live under.
- The login in a token is whatever the issuer wrote. laicai does not
  authenticate people; it trusts the operator's issuer to have done so.
  Whoever can mint tokens can mint a reviewer.
- A reviewer's token in an agent's hands is self-approval with an extra
  step, and nothing here can tell. The two kinds of token exist so that
  they can be kept in two places: the agent's configuration, and the
  review screen's backend.
- Reservations waiting for review live in memory. A restart keeps them
  in the book, where they lapse on time and post nothing, but the review
  queue forgets them and the agent has to propose again.
