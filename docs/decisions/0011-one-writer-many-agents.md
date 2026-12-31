# 0011: One writer, many agents, and no TLS of our own

Status: accepted (2026-12-21). *Since
[0058](0058-nobody-at-the-door-keeps-the-others-out.md) each agent has a
queue of its own, what is too much waits and then gets a 429, and a flush
shares one signature as well. Since
[0065](0065-the-books-go-on-while-the-disk-syncs.md) a second thread has the
disk, and the one with the books answers on during a sync.*

`laicai serve --listen` serves any number of agents over HTTP. Each
presents its capability as a bearer token and gets its own session: its
grant, and the figures it has been served. The ledger, the log and the
vault are shared, and exactly one thread touches them.

One writer is why the log is one history and why the simulator can
replay a run. It also costs less than it sounds. A call takes tens of
microseconds, so one core answers tens of thousands a second, and a
wealth manager's agents do not ask that much. Connections are threads
that only read and write; requests cross one bounded queue; when it is
full the next request gets a 503 at once.

The disk is slower than the books by a factor of a hundred or so: an
answer takes microseconds and a sync takes milliseconds. Synced one at a
time, the server managed some 350 requests a second however many agents
were asking. So the writer answers whatever is waiting, syncs once for
the lot, and only then lets the replies go. A lone agent waits for one
sync as before; two hundred and fifty-six of them wait for one between
them, and were served about 17,800 requests a second on a laptop. No
reply leaves before its record is on disk. That promise is the same;
it is now kept in batches.

The HTTP is HTTP/1.1, read by a parser of our own that takes a request
line, a few headers and a body of declared length, and refuses the rest.
MCP's streamable transport needs no more. HTTP/2 would bring an async
runtime into a codebase whose central property is that it runs the same
way twice.

We do not terminate TLS. A TLS stack is a large dependency with its own
release cadence and its own CVEs, and every deployment that would expose
this already has something in front that does the job. So the server
binds to loopback, and refuses any other address unless started with
`--behind-proxy`, which is the operator saying that something else
holds the certificate.

Requests carrying an `Origin` header are refused. Agents are not
browsers, and a web page reaching a local port is how DNS rebinding
works. This holds for `/review` too: a review screen in a browser talks
to its own backend, and the backend talks to laicai.

What would change this: measured demand for more than one core's worth
of calls, which is decision 0001's territory at the level of cells, or a
deployment that genuinely cannot put a proxy in front.
