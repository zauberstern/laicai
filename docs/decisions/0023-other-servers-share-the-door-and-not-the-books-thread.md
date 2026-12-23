# 0023: Other servers share the door and not the books' thread

Status: accepted (2026-12-23)

`laicai proxy` stood in front of one server for one agent and passed on
whatever was pinned. An office runs several servers for several agents,
and for some tools the question is not whether the definition is the
approved one but whether this call should be made.

**The same door.** `serve --servers` puts them behind the address the
books are served at. An agent keeps one token, a reviewer one queue, an
auditor one log, and what is known in one place is used in the other: a
revoked token opens no vendor, a client's name does not go out in an
argument, and a booking proposed after a vendor spoke says so. A gateway
of its own would have had to learn all of that again.

**Two visits.** The books have one writer, and a vendor may take a
minute. So a call goes to the books to be decided and logged, then to the
vendor from the connection that asked, then to the books again with the
answer. Everyone else is served in between. It also gives the log
something it lacked: a call that was sent and never answered.

**Rules beside the pins, and not in Cedar.** The policy speaks of the
tools laicai knows. A vendor's tools are names in a file, approved one by
one, and what may be done with each is decided by whoever reads its
definition, at that moment. Two rules are enough: `allow` and `review`.
What is left out is denied. The capability has a word in it too: one that
does not say `servers` opens laicai's own tools and nothing else.

**A release is for a call and not for a tool.** The person sees the
arguments, and lets those arguments go, once. The agent then repeats the
call, so the answer goes to whoever asked, over a connection that is
there to take it.

**Commands only.** Servers are child processes spoken to over stdio, as
before. Remote ones would need laicai to open connections and hold
other people's credentials. A bridge does that, in a process of its own.

What this costs: one vendor answers one call at a time. Rules and pins are
read at the start. Held calls do not outlive the process, unlike bookings:
no money waits on them, and asking again is cheap.
