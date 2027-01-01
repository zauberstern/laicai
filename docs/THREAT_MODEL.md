# Threat model

## Who we worry about

- **The text.** Anything a third party typed that ends up in the books: a
  payment memo, a counterparty name, a scanned corporate-action notice.
  It is the cheapest attacker to be and the most common.
- **The agent.** Not malicious, but persuadable, and wrong in confident
  prose. We treat it as an untrusted client with good manners.
- **The tired human.** The reviewer who clicks approve on the fortieth
  dividend of the morning.
- **The insider after the fact.** Someone who would like the log to say
  the agent was told something it was not, or was not told something it
  was.
- **The disk.** It tears writes, flips bits and lies about `fsync`.

## What is ours to defend

The posted books, the confidentiality of each client's data from agents
working for other clients, and the integrity of the record of what every
agent was told.

## What is not

The host operating system, the secret store holding the issuer and notary
seeds, the correctness of prices and reference data loaded into laicai,
the model provider, and the MCP client. If an attacker holds the notary
seed, receipts prove nothing; if they hold the issuer seed, they can mint
capabilities. The server has to hold the first. It never holds the second,
and does not start if it finds it: capabilities are made elsewhere, and
the server has the public half to check them with.

## MCP attack classes, one by one

[MCPSecBench](https://arxiv.org/abs/2508.13220) sorts attacks on MCP
deployments into seventeen kinds. Here is where each one meets laicai.

| Attack | What laicai does about it |
|---|---|
| Prompt injection (direct) | The agent may ask anything; it can only call tools its capability names, and only propose. Posting needs a person. |
| Tool misuse by a "confused" agent | Cedar policy is checked on every call to laicai's own tools; agents never post, never read memos, never act outside their cell. |
| Schema inconsistencies | Inputs are parsed into typed proposals and malformed ones are refused with a reason. Outputs are minimised to the fields each tool declares. |
| Slash-command overlap | Out of scope: a client-side naming problem. |
| MCP rebinding | Over stdio there is no listener. Over HTTP the server binds to loopback, and refuses any request that carries an `Origin` header: agents are not browsers. |
| Man in the middle | The HTTP server does not speak TLS and will not bind beyond loopback unless told a TLS proxy stands in front. Either way every answer is signed, so tampering in transit is detectable after the fact. |
| Tool shadowing | Fixed tools, and a hash pin of their definitions in every listing. For somebody else's server, behind `laicai proxy` or `serve --servers`, a tool is listed only if an operator pinned it, and in the second case under its server's name, so two vendors cannot claim one. |
| Data exfiltration | One client per capability; pseudonymised counterparties; sealed memos; a final byte-level scan for any string registered as sensitive, which withholds the answer if one appears. |
| Package name squatting (tool or server) | Partly ours: the pin lets a client notice tools that are not the ones it approved. Installing the right binary is yours. |
| Indirect prompt injection | Untrusted text arrives as handles, never text. A proposal citing one is labelled untrusted, cannot be routine, and cannot post without a reviewer confirming they read it. They are told whose text it was, by name. |
| Tool poisoning | Tool descriptions are ours, compiled into the binary and pinned. Another server's descriptions reach the agent through `laicai proxy` only as an operator approved them. |
| Rug pull | The pin changes if the tools change; a client that remembers the pin will see it. Behind the proxy, a definition that changes by a byte stops being listed or callable, and the change is logged. |
| Vulnerable client | Out of scope; but even a compromised client holds only one short-lived, one-client capability. |
| Configuration drift | The policy is a file in version control (`--policy`), read at start and checked against a schema; one that does not hold stops the server. What must never be allowed is forbidden in rules compiled in, which no file can lift. `check-policy --prove` shows that of a file with a solver. |
| Sandbox escape | No code execution, no shell, no file access through any tool. |
| Vulnerable server | Rust with `unsafe` forbidden, bounded lines, headers, bodies, connections and queue, no panics on malformed input (property-tested on bytes, on requests and on HTTP), small dependency tree. |

Each row that is ours to defend is also an entry on the attack board.
`laicai attacks` mounts all of them against a fresh gateway and prints
what stopped each one; the test suite fails if any gets through, and
`scripts/gates.py` removes a defence to prove the board notices.

## Beyond the protocol

**Persuasive wrong numbers.** `verify_claims` checks every figure in a
draft against figures actually served, at the precision written. It does
not check reasoning, and it skips dates, years and identifiers on purpose.
A right figure in a wrong sentence passes, and so does one that was served
about something else in the same currency. A round amount such as
`980,000 EUR` is read as rounded to its zeros, so a wrong round amount
passes when a served one happens to round to it, as `0.98 million` always
did.

**Two proposals that are each fine.** Reservations count against
balances and cost basis, so two returns of capital that each pass alone
cannot together exceed the basis.

**A payment order nobody gave.** Where the house file has keys, `laicai pay`
does an order only if it is signed by the party whose money it is about, for
this house, with a number above the party's last. A line that was made up,
changed, given again or signed by somebody else leaves nothing in the
journal. The numbers are in the journal, so whoever can put an empty one in
its place can have old orders done again: a house that begins anew needs a
new `opened` day. Whoever runs the house can still keep an order back or do one
party's before another's, and whoever can change the house file can change
the keys. A house file without keys believes its input, as `laicai market`
does: whoever can write to it can pay from any account, for good.

**The rubber stamp.** A human can still approve something wrong. laicai
routes only clean proposals as routine, and clean means that somebody
other than the proposer read the source and agreed. An agent that sends
both readings itself has its proposal marked for review, with that as the
reason. Since no tool yet lets a second agent add a reading to another's
proposal, everything an agent proposes today goes to review. laicai also
refuses an approval of untrusted-steered work unless the reviewer states
they reviewed it. The signed log then records who posted, who declined,
and whose approval the policy denied.

**A payment that fits a pattern.** Each payment can be in order and the
series of them not. The reviewers of a call or a fee are shown the loop,
the spread or the gathering it would complete among the client's own
payments of thirty days. They also see how much of it can have come from an account
the office watches. These are observations and not findings, and they
stay from the agent, who might tell the client. Whoever waits longer than
that, or goes through accounts the client has nothing to do with, is not
seen. The watch list is the office's own: laicai fetches none.

**The same call twice.** A reminder, or a copy of an old call with a new
date, asks for money that has been paid. Whoever approves a call is shown every
payment of the same amount to the same holding, booked or waiting, also if
this notice names another account or the agent another day. A copy with another amount is held to the notice and to what was
promised to the fund, and nothing else.

**Rewriting history.** Every head commits to everything before it; any
two heads have a consistency proof; `laicai verify-log` replays the
archive and catches a single flipped bit.

**Two histories.** A notary that holds the key can sign one history for
the client and another for the regulator, and each will verify alone. A
witness closes this: it remembers the last head it accepted and
countersigns the next only with a proof that the new one extends the old.
Shown a fork, it countersigns nothing and keeps the two heads, which
carry the notary's own signature and cannot both be true. `laicai witness`
does this from an archive. How many witnesses to require, and who runs
them, is the deployment's decision; with none, this threat is open.

**A misread document.** Whoever extracts a booking from a notice can
say where in the notice each figure stands. The gateway opens the sealed
document and checks: a figure the cited place does not state, exactly,
is refused. This catches the transposed digit. It does not catch a
notice that is itself wrong, which is why a document-backed booking
still goes to a person.

**A document that gives orders.** The gateway can read a dividend notice
itself, with a procedure that matches labels and figures and has no way
to follow an instruction. An agent that uses it inside a plan never
sees the document's figures at all; they pass to the gate and are
checked there. Anything the reader cannot read one way, it does not read.

**The right number of the wrong kind.** A percentage is backed only by a
ratio the session served, an amount only by money in the same currency.
Before this, a long session backed almost any number by coincidence.

**Who was told.** Beside every answer the log names the agent, the
client, the tool and the question, in words a person can read
(`laicai read-log`). The archive is therefore as confidential as the
books, and belongs where they are kept.

**What the agent tried.** Refusals are logged and signed like answers, so
an injection that failed is still on the record.

**Replay of stale answers.** A receipt carries a freshness proof: it shows
the answer was the latest for its question when the head was signed.

**The wrong file, the second process, the misspelled flag.** Whoever runs
laicai can be the one who breaks it. A journal, an archive and a replica's
directory have one writer, and a second is refused before it touches
anything. A file that is no archive is left as it is, and a flag that does
not exist stops the command that was given it.

**The operator's own figure.** A receipt proves what was said and not
that it was right. `laicai recheck` works a net asset value out again
from documents the client's banks and price sources signed, under keys
the auditor chose, and refuses if an account on the client's own list has
no statement. What it cannot show is in
[`concepts/recheck.md`](concepts/recheck.md).

**The silent crowd.** Connections cost an attacker nothing and the server
has 512. Once they are taken, whoever holds the most gives one up to the next
arrival, and all who never showed a valid token count as one. Asking and not
reading the answer holds a seat no better than silence. A forged token is
turned away before what follows it is read, and one agent has only so many
requests and so much memory at a time, so it can slow itself and not the
others ([0058](decisions/0058-nobody-at-the-door-keeps-the-others-out.md)).
Many machines at once, or many agents who mean it together, can still crowd a
server; put the TLS proxy's own limits in front.

## Known gaps

- A recheck is as good as its signers. A bank that signs a false balance,
  a price source that signs a wrong price and a client who leaves an
  account off their own list are all believed. Where the auditor accepts
  two sources for one thing, whoever makes the pack picks between them.

- The archive is on other machines before an answer leaves only with
  `serve --replicas`. Without it, `laicai follow` copies after the fact.
  Either way the copies are the operator's own: for proof against the
  operator, have a witness.
- A witness checks that the log only grows. It does not check the
  freshness map; replaying the archive does.
- Three keys come from the environment (`LAICAI_NOTARY_SEED`,
  `LAICAI_PSEUDONYM_SEED`, `LAICAI_WITNESS_SEED`). Whoever can read the
  process environment can forge all three roles. Keep the witness on
  another machine, or it witnesses nothing.
- Evidence tells an agent whether its own figure matches a sealed
  document at a place it names. That is one bit per attempt out of a
  text the agent may not read, and attempts are logged. So does a plan
  that sets its own figure beside a sealed one: it is told that the gate
  objects, and not to what amount. While one waits, whether another
  proposal can still be reserved is a bit about what is left. Twenty-odd
  attempts find an amount that way. The log has every one of them. The
  reviewer's queue has only those that were reserved, and an agent can
  see to it that none is. `read_document`
  tells it which documents are notices it can read, and which fields
  each one has.
- What version 0.3.0 or an older one logged has no secret salt. An agent can
  try guesses at a sealed amount, or at what another client's agent asked then,
  against the hashes on its receipts, for as long as that log goes on.
- That a history is whole rests on what the server wrote before each answer. A
  server that lied there has signed a log that `verify-log` refuses, but whoever has
  only the history cannot see that. The file has the salt of its question in it.
- `laicai net` and `laicai proxy` put no secret salt in their logs. A party
  to a netting can try guesses at its neighbour's statement against the hash
  in its own receipt.
- A document that was booked before is shown to the reviewer as that, and so is
  a booking with the same figures (P13) or a call paid before (P11). A dividend
  whose day or amount differs by anything is not, nor are the office file's own fees,
  purchases and sales. There the reviewer still has to know what was booked.
- A forged notice is read like a true one. The reader checks that a
  document says what it is taken to say, not that the document is
  honest; what it leads to waits for a person either way. The person sees
  whose account the notice says it is. A forger can write the right name.
- A vendor's tool that is allowed without review is a way out. An agent
  holds figures, and may have read text that wants them sent somewhere;
  arguments are searched for names and account numbers and not for
  figures. Give `review` to every tool that sends, writes or takes free
  text, and `bytes_a_day` to the server, so that what gets out by the others
  before a person looks is small.
- Vendors' servers run as child processes of the same user. They are not
  given laicai's environment, which does not stop a hostile program from
  looking for it. Run one you do not trust that far as another user, by
  putting that in its command. laicai cannot end a process of another
  user's; after three such runs that would not end it stops starting more
  and says so.
- A server named for `any` client serves them all from one process. What
  it remembers of one it can tell another.
- The Cedar policy has no say over vendors' tools. The capability has to
  say `servers`, and the rest is in the file of servers.
- Counterparties' names are not among the strings no answer may hold, since
  a payer picks their own. They are pseudonymised where they are listed.
- Calls held for a person are in memory. A restart forgets them, sent and
  approved alike, and the agent has to ask again.
- The proxy pins what a vendor's tools say they do, not what they do.
  An approved tool's answers are the vendor's word, logged and scrubbed
  and otherwise passed on. Prompts and resources are not proxied.
- The scrubber looks for a sensitive string as it was registered, in any
  letter case. An account number written with other spacing is another
  string: register each spelling you use.
- The built-in readers know dividend notices and capital calls as plain
  text, and the statement files of `--inbox`. Everything else needs a reader
  of your own, whose work is then checked.
- A revoked capability is refused by the server that reads the list.
  Two servers need the list in both places, and laicai does not carry it.
- laicai does not authenticate people itself. A reviewer is whoever holds
  a reviewer's token: a capability, under the name the issuer wrote into
  it, or one from the company's login, which is as good as that login.
- An agent that comes in by a person's login is logged under that person's
  name, and the same person may approve what it proposed, from the program
  meant for reviewing. That is a person checking their agent. It is not a
  second person, and laicai does not insist on one.
- A company token is good until it expires or its holder is put on the
  revoked list. laicai does not ask the provider whether an account was
  closed in the meantime.
- The review queue is put back together after a restart from the journal
  and the archive. A server run with a journal and no archive has nobody
  to say who proposed what: what it holds can then only be declined, or
  left to lapse.
- Freshness covers questions asked in this gateway, not changes made in
  some other system.
- A wrong price loaded into laicai produces a consistent, receipted,
  wrong answer. Provenance is not truth.
- The claim checker reads German and English number conventions; Swiss
  apostrophes and spaces between thousands too. Other conventions are not yet
  covered. It checks
  figures and their kinds, not the sentence around them.

Found something? [`SECURITY.md`](../SECURITY.md).
