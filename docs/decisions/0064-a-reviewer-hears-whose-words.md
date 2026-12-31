# 0064: A reviewer hears whose words shaped a proposal

Status: accepted (2026-12-31), and built.

A proposal shaped by a stranger's text carried one mark, yes or no
([0010](0010-evidence-is-checked-not-trusted.md) and promise P3). The reviewer
was asked to vouch that they had read it, and was not told what "it" was. A
policy could refuse everything a stranger had touched, or nothing.

## Decision

A proposal carries the names of all whose text may have shaped it, after
Conflux ([arXiv 2611.08768](https://arxiv.org/abs/2611.08768)).

- **The reviewer** finds them in `shaped_by`, beside the old mark: `memo of
  2026-05-03, 12.00 EUR in (text:…)`, `document of 2025-05-16 from custodian 2
  (text:…)` or `server prices`. These are names a person can look up, and the
  same after a restart. The handles an agent uses are not.
- **The signed log** has the same names beside the decision.
- **A policy** can ask after a server by name:
  `context.servers.contains("prices")`.

The mark is worked out from the names, so the two cannot disagree. Logs from
before have the mark and no names. They are read as "somebody, not
recorded", which counts as untrusted.

## What it does not do

Names are added and never taken away. An agent that has heard from
three servers has all three on everything it proposes afterwards, for any
client, whether or not it used them. laicai does not run the agent and cannot
see which words mattered. A memo or a document is named only if the
proposal cites it.

There is still no way to have a memo's words shown from the command line. A
reviewer looks it up at the bank by its date and amount.

## What would change our minds

Reviewers who see the same three names on everything and stop reading them.
Then the names would have to be cut down to a single task of the agent's.
