# 0014: Other people's tools are pinned before they are shown

Status: accepted (2026-12-21)

An agent rarely talks to one MCP server. Beside laicai there will be a
market-data vendor's, a CRM's, something a colleague wrote on a Friday.
Each of those hands the model text to read: tool names, descriptions,
schemas. A model tends to do what a description says, and the server
that wrote the description can change it after everyone has stopped
looking. laicai's own definitions are compiled in and pinned. Nobody
else's are.

`laicai proxy` stands in front of such a server. An operator runs
`laicai proxy --pin -- <server>` once, reads what comes back, and keeps
the pins of the tools they approve: one digest per tool, over its whole
definition. From then on:

- A tool is listed for the agent only while its definition matches its
  pin to the byte. A changed one is withheld, and the change is an entry
  in the log. A new one is withheld until someone pins it.
- A tool that is not listed cannot be called. The call never reaches
  the vendor.
- Every answer goes on the same kind of signed log as laicai's own, with
  a receipt, before the agent has it. What was the vendor's server
  saying on the day the agent quoted it? The archive knows.
- The scrubber reads every answer. One holding a string the operator
  marked sensitive is refused.

Why a digest per tool, when laicai pins its own listing as one: a vendor
with forty tools changes one, and thirty-nine should keep working.

What it does not do, on purpose. It does not vet what an approved tool
returns; that text is exactly as trustworthy as the vendor, and the
instructions the proxy gives the model say so. It passes on tools and
nothing else: no prompts, no resources, no sampling, each of which is
another way for a server to put words in a model's context, and none of
which we have a pin for yet. It answers the handshake itself, so the
vendor's own `instructions` never reach the model either.

It serves one agent over stdio and runs the vendor as a child process.
A vendor that says nothing for a minute ends the session. Several vendors
and several agents are [0023](0023-other-servers-share-the-door-and-not-the-books-thread.md).

Related: MCPSecBench's tool poisoning, tool shadowing and rug pull
(<https://arxiv.org/abs/2508.13220>), which is where this list of what
a server can do to its clients comes from.
