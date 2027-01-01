# Evaluating laicai in an afternoon

For whoever has to decide whether laicai is good enough for their company. These are the
questions your colleagues will ask, each with a command that answers it in front of
them.

The people and the money in the examples are made up. Once you have downloaded
laicai, everything here runs on your own machine.

```sh
git clone https://github.com/zauberstern/laicai && cd laicai      # brings the examples
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
```

## Five minutes: the hard questions first

**"What if a scammer hides an instruction in a payment?"**
The agent never sees it. We let three small AI models read such messages, and
they fell for it 71 times out of 120. Behind laicai: 0
([the whole experiment](../paper/laicai.pdf)). The [site](https://zauberstern.github.io/laicai/#security)
shows all five messages. Watch one fail:

```sh
laicai demo
```

**"Fine, but what about other tricks?"**
We have twenty-four, from forged passes to rewritten history. This tries them
all and says what stopped each:

```sh
laicai attacks
```

**"What if the power goes out halfway through?"**
When you ask laicai to keep its files, anything it has confirmed is already
safe on the disk. We ran 5,000 simulated offices with 85,964 disk failures
between them, on version 0.2.0, and not one of the fifty rules we were
watching broke. Run twenty of your own. It takes about a minute:

```sh
laicai sim --seeds 20
```

**"Who is allowed to do what?"**
It is written down in one file, and you can change it. One thing no file can
change: an agent never moves money by itself.

```sh
laicai policy
```

**"Can our auditor check the numbers without trusting you?"**
Yes. If the banks sign their statements, a separate checker adds everything up
again from those:

```sh
laicai recheck examples/recheck/pack.json --trust examples/recheck/trust.json
```

## Half an hour: check the log yourself

Start a server. It keeps two files: a diary of everything it told anyone, and
the books themselves.

```sh
laicai serve --listen 127.0.0.1:7878 --demo-keys \
    --office examples/office.json --archive answers.log --journal books.journal
```

It prints a long code after the word `notary`. That is its public key, the one
thing you need to check its signature. Keep it.

In a second window, play the agent and ask what the client is worth:

```sh
TOKEN=$(laicai token --cell 1 --demo-keys)
curl -s -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    127.0.0.1:7878/mcp -d '{
      "jsonrpc": "2.0",
      "id": 1,
      "method": "tools/call",
      "params": {
        "name": "nav",
        "arguments": {}
      }
    }'
```

Now stop the server and play the auditor. Is the diary genuine, what does it
say, and do the books agree with it?

```sh
laicai verify-log answers.log --notary <public key>
laicai read-log answers.log --notary <public key>
laicai check-journal books.journal --archive answers.log --notary <public key>
```

Then change a single character in the middle of `answers.log` and run the first
command again. It refuses the log and says where.

## The rest of the afternoon: your own work

| If your day is about… | Try | What we measured |
|---|---|---|
| clients with money in many places | [describe your own office](running/office.md#your-own-office) | An office of 4,000 clients opens in [5.3 seconds](benchmarks/server.md#five-costs-that-grew-with-the-office). Seeing the ten companies a client owns most of, through all their funds, takes half a thousandth of a second, [5.3 times as fast as SQLite](benchmarks/funds.md). |
| moving payments | [the ledger](../crates/laicai-book), for Rust programs | 1.1 million real payments a second, saved to disk as they go. That is [4.8 times TigerBeetle](benchmarks/ledger.md) running on its own, and 6.6 times with twice as many payments. |
| payments stuck waiting for each other | [`laicai pay`](running/clearing.md#a-payment-day) | 400 accounts got through a whole day with [73% of the cash](benchmarks/clearing.md#a-payment-day). The catch: the average dollar waited two hours. |
| companies that owe each other | [`laicai net`](running/clearing.md#debts-that-run-in-loops) | A owes B, B owes C, C owes A. Cancelling such circles cancelled [62% of a median day's payments, read as debts](benchmarks/clearing.md). Cancelling only between pairs managed 28%. |
| running a market | [`laicai market`](running/markets.md) | Eight programs matched buyers with sellers on 75 real trading sessions. laicai was [the fastest in all 75](benchmarks/market.md). |
| ticking off bank statements | [`laicai pair`](running/payments.md#a-statement-against-a-book-of-your-own) | When it says it is sure, it was right [at least 99.8% of the time](benchmarks/payments.md#pairing-a-statement-with-a-book), on months we made up. |
| finding out where money came from | [`laicai trace`](running/payments.md#following-money) | It follows money through 463,957 payments in [a third of a second](benchmarks/payments.md#following-money). |

## Before you say yes

We would rather you heard these from us.

- **Nobody outside the project has audited it yet,** and nobody has run it on a
  real client's books. Here is [where we would attack it
  first](AUDIT.md).
- **One machine is in charge of the books.** Others can keep live copies, but if
  the first one dies, [a person has to start the next](running/keeping.md#machines-that-must-agree).
- **There is a bug we know about.** If you use the `--history` option, an old
  bank payment can be suggested a second time without a warning. [The
  fix](https://github.com/zauberstern/laicai/pull/56) is waiting to go in.
- **It is young.** Commands may still change before version 1.0. Your files
  [will stay readable](RELEASING.md#what-a-version-promises).
- **Some things stay your job:** encrypting the connection, looking after the
  keys, supplying prices, and fetching files from your bank. The [threat
  model](THREAT_MODEL.md) has the full list.
- **Something else may suit you better.** We wrote down [when to pick
  it](COMPARED.md).

And the price? Nothing. It is open source, for business use too.

Start with a copy of your books, never the originals. Then [tell us how it
went](https://github.com/zauberstern/laicai/discussions). We would love to help
the first office that tries.
