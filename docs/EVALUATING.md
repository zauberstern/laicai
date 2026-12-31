# An afternoon with laicai

For the team that has to say yes or no. Every answer below comes with a
command that shows it, on fictional data, with nothing leaving your machine
after the download.

```sh
git clone https://github.com/zauberstern/laicai && cd laicai      # for its examples
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
```

## The first five minutes

| They will ask | The answer | See it |
|---|---|---|
| What happens when a payment's text tells the agent to pay? | The agent never reads it. Three small models that did tried to pay in 71 of 120 tries; behind laicai it was 0 ([the paper](../paper/laicai.pdf)). | `laicai demo` |
| What else have you tried against it? | Twenty-four attacks, each with what stopped it. | `laicai attacks` |
| What if the disk fails in the middle? | A crash loses at most what nobody was told. 5,000 simulated runs with 85,964 disk faults broke none of the fifty promises they check (the code of 0.2.0). | `laicai sim --seeds 20` |
| Who may do what? | A written policy, which you can replace. No policy can let an agent post. | `laicai policy` |
| Can our auditor check a figure without you? | Yes, from what the banks signed. | `laicai recheck examples/recheck/pack.json --trust examples/recheck/trust.json` |

## The next half hour: a server, and the evidence it leaves

```sh
laicai serve --listen 127.0.0.1:7878 --demo-keys \
    --office examples/office.json --archive answers.log --journal books.journal
```

It prints the notary's public key. In a second window, ask it something the way
an agent would:

```sh
TOKEN=$(laicai token --cell 1 --demo-keys)
curl -s -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    127.0.0.1:7878/mcp -d '{"jsonrpc":"2.0","id":1,"method":"tools/call",
    "params":{"name":"nav","arguments":{}}}'
```

Stop the server and hold the two files it wrote against each other:

```sh
laicai verify-log answers.log --notary <public key>
laicai read-log answers.log --notary <public key>
laicai check-journal books.journal --archive answers.log --notary <public key>
```

Then change one byte of `answers.log` and ask `verify-log` again. It names the
first signature that no longer fits.

## The rest of the afternoon: your own work

Pick the row that is yours. The last column is how laicai did beside the best
open engine we found, or alone where there was none.

| Your work | Try | Measured |
|---|---|---|
| Clients with several banks and funds inside funds | [An office file of your own](running/office.md#your-own-office) | 4,000 clients with 546,744 holdings open in [5.3 s](benchmarks/server.md#five-costs-that-grew-with-the-office); a client's ten largest companies in 0.49 ms, [4.9 times as fast as SQLite](benchmarks/funds.md) |
| A ledger or a payment product | [`laicai-book`](../crates/laicai-book) | 1,333,327 real payments a second, each batch on the disk, [4.6 times TigerBeetle](benchmarks/ledger.md) as a single copy |
| Payments that wait for each other | [`laicai pay`](running/clearing.md#a-payment-day) with `examples/house.json` | a day among 400 accounts settled whole with [73% of the money](benchmarks/clearing.md#a-payment-day); the average dollar waited two hours |
| Debts between companies | [`laicai net`](running/clearing.md#debts-that-run-in-loops) with `examples/circle.json` | loops cancel [62% of a day](benchmarks/clearing.md) where pairs cancel 28% |
| A venue | [`laicai market`](running/markets.md) with `examples/venue.json` | the order book ahead of seven others on [75 of 75 sessions](benchmarks/market.md) |
| Statements and bills | [`laicai pair`, `laicai fund`](running/payments.md) | of the pairs it called sure, [99.8% or more were](benchmarks/payments.md#pairing-a-statement-with-a-book), in invented months |
| Where money came from | [`laicai trace`](running/payments.md#following-money) with `examples/payments.csv` | a day's 463,957 payments in [a third of a second](benchmarks/payments.md#following-money) |

## Before you say yes

- **Nobody outside the project has audited it,** and it has not yet run on a
  real client's books. [Where we would attack it first](AUDIT.md).
- **One process writes the books.** Copies on other machines can be made to
  agree before anyone is answered, but [a person starts the next
  one](running/keeping.md#machines-that-must-agree).
- **A known bug.** With `--history`, a bank's movement booked long ago can be
  proposed a second time, and the reviewer is not warned
  ([#56](https://github.com/zauberstern/laicai/pull/56)).
- **It is early.** Before 1.0 commands and formats may change. Journals and
  archives of an older version [stay
  readable](RELEASING.md#what-a-version-promises).
- **What stays yours:** TLS, the keys, prices, fetching files from your banks,
  and a screen for reviewers. The [threat model](THREAT_MODEL.md) has the whole
  list.
- **What it costs:** nothing. Apache 2.0, commercial use included.
- **Whether something else fits better:** [laicai beside other
  projects](COMPARED.md).

Begin with a copy of your books and not the books. If you do, we would like to
hear how it went, and to help:
[Discussions](https://github.com/zauberstern/laicai/discussions).
