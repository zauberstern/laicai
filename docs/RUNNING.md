# Running laicai

What an operator does, roughly in the order they do it. The
[README](../README.md) says what for, and the
[threat model](THREAT_MODEL.md) what is left to you.

This page takes a server from the first download to the review queue. The rest
has a page each:

- [Your own office](running/office.md): an office file, banks' files, prices, and what funds hold.
- [Keeping it](running/keeping.md): a long history, an auditor, a standby copy, and machines that must agree.
- [Payments and statements](running/payments.md): commands that read a file and answer, with no server.
- [Clearing debts and settling a day](running/clearing.md): `laicai net` and `laicai pay`.
- [Markets](running/markets.md): `laicai market`, `laicai lag`, `laicai replay`,
  `laicai deleverage` and `laicai odds`.

## Getting laicai

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
```

[The script](../scripts/install.sh) takes the binary of the latest
[release](https://github.com/zauberstern/laicai/releases) for your machine,
refuses it if its SHA-256 is not the published one, and puts it in
`~/.local/bin`, or where `LAICAI_DIR` says. `LAICAI_FROM` names one release
to stay on. Running it again upgrades.

The digest comes from the same place as the binary, so it catches a broken
download and no more. That the binary was built from this repository, by its
own workflow, is a second check, with GitHub's `gh`:

```sh
gh attestation verify ~/.local/bin/laicai --repo zauberstern/laicai
```

From a clone, [`cargo binstall`](https://github.com/cargo-bins/cargo-binstall) 1.30
or newer downloads the binary of that version and makes both checks itself:

```sh
cargo binstall --manifest-path crates/laicai laicai
```

There are binaries for macOS on Apple silicon and for Linux on x86-64 and
arm64, with glibc 2.39 or newer. Elsewhere, build it from a clone with
`cargo install --path crates/laicai`; [`Dockerfile`](../Dockerfile) builds an
image.

## Keys and a first agent

```sh
# where capabilities are made: the seed that signs them, 64 hex digits
export LAICAI_ISSUER_SEED=…
laicai issuer-key              # the public half, for the server
TOKEN=$(laicai token --cell 1 --tools nav,exposure,transactions,verify_claims --ttl 3600)

# where agents connect: the public half, and two seeds of the server's own
export LAICAI_ISSUER_PUBLIC=… LAICAI_NOTARY_SEED=… LAICAI_PSEUDONYM_SEED=…
claude mcp add laicai -- laicai serve --token "$TOKEN" --archive answers.log
```

A server that is given the issuer's seed does not start: whoever broke
into it could sign themselves a capability for anything. To try things out
in one window, leave all four variables unset and add `--demo-keys` to each
command; those keys are public. `laicai <command> --help` says what a
command takes, and a flag it does not know is refused. Any MCP client works;
the [README](../README.md#quick-start) lists the tools.

## Many agents

The above is one agent over stdio. For many, run a server and hand each agent
its own token as a bearer credential:

```sh
laicai serve --listen 127.0.0.1:7878 --archive answers.log --journal books.journal
```

It speaks plain HTTP on loopback and expects whatever fronts it to hold
the certificate ([why](decisions/0011-one-writer-many-agents.md)). On any
other address it wants `--behind-proxy`, your word that something in front
does.
`/metrics` is there for Prometheus and `laicai load` for curiosity.
`laicai_request_seconds` is a request from the moment it was read to its
answer on disk, and `laicai_wait_seconds` the part of that spent waiting for
the books.

`laicai load` normally asks again as soon as it is answered, and while the
server stands still nobody asks. `--per-second 2000` has a call due every
half a millisecond whether or not the last one was answered, and measures
from when it was due. Those are the figures to plan with. Each comes with
an interval.

An agent that asks for more than its share waits up to five seconds and then
gets a 429 with `retry-after`. On `SIGTERM` or `SIGINT` the server takes no
new requests, answers those it has, and exits with 0, after eight seconds at
the latest; a second signal stops it at once.

There is a [`Dockerfile`](../Dockerfile) and a hardened
[systemd unit](../packaging/laicai.service) for keeping it running.

## Taking a capability back

A capability can be taken back before it expires. The server looks at the
list before every request, and serves nobody while it cannot read it:

```sh
touch revoked
laicai serve --listen 127.0.0.1:7878 --revoked revoked …
laicai revoke --revoked revoked --token "$TOKEN"     # this one, or the id `token` printed
laicai revoke --revoked revoked --holder copilot     # everything made out to an agent
```

## Company login

People and agents can also come in by your company's own login. laicai is
then what OAuth calls a resource server: a client that arrives without a
token is told which provider to ask, as the
[MCP specification](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization)
has it, and your rules turn a group into a client and a list of tools:

```sh
laicai serve --listen 127.0.0.1:7878 --sso sso.json …
```

[`examples/sso.json`](../examples/sso.json) has the shape Entra needs. The
provider's public keys are a file too, read again when it changes; laicai
does not fetch them itself, so give that to cron, writing to a temporary
name and moving it into place. A login for several clients picks one with
`/mcp/2`. The token an agent calls tools with never opens `/review`,
whoever it belongs to. RS256, ES256 and EdDSA are understood. We have
tested against a provider of our own making and not yet against Entra,
Okta or Keycloak.

## Your own policy

Who may do what is a Cedar policy, and you can bring your own. Whatever
it says, agents never post, nobody approves their own proposal and nobody
reaches a client who is not theirs:

```sh
laicai policy > rules.cedar           # the shipped rules, to start from
laicai check-policy rules.cedar       # who may do what under them
laicai check-policy rules.cedar --prove  # the same, for every name there could be
laicai serve --listen 127.0.0.1:7878 --policy rules.cedar …
```

`--prove` needs the solver [cvc5](https://github.com/cvc5/cvc5/releases) on
the path, or where the variable `CVC5` says. It fails if a promise does not
hold or a rule ends in an error for some request, and names the request.

A policy can also refuse to post what one server behind `--servers` had a
part in:

```cedar
@id("nothing posts on what prices said")
forbid (principal, action == Laicai::Action::"post_booking", resource)
when { context.servers.contains("prices") };
```

## The review queue

What agents propose waits for a person, and the person needs a token of
their own. It opens no tool, and an agent's token decides nothing:

```sh
BEN=$(laicai token --cell 1 --reviewer ben)
curl -H "Authorization: Bearer $BEN" localhost:7878/review
curl -H "Authorization: Bearer $BEN" localhost:7878/review \
     -d '{"reservation": 7, "decision": "approve", "reviewed": true}'
```

Some proposals take two people. A capital call proposed from its notice
is one of them unless the notice asks for payment into an account the
office file lists for that holding, and into no other:

```json
{ "id": 40, "name": "Kiefernweg Buyout Fonds III", "currency": "EUR",
  "pay_to": ["DE89 3704 0044 0532 0130 00"] }
```

Every such call shows its reviewers the `notice` it cites as evidence, or
the only document it names, and `asks_payment_to`, the accounts that any
document it names asks for; one that takes two also shows
`second_person` with the reason and, once it has one, `first_approval_by`.
The first approval answers `waits_for_a_second_person` and books
nothing; the second has to come with a token for another login name.
laicai counts names, so give each reviewer one token. Either may
decline. `pay_to` takes
IBANs; a holding paid by account and routing number has none to list,
and its calls always take two.

Under `completes` a reviewer finds the shapes a call or a fee would be the
last part of, among the client's payments since thirty days before their latest
statement line:

```json
"completes": { "all_payments_read": true, "shapes": [ {
  "shape": "gathering",
  "says": "this is covered by several smaller payments that came in just before",
  "payments": [
    { "date": "2026-04-27", "amount": "900.00", "currency": "EUR",
      "from": "Mieter Nord", "to": "Familie Adler at Nordsee Privatbank" }, … ] } ] }
```

A `loop` is money that would come back to where it started, a `spread` one
source that reaches the same account by several ways. Most of them have
good reasons, so it is there to be read: the approval has to carry
`"reviewed": true`, for the shapes as the list of what waits had them when this
reviewer last asked for it, with their own token. If they have changed since, or
the server was started again, the approval is refused until the same reviewer
has asked for the list once more. Where it takes two people and the shapes
change after the first approval, that one no longer counts and the next is
the first. The agent is not told, and
it is better not to tell it: it talks to the client.

Three more things stand there. `booked_before` lists what is booked, or waits,
and looks like the same thing, because it was made from the same document, or
because the kind of event, the security, the day and the cash that moved are the
same:

```json
"completes": { "booked_before": { "all_bookings_read": true, "bookings": [ {
  "reservation": 41, "status": "booked", "custodian": 0, "kind": "dividend",
  "date": "2026-05-15", "amount": "265.05", "currency": "EUR",
  "same_document": true, "same_figures": true } ] } }
```

A line of the office file has `"from": "the office file"` in place of a
reservation. At most fifty are listed, and `and_others` counts the rest. Two
equal fees on one day do happen, so nothing is refused for it: look, and approve
it as reviewed.

`paid_before` lists payments of the same amount
to the same holding, booked or still waiting, whichever account they went to: a reminder of a call looks much like another call. And if a payment goes to an
account the office watches, or can be made of money that came from one, that
is shown, with the most of it that can have come from there. The accounts are
listed in the office file:

```json
"watched_accounts": [
  { "account": "DE02 1203 0000 0000 2020 51", "why": "frozen, court order of 3 December" }
]
```

Beside the accounts a notice asks to be paid into, a reviewer reads whose
they are said to be, and whether that is the name on file, close to it, or
another.

A payment marked `"waits_too"` is another call that waits, and
`and_earlier_ones` counts what a long list leaves out. `others_like_it` is
how many more loops or spreads there are than the one shown.

`"all_payments_read": false` means that there was more than could be read,
too many payments or too many accounts in the notice, and there may be more
shapes: that has to be approved as reviewed too. `loops_not_looked_for`
says why, where nothing tells whom a call would pay, and
`payments_that_name_nobody` how many statement lines of the window have no
`counterparty`. A loop is found best where the counterparty is an IBAN.

## Other vendors' servers

Other servers your agent uses can sit behind the same log:

```sh
laicai proxy --pin -- some-vendor-mcp > pins.json     # read it, keep what you approve
laicai proxy --pins pins.json --archive vendor.log -- some-vendor-mcp
```

`--sensitive <file>` names strings, one to a line, that no answer of the
vendor's may bring back.

The agent then sees a vendor's tool only while its definition is the one
you approved, byte for byte. A description that grows a second sentence
next month stops being listed, and the log says which.

Several servers, for several agents, go behind laicai's own. They then
share its address, tokens, log and review queue:

```sh
laicai serve --listen 127.0.0.1:7878 --servers servers.json …
```

[`examples/servers.json`](../examples/servers.json) shows the file. It says
which clients and agents a server is for and gives each tool its pin, as
`laicai proxy --pin` prints it, and a rule: `allow`, or `review` for a
call that a person should see first. An agent needs a token that says so,
as in `laicai token --cell 1 --tools nav,exposure,servers`, and finds the
tools as `prices__quote` and `mail__send`. A held call
shows up in `/review`
beside the bookings:

```sh
curl -H "Authorization: Bearer $BEN" localhost:7878/review \
  -d '{"call": 41, "decision": "release", "reviewed": true}'
```

The agent repeats it, and that call goes out once. A slow vendor holds up
only those who called it. Servers are run as commands and spoken to over
stdio; for a remote one, give the command of a bridge.

A tool with the rule `allow` is a way out: an agent that has been talked into
it can send a client's data through it, a call at a time. `"bytes_a_day":
100000` beside a server's `command` is how much it may be sent in a day for one client.
What goes beyond waits for a person, like a tool with the rule `review`. What a
person released does not count.
