# How laicai compares

Imagine hiring a very fast, very polite assistant who believes everything they
read. You would want two things before letting them near the company's money: a
set of books nobody can fudge, and a colleague who signs off every payment.

Most open source projects give you one or the other. A **ledger** keeps the
books, and usually leaves the assistant to you. An **agent gateway** watches
what the assistant does, and usually has no books. laicai is both at once, so
what the agent suggested, who approved it and where the money went are all one
story. It is also quick: [ahead in eight races of nine](BENCHMARKS.md), and level in the last.

## Side by side

We read each project's own pages in December 2026, a few of them in slightly
older copies. A dash means we found nothing about it there. It may still exist,
so if we got you wrong, [tell us](https://github.com/zauberstern/laicai/issues)
and we will fix it.

| | laicai | [TigerBeetle](https://docs.tigerbeetle.com/about/architecture) | [Formance](https://docs-git-main-formance.vercel.app/v3.2/mcp) | [LedgerForge](https://github.com/devaccuracy/ledgerforge) | [OpenLedger](https://open-ledger.ai/) | [GateZero](https://github.com/gatezero-hq/gatezero) |
|---|---|---|---|---|---|---|
| **Does it keep the books?** | yes | yes | yes | yes | yes | no, only budgets |
| **Can it set money aside until a payment is approved?** | yes | yes | – | yes | – | budgets only |
| **What can an AI agent do?** | look and suggest, never pay | – | look | look, and write if you allow it | look and write | use other tools, under watch |
| **Does a person have to approve?** | yes, always, and never the agent itself | – | – | it has approvals for agents | in the managed version | for sensitive actions; it can't tell approvers apart |
| **What if a payment's text tries to trick the agent?** | the agent never sees the text | – | – | – | – | once the agent has read it, tools that send things are blocked |
| **Can you prove later what the agent was told?** | yes, every answer has a signed receipt | – | – | it has an audit trail you can verify | it logs every change | yes, signed receipts |
| **Does it check the numbers in the agent's emails?** | yes | – | – | – | – | – |
| **If the server dies, does another take over by itself?** | no, a person starts it | yes | – | – | no, it runs on one machine | – |
| **Have outsiders tested it?** | not yet | yes, [Jepsen](https://jepsen.io/analyses/tigerbeetle-0.16.11) | – | – | – | – |

## Pick something else if…

- **…the server may die at 3 a.m. and nobody should have to get up.** That is
  TigerBeetle's home turf: several machines, one takes over, and the
  well-known testers at Jepsen have tried hard to break it. laicai recorded
  real payments [4.8 times as fast](benchmarks/ledger.md), but against a single
  TigerBeetle, and TigerBeetle is built to run as a team.
- **…your books already live in Formance** and you only want to ask questions
  about them. It has its own connection for agents.
- **…your agents never touch money.** A general gateway will fit better.
- **…the people who approve need a nice screen today.** laicai
  [doesn't have one yet](https://github.com/zauberstern/laicai/issues/42). It
  would make a lovely contribution.

## Pick laicai if…

…an AI agent is going to work with other people's money, and one day somebody
will ask: what was it told, what did it want to do, and who said yes?

The same books can also run a market, cancel debts that go round
in circles, and see what a client owns through layers of funds. We [raced each
of those](BENCHMARKS.md) against the best open source rival we could find, and
kept the races we lost on the page.

Curious? [Give it an afternoon](EVALUATING.md).
