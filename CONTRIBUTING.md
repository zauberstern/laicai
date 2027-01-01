# Contributing

Thank you for being here. laicai lets AI agents work on the books and keeps them away
from the money. It won [eight of nine races](docs/BENCHMARKS.md) against the specialists, and there are six more we badly want to win. It guards other people's money, so the bar is high, but the path is short, and
the best bits are not all taken.

## Where to start

Issues labelled [`good first issue`](https://github.com/zauberstern/laicai/labels/good%20first%20issue)
are small, have a clear finish line, and come with a note on where in the
code to look. Three kinds of help are always wanted and need no issue:

- **An office file for a bank we have not seen.** Custodians disagree
  about everything. A fictional statement in a real layout, and the test
  that reads it, teaches laicai more than a feature does.
- **A number we got wrong.** Run `scripts/bench.sh` or the comparison
  under `scripts/real` on your own machine. If another engine was set up
  unfairly, say how; the page gets corrected.
- **A promise we forgot.** Something that should always be true of the
  books and is not in [`docs/INVARIANTS.md`](docs/INVARIANTS.md).

Questions go to [Discussions](https://github.com/zauberstern/laicai/discussions).

## Your first hour

You need Rust; `rustup` fetches the right version by itself. Nothing else: no
database, no keys, no account.

```sh
git clone https://github.com/zauberstern/laicai && cd laicai
cargo run --release -p laicai -- demo     # builds for a few minutes, then see it work
make quick                                # is everything green here?
cargo run --release -p laicai -- sim --seed 7
```

Then break it on purpose. Turn a `>` round in `crates/laicai-book/src`, run
`cargo test -p laicai-book` and see which promise objects. If none does, you
have found your first contribution.

| If you like | Look in | Start with |
|---|---|---|
| Accounting | `crates/laicai-gate`, `crates/laicai-book` | [money in two phases](docs/concepts/two-phases.md) |
| Banks' file formats | `crates/laicai-wire/src/bank` | a fictional statement in `examples/inbox` |
| Security | `crates/laicai-flow`, `crates/laicai/src/listen.rs` | [where we would attack it](docs/AUDIT.md) |
| Cryptography | `crates/laicai-seal` | [the browser's receipt checker](site/verify.js) |
| Making things fast | `crates/laicai-market` | [the judge that keeps a gain](.claude/skills/making-it-faster/SKILL.md) |
| Breaking things | `crates/laicai-sim` | `make fuzz` |

On your first pull request GitHub holds the checks until a maintainer starts
them. `make quick` tells you most of what they will say.

## Races laicai loses

There are six races we still have not won. Everything you need to change that is
here: the script, the data and the time to beat. Win one, and the benchmarks
page changes, with your name in the changelog.

| The race | The score today | Where to dig |
|---|---|---|
| **Busy markets.** Match and settle a day where a few instruments get nearly all the trades (futures, Kalshi, Hyperliquid's perpetuals). | `exchange-core`, with its new experimental engine, is 1.4 times as fast. | [`scripts/race-market`](scripts/race-market), and [why this one is hard](docs/benchmarks/market.md#seventy-five-sessions-nobody-had-raced) |
| **The public matching benchmark.** Five made-up scenarios, one instrument, nothing settled. | lcv3 is 1.4 times as fast. We came last of four, with every answer right. | [`scripts/race-market`](scripts/race-market#the-public-benchmark), and [what we tried](docs/benchmarks/market.md#the-public-benchmark-where-laicai-comes-last) |
| **Small groups.** Settle payments that wait for each other among only ten accounts. | The fastest rival, tidelock or unjam, is about 2.5 times as fast, and 3.8 times when there is more money about. We lost on all twenty days. | [`scripts/race-paying`](scripts/race-paying), and [the full results](docs/benchmarks/clearing.md#the-payment-day-raced) |
| **Back from a crash.** Look up a few thousand balances right after a restart. | SQLite takes 10 milliseconds. We take 350. | [`scripts/race`](scripts/race), and [the full results](docs/benchmarks/ledger.md) |
| **One core only.** Work out what every fund really owns, on a single processor core. | SciPy is 6% faster. | [`crates/laicai-lens`](crates/laicai-lens), and [the full results](docs/benchmarks/funds.md#funds-that-hold-each-other) |
| **Beat the boring plan, today.** Train an agent that trades better than simply buying a little every few seconds. | Ours is $3.10 a game ahead over thirty days of late 2026, where doing nothing does as well as the plan. In the newest week, 21 to 28 December, all three are level. | [`extensions/gym`](extensions/gym), and [what we tried](docs/benchmarks/gym.md) |

Two rules: the answers have to stay the same, and [our automatic
judge](.claude/skills/making-it-faster/SKILL.md) has to agree that it really got
faster.

## Before you write code

Open an issue first for anything larger than a fix. Ten minutes of
discussion saves a week of review. If your change touches what laicai
promises, say which invariant in [`docs/INVARIANTS.md`](docs/INVARIANTS.md)
it affects, or propose a new one.

## The loop

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
scripts/sim.sh 200
```

CI runs the same, plus a thousand simulator seeds. All four must be clean;
there are no allowed warnings. `make quick` is the short version for while
you work, and `make verify` is every gate CI has.

## House rules

- **No floats.** Money, rates, units and weights have exact types in
  `laicai-core`. The linter enforces it; please don't `#[allow]` around it.
- **No `unsafe`.** Also enforced.
- **Determinism.** No wall clocks, randomness or hash-map iteration order
  in anything the simulator drives. Time and randomness come in as
  arguments. If a test passes only sometimes, it is a bug.
- **Errors are values.** Library code does not panic on bad input; it
  returns a typed error that says what was wrong. `expect` is for
  invariants we have proven, with a message saying why it holds.
- **Every new rule gets a test that fails without it,** and, if the
  simulator can reach it, a check in `laicai-sim`. We mutate the code to
  make sure (see `.claude/skills/adding-an-invariant`).
- **Names over comments.** A comment explains *why*; if it explains
  *what*, rename something. Tests are named as sentences:
  `a_torn_tail_is_a_crash_and_is_dropped`.
- **Dependencies are liabilities.** Each one is something a bank's
  security team will read. Propose new ones in the issue first.
- **Prose matters too.** Documentation is written for a sharp reader in a
  hurry: plain words, one idea per paragraph, a link instead of a lecture.

## When the simulator finds something

You will get a seed. `laicai sim --seed <n>` replays it exactly. Shrink the
tick count until the failure is the last thing that happens, then turn it
into a unit test before you fix it. `.claude/skills/bisecting-a-sim-seed`
walks through it.

## Commits and pull requests

Small commits that each build and pass. A subject line in the imperative
("Count open reservations against cost basis"), a body that says why.
Pull requests describe the problem, the change, and how you know it works.

By contributing you agree your work is licensed like the rest of the
project, code under Apache 2.0 and words and artwork under CC BY 4.0,
and to follow the [code of conduct](CODE_OF_CONDUCT.md).
