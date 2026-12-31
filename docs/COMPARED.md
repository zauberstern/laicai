# Beside what else there is

Two kinds of open program come near laicai. Ledgers keep books, and most of
them leave the agent to whoever builds on them. Gates for agents check each
call, and as a rule keep no books. laicai is both in one record: the proposal, the
money held for it, the approval, the booking and the receipt are entries that
have to agree.

Here is one table, from each project's own pages as we could read them in
December 2026, some of them in copies a few weeks older. A dash means that we found nothing about it there, which is
not proof that it is missing. If a cell is wrong or out of date,
[tell us](https://github.com/zauberstern/laicai/issues) and it gets corrected.

| | laicai | [TigerBeetle](https://docs.tigerbeetle.com/about/architecture) | [Formance](https://docs-git-main-formance.vercel.app/v3.2/mcp) | [LedgerForge](https://github.com/devaccuracy/ledgerforge) | [OpenLedger](https://open-ledger.ai/) | [GateZero](https://github.com/gatezero-hq/gatezero) |
|---|---|---|---|---|---|---|
| **Keeps books** | double entry | double entry | a ledger on PostgreSQL | double entry on PostgreSQL | double entry on SQLite | no, budgets only |
| **Holds money before it moves** | yes | yes | – | yes | – | budgets |
| **An agent's way in** | MCP; an agent can propose and never post | – | MCP; its ledger tools only read | MCP; reads, and writes if switched on | MCP; an agent can write | MCP, in front of other servers |
| **A person approves** | every booking, and never the proposer | – | – | approvals for agents | in the managed version | yes; approvers are not told apart |
| **Text written by strangers** | the model gets a handle and never the text | – | – | – | – | tools that send are blocked once it was read |
| **Proof of what the agent was told** | a signed receipt with every answer, in a Merkle log | – | – | a verifiable audit chain | an audit row beside every write | signed receipts, a chained log |
| **Figures in the agent's letter are checked** | yes | – | – | – | – | – |
| **Another machine takes over by itself** | no, a person starts it | yes | – | – | no, one machine | – |
| **Tested by outsiders** | no | [Jepsen](https://jepsen.io/analyses/tigerbeetle-0.16.11) | – | – | – | – |

## When to take something else

- **The ledger must survive losing a machine with nobody awake.** Take
  TigerBeetle. It is replicated and Jepsen has tested it. laicai posts real
  payments [4.6 times as fast](benchmarks/ledger.md), against TigerBeetle as a
  single copy, which is not what it was made for.
- **You already have books, and want to see them through an agent.** If they
  are Formance's, its own MCP server reads them.
- **Your agents hold tools that have nothing to do with money.** A general
  gate fits better. laicai's [proxy](RUNNING.md#other-vendors-servers) shows a
  vendor's tools only while they are the ones a person approved, and that is
  most of what it does for them.
- **You need a screen for the people who approve.** laicai has an endpoint and
  [no screen yet](https://github.com/zauberstern/laicai/issues/42).

## When to take laicai

When an agent is to work on books that hold other people's money, and somebody
will ask later what it was told, what it proposed and who said yes. And when
the same books also have to look through funds, match orders, cancel debts or
settle a payment day: those parts are [raced one by
one](BENCHMARKS.md) against the best open engine we found for each, with the
rounds laicai lost.

[An afternoon of evaluation](EVALUATING.md) shows all of it on your own machine.
