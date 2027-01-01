# Changelog

Notable changes, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [semantic versioning](https://semver.org) once we reach 1.0.

## Unreleased

- **Added:** a dividend notice in French is read, if its date is written `15.05.2026` or
  `2026-05-15`. One that says `15/05/2026` is still left for a person to enter
  ([#99](https://github.com/zauberstern/laicai/issues/99)). By
  [@rajumuke-dev](https://github.com/rajumuke-dev) in
  [#48](https://github.com/zauberstern/laicai/pull/48).
- **Added:** from a clone, `cargo binstall --manifest-path crates/laicai laicai` downloads the
  released binary and checks that this repository's own workflow built it. By
  [@OussamaBouali88](https://github.com/OussamaBouali88) in
  [#50](https://github.com/zauberstern/laicai/pull/50).
- **A reviewer is told what is booked already.** A dividend, a fee or a trade that looks
  like one the books have, or that waits as well, is shown beside it: made from the same document,
  or with the same day and the same cash. A line on the bank's statement counts too.
  It stands under `completes.booked_before`. The agent is told nothing. Designed and mostly built by
  [@kirillspv](https://github.com/kirillspv) in
  [#56](https://github.com/zauberstern/laicai/pull/56).
  ([0085](docs/decisions/0085-what-is-booked-already-is-shown.md))
- **Changed:** approving such a booking without listing the queue first is refused,
  as it is for a call that completes a shape. A script that approves has to list,
  and to send `"reviewed": true`.

## 0.4.1, 2027-01-01

One fix, and it is about money. If you run laicai with `--history`, please update.

**Fixed**

- **A bank's movement is booked once, however long ago it was.** With `serve --history`, old
  bookings move from the server's memory to the disk. The check for "did we book this already?"
  looked only in the memory, so the same line of a bank's file could be proposed and approved a second time.
  In our test the client was 914.90 EUR short afterwards. Now the check looks in the
  whole book, and if the disk cannot be read, the proposal is refused.
  ([#95](https://github.com/zauberstern/laicai/pull/95))

**Thank you, @kirillspv**

This is the first fix in laicai from outside the project. @kirillspv found a promise we were
breaking, wrote the fix and the test that holds it, and explained both in
[#56](https://github.com/zauberstern/laicai/pull/56). The fix in this release is their commit.

**Before you update**

- There is nothing to change. The journal, the log and the history of 0.4.0 open as they are, and a movement
  that 0.4.0 booked is recognised.
- If you used `--history` with an earlier version, compare the cash in your book with your bank's statement
  once. A movement that was booked twice leaves it off by that amount. It can only have
  happened if a person approved the second one, and the signed log says who and when.

**Get it**

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
```

Everything else is as in 0.4.0.

## 0.4.0, 2026-12-31

laicai is an exact ledger that posts a million real payments a second, and a gateway that
lets AI agents work on it. In 0.4.0 the server keeps answering while the disk writes, agents
can try a booking on a copy of the books, and an auditor can check that
a history leaves out no answer the log links to. It also closes five security holes in 0.3.0, so please update.

**Speed**

| | laicai 0.4.0 | Beside it |
|---|---|---|
| [Real payments a second, each batch on the disk](docs/benchmarks/ledger.md) | **1,059,164** | TigerBeetle as a single copy: 218,811 |
| The same with twenty million payments | **1,367,488** | 208,558 |
| [Matching orders on 75 trading sessions](docs/benchmarks/market.md#seventy-five-sessions-nobody-had-raced) | **first on all 75** | seven other order books |
| [Cancelling a whole day's debts](docs/benchmarks/clearing.md) | **9.0 times as fast** | the better of OR-tools and LEMON |
| [One balance after a kill, the ledger alone](docs/benchmarks/ledger.md) | **3.4 milliseconds** | SQLite 1.7 milliseconds, PostgreSQL 17 seconds, TigerBeetle as a single copy 30 |
| [Sixteen agents at once](docs/benchmarks/server.md#040-beside-030) | **1.55 times the answers** | laicai 0.3.0 |

**Security**

| | laicai 0.4.0 | Beside it |
|---|---|---|
| [A scammer's note, read by three AI models](paper/laicai.pdf) | worked in **0 of 120** tries | 71 of 120 without laicai |
| Attacks mounted by `laicai attacks` | **24 of 24** stopped | |
| [5,000 simulated offices with 86,261 disk faults](docs/EVALUATING.md) | **0 promises broken** | 53 of the 195 promises watched |

What laicai found in real payments, filings and trades is in [twelve
findings](https://zauberstern.github.io/laicai/stories.html).

**Get it**

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
laicai demo
```

One file for macOS on Apple silicon or Linux with glibc 2.39. The script checks
its digest; `gh attestation verify` tells you where it was built.

**What is new**

- **Answers while the disk writes.** The server used to stand still during a write. Now it
  answers others meanwhile, and still nobody is answered before the record is safe. Sixteen agents at once get
  [about half as many answers again](docs/benchmarks/server.md#040-beside-030). If other machines have to agree, on a disk that needs 5 ms
  one client waits half as long.
- **Five security holes closed.** An agent of 0.3.0 could not read a sealed amount, but it could guess one and
  hold the guess against its own receipts. Three more ways like that, and one
  question that stopped the server for everybody, are closed. [All five](#security-mended).
- **`what_if`.** An agent can book a sale, a purchase or a capital call on a copy of the accounts,
  by the rules a real one goes through, and see what the client would have
  then. Nothing is proposed.
- **`laicai history`.** It puts every answer to one
  question into a file, with a proof that none the log links to is missing. An auditor checks it with
  `laicai check-history` and one public key, without your log. That the server linked its answers honestly is what
  `laicai verify-log` checks, on the whole log.
  `laicai read-log --flow` follows one booking from the agent's first question to the
  name of whoever approved it.
- **Whose words shaped a proposal.** A person who approves is told which memo, which document or which
  other server stood behind it. A policy can refuse one of them by name.
- **Starting after a loss of power.** Where a power cut left a hole in the last thing written,
  0.3.0 refused to start. 0.4.0 recognises it, drops what nobody
  had been told yet, and starts.
- **Lending and forced closings.** `laicai net --cash-helps` says whom to lend a little cash to, so that the most debt cancels.
  On a day of real payments, read as debts, a dollar lent
  to the right people [cancelled 8 to 18](docs/benchmarks/clearing.md#a-little-cash-from-outside).
  When an account cannot pay, `laicai deleverage` works out who gives up what.
- **A market that answers in `laicai gym`.** A large order moves the price
  against you, by a rule [held against 48,277 slow orders](docs/benchmarks/gym.md#a-market-that-answers) of a real venue.
  A game can be copied in the middle to try another move. And language models can practise on
  made-up books, where only what the signed log shows is rewarded.

**Before you update**

- **Decide what waits first.** An older log does not say which proposals were shaped by a document,
  so whatever still waits when you update is marked as if it had been.
- **Keep your `LAICAI_PSEUDONYM_SEED`.** A log now goes on only with the one it was begun
  with.
- **Name `what_if` if you want it.** A token has to list it, and a policy of your own has to
  permit `Action::"what_if"`.
- **Approve the tools again** if you pin them: `propose_booking` takes at most sixteen sources
  beside its evidence, and there is a new tool, so the pins change.
- Journals and logs of 0.3.0 open as they are. We made some with the 0.3.0
  binary and went on with this one. Keep a copy of yours all the same. What an old
  log held before can still be guessed at from old receipts. If that matters to you, decide everything that
  waits, put the old log away safely, and start a new `--archive` on the old journal once with
  `--adopt-journal`. The new log starts with an empty memory: it knows no proposal, bank file
  or price list from before, so a payment in an old bank file could be proposed a second time.
- The log has a new entry, `{"event":"more"}`, around a signature in the middle of what is
  written at once. A program of yours that reads the log should let it pass.
- With `--archive`, a handle that an agent remembers from before a restart is refused.
- Records of `laicai gym` are of a second kind, which an older laicai refuses. Older
  records are read as before.

**What it costs**

- The log grows by about 100 bytes more for each answer, 16% for a short one.
- An agent alone on a quiet server waits about a tenth of a millisecond longer for an answer, 0.53 ms and
  not 0.43, and one that never pauses gets some 4% fewer. ([0.4.0 beside 0.3.0](docs/benchmarks/server.md#040-beside-030))
- With history on disk, large batches run 3 to 4% slower, and the slowest of 1,225 takes 27 ms where it
  took 38.

**What to know before using it**

- **A known bug, still.** With `serve --history`, a movement from a bank's file can be
  proposed again long after it was booked. It still waits for a person, who is
  not warned. Without `--history` it is refused as promised. Found by
  [@kirillspv](https://github.com/kirillspv), with a fix in
  [#56](https://github.com/zauberstern/laicai/pull/56).
- Nobody outside the project has audited it, and it has not yet run on a real
  client's books. [`docs/AUDIT.md`](docs/AUDIT.md) says where to attack first.
- One process writes. When its machine is lost, a person starts the next one.
- Settling trades on futures, `exchange-core`'s new pipeline is 1.4 times as fast as laicai. We said 1.1 with 0.3.0;
  that was one good day. In a [public matching
  benchmark](docs/benchmarks/market.md#the-public-benchmark-where-laicai-comes-last) laicai got every answer right and came last of four.

**How to help**

There are 195 numbered promises now, and [six races we
lose](CONTRIBUTING.md#races-laicai-loses). The
[contributing guide](CONTRIBUTING.md) has a first hour planned for you.

**Everything**

### Security, mended

- From the hashes on its receipts an agent could check guesses at the amount in a
  sealed notice, and at what another client's agent had asked or proposed. Every
  entry in the server's log is now filed under a secret salt. After an update the
  first answer to a question does not supersede older ones.
- When the gate objected to a plan, it told the agent why, down to the tax
  there should have been.
- While a proposal with a sealed amount waited, a refusal said how much cash
  was left.
- A plan could use a figure from a sealed notice as the number of its booking,
  which the answer repeats.
- One `check_trade` with an amount of forty digits stopped the
  server for everybody, if the client has investment guidelines. A number
  larger than about 10²⁷, its decimals counted in, is now refused wherever one is read.
- [What is left](docs/THREAT_MODEL.md) is in the threat model.

### What agents may do, and what people are shown

- `what_if`, a new tool. The tools are sixteen now.
- **A plan that books what a document said is marked as that,** whether or not the
  agent names the document. Before, a reviewer was not told, and approved it as if
  the agent had typed it.
- A reviewer is told which memo, document or server shaped a proposal. The log says it too.
- A true figure on the wrong day is marked in a draft: the value of the
  tenth is not that of the fifteenth, even if every digit is right.
- A plan carries at most a megabyte between its steps, and can no longer use up the server's memory.
- Fixed: a movement that the bank reported could be booked twice, if the agent
  did not give the bank's file as its evidence. A booking of an older version made that way is not recognised.
  A reviewer is also told if the file behind a trade does not report it.

### What a stranger can check

- `laicai history`, `laicai check-history` and `laicai read-log --flow`. Logs of older
  versions do not have the links that these need.
- `laicai check-policy <file> --prove` proves with a solver that a policy keeps
  what laicai promises, for every name there could be.
- The gate's arithmetic is proved, the order book for any order that meets up to two others,
  and that the ledger takes what the two-thread market calls certain. A proof that reaches nothing now fails.
- [Eight judges who share no code with laicai](docs/design/0007-the-campaign.md) tried to prove it wrong. They found
  one mistake, in the new check of drafts, and it is mended.
- Ten people ask a real server at once while it keeps being killed, and one order of one book has to
  explain all they were told.
- Threads are tested in orders drawn from a seed, so a race that fails once fails again.

### The server

- The books go on while the disk syncs, a flush goes to the other machines before this disk has
  it, and many answers share more of the work of a signature. As before, nobody hears anything before it is on the
  disk, and a flush counts nowhere before the server has it.
- A hole in the last flush is taken as a crash. Damage anywhere else still stops the server.
- Every batch waits a little for the thread that writes history, where one used to wait for all of it.

### Debts, payments and markets

- `laicai net --cash-helps` and `--lend`.
- `laicai pay --plan` and `--figures` say for each
  hour what no house could have settled more than with that money. On the
  middle day a house of 400 got to 83% of it by noon with the least money
  ([twenty real days](docs/benchmarks/clearing.md#a-payment-day)).
- `laicai deleverage` works out whose position is cut and by how much, and holds a venue's own cuts to the rule.
  On [three real events](docs/benchmarks/market.md#when-an-account-could-not-pay)
  the accounts that were left stood safer than the venue left them.
- `laicai odds` finds bets whose prices contradict what their venue says of them. In two months of a real venue there was
  [hardly anything in it](docs/benchmarks/strategies.md#bets-that-belong-together).

### The training ground

- `laicai gym serve --impact`: the price moves by the square root of what was bought, and with `--impact-fades` comes halfway
  back.
- `laicai gym measure` marks the gym's guess at whose order went against real
  queues. It withheld a quarter to a half of an agent's trades. `gym build
  --cancels drawn` errs less often; the old guess stays the default.
- Running games can be copied, and a step played at some tables only.
- An agent takes a rule's place only for what it gained on days kept for that. Without an edge one
  gets through in 3.7 of 100 cases, where it was 24.7.
- `laicai_gym.books`, a desk for language models. A small one that had made a client's wealth up learned there
  to look it up.
- [Ten ideas for agents that learn](docs/benchmarks/gym.md#ten-ideas-from-the-literature): four are in, and
  the six that missed are left out.

### Races, run again

- Orders, debts, payments, the ledger, the funds and the server were all raced again. On real payments laicai is 4.8 times as fast as a
  single copy of TigerBeetle, which is made to run as several, and 6.6 times with twenty million payments.
- Settling trades, laicai is 1.33 times as fast as
  two days before, and level with `exchange-core`'s new pipeline over 229 million orders.

### The welcome

- [A new front page](https://zauberstern.github.io/laicai/), twelve
  [findings](https://zauberstern.github.io/laicai/stories.html), and [words and figures](https://github.com/zauberstern/laicai/blob/main/docs/TELLING.md) for
  whoever presents laicai to others.
- [An evaluation plan](docs/EVALUATING.md) for companies, and
  [a comparison](docs/COMPARED.md) with other projects.
- A mistake on the site, fixed. It said that the simulator checks every promise. It checks fifty-three of the 195.

## 0.3.0, 2026-12-31

A waits for B to pay. B waits for C. C waits for A. Everybody is good for the
money and nobody is paid. Release 0.3.0 is for them, and for whoever stands
behind the agent that opened five hundred connections.

**Get it**

```sh
curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
laicai demo
```

One file for macOS on Apple silicon or Linux with glibc 2.39. The script checks
its digest; `gh attestation verify` tells you where it was built.

**What is new, as seven short stories**

- **Three debtors walk into a bank.** `laicai pay` is a payment house. A
  payment is final at once, or it waits, and those who wait for each other are
  let go in one instant, with a proof that nobody left waiting could have gone
  too. On twenty real days of stablecoin payments among 400 accounts, a day
  settled whole with 73% of the money it takes when nobody waits. The average
  dollar waited two hours for that. Beside three other open programs laicai was
  2.8 times as fast as the fastest with 400 accounts. With ten it lost every
  day ([the race](docs/benchmarks/clearing.md#the-payment-day-raced)). Try it on
  `examples/house.json`.
- **The pedant learns to round.** `verify_claims` checks every figure in an
  agent's letter, and used to object to "about 409,000 euros" and to the 500 in
  "S&P 500". On the paper's 72 letters its false alarms fell from 271 to 7. It
  still marked every wrong figure.
- **The guest who ordered everything.** One agent on 500 connections used to
  make its neighbour wait 306 ms for an answer. Now agents take turns and the
  neighbour waits 1.7. Sixty strangers sending a megabyte each took the server
  to 3 GB of memory; now it peaks at 14 MB
  ([how](docs/benchmarks/server.md#a-crowd-at-the-door)).
- **The office that opens before the coffee is ready.** 4,000 clients with
  546,744 holdings opened in 165 seconds. Now it is 5.3. `laicai market` is 8
  to 9 times as fast when many orders for one instrument wait together.
- **The money that changed hands on the way.** Swindle pays a mule, the mule
  pays Nephew. How much of what Nephew has came from Swindle? `laicai trace`
  answers with the least and the most it can be, and a proof. `laicai pair`
  finds which line of a statement is which of your book, `laicai fund` says
  which account pays which bill for the least, and whoever approves a capital
  call is shown if the same amount went to the same payee before
  ([the manual](docs/running/payments.md)).
- **The champion who asked for a harder race.** We used to say our order book was
  21 times as fast as the next one. That was the next of two we had tried. So we
  made it 1.2 to 2.6 times as fast as it was and invited seven engines to 229
  million real orders. It is 1.6 times the fastest of them, and ahead on
  all 75 sessions. Settling every trade as well, `exchange-core`'s new
  pipeline is level with it over all of them and still a little faster on futures
  ([the race](docs/benchmarks/market.md#seventy-five-sessions-nobody-had-raced)).
- **The strategy that looked rich and was broke.** `laicai replay` keeps a
  trading strategy's account through recorded days, with every fee booked, and
  closes it when it cannot pay. Of 26 rules, two passed, and the one ranked
  first goes broke when it trades on three of the seven weekdays. `laicai lag`
  asks whether a slow market can be caught. On Polymarket's five-minute Bitcoin
  markets it could, until 13 December. Both are replays, and no order was sent
  ([the strategies](docs/benchmarks/strategies.md#one-strategy-that-held),
  [the lag](docs/benchmarks/strategies.md#a-slow-market-and-whether-it-can-be-caught)).

**Before you upgrade**

- Journals and archives of 0.2.0 open as they are. We made some with the
  0.2.0 binary and went on with this one. Keep a copy of yours all the same.
- An agent that asks for far too much at once waits up to five seconds and
  then gets a `429` with `retry-after`. Clients should come again.
- Answers given together carry the same signed head, each with its own
  receipt. A program that took a head for one answer's alone has to change.
- `laicai market` writes the same commands with the same digest, but not the
  same bytes. Compare digests and not files.
- `laicai_request_seconds` starts earlier and reads higher for the same
  service. `laicai_wait_seconds` is new.
- A document that writes `1 330,00 EUR` with a space is no longer read as
  330,00. It is refused.
- A reviewer has to say `"reviewed": true` for a call that may have been paid
  before. A program that approves by itself will be refused there.
- Every command refuses a flag it does not know, and takes a file also after its
  flags. `laicai gym` alone says how it is used, and fails.
- For whoever builds on the crates: `Books::book` takes `&mut self`.
  `laicai_lens::{batch, many}`, `Semiring`, `Graph::accumulate`,
  `laicai_flow::label` and some seventy functions that only their own crate
  used are not public any more, or gone. `Vault::reveal` gives the text itself.

**What to know before using it**

- **A known bug.** With `serve --history`, a movement from a bank's file can be
  proposed again long after it was booked, because the check does not look at
  what has moved to the disk. It still waits for a person, who is not warned.
  Without `--history` it is refused as promised. Found by
  [@kirillspv](https://github.com/kirillspv), with a fix in
  [#56](https://github.com/zauberstern/laicai/pull/56).
- Nobody outside the project has audited it, and it has not yet run on a real
  client's books. [`docs/AUDIT.md`](docs/AUDIT.md) says where to attack first.
- One process writes. When its machine is lost, a person starts the next one.

**Come and break something**

Every promise has a number, and there are 177. A failing simulator seed replays
exactly, and `make fuzz` throws spoiled files at every reader. The
[contributing guide](CONTRIBUTING.md) now has a first hour planned for you, and
the [good first issues](https://github.com/zauberstern/laicai/labels/good%20first%20issue)
have finish lines. Thank you to
[@cschanhniem](https://github.com/cschanhniem), who read the claim checker
closely enough to notice that it let "070" pass.

**Everything, newest first**

Eleven books on graphs, payments and speed were held against laicai.
[What they asked, and what came of it](docs/design/0005-money-as-a-graph.md).

### Following money

- `laicai trace`: the least and the most of what one account received that can
  have come from another, with a proof, and what follows if the first money in
  is the first out.
- `laicai shapes --pattern` finds a pattern of payments you draw in a file.
- `laicai groups` finds accounts that keep each other busy and those without
  whom two sides have nothing between them. As a list of suspects
  [it is worse than counting partners](docs/benchmarks/payments.md#following-money).

### What a person who approves is shown

- An earlier payment of the same amount to the same payee, booked or waiting.
- Money that can have come from an account the office watches
  (`watched_accounts` in the office file).
- Whose account a notice says it is, beside the name on file.

### Statements, bills, debts and holdings

- `laicai pair` finds which line of a statement is which of a book, one or
  several, and says which pairs are sure.
- `laicai fund` says which account pays which bill for the least cost, or
  which bills cannot be paid and why.
- `laicai net --propose --oldest-first`, `--settle` and `--if-fails`.
- `laicai owners`, `laicai leans`, and exchange rates that contradict each other
  in `check-office`.

### The server

- `bytes_a_day` for a vendor's server, for each client: what goes beyond waits for a person.
- `laicai load --per-second` measures from when a call was due, with an
  interval for each quantile.

### The order book, and a claim withdrawn

- The order book is 1.2 to 2.6 times as fast as it was, on ten real sessions
  ([0060](docs/decisions/0060-the-best-price-is-kept-at-hand.md)).
- We said it was 21 times the next one. That was the next one of two we had tried.
  Beside five more it is 1.6 times the fastest, CppTrader, and ahead on all
  75 sessions.
- `exchange-core` 0.6.0 came out in December with a new pipeline. With it, it
  is level with laicai over those sessions and 1.8 times as fast on futures.
  As it comes, laicai is 1.5 times as fast.
  [All of it](docs/benchmarks/market.md#seventy-five-sessions-nobody-had-raced).

### Two threads for one instrument

- A ledger keeps ids that come in turn in a list and not in its index, which takes about a
  quarter off the time of an order on futures, and less elsewhere.
- In a program, `tandem` and `floor::piles` match one instrument on one thread and
  book it on another ([0062](docs/decisions/0062-the-matcher-runs-ahead-of-the-ledger.md)).
  With both, an order on futures takes half the time, and `exchange-core`'s new
  pipeline is 1.1 times as fast there and not 1.8.
  `laicai market` waits for the disk and does not use the second thread.

### Less of it

Then fifteen books on keeping code healthy were held against laicai.
[What they found](docs/design/0006-less.md).

- Exposures are answered about six times faster: 0.21 ms where it was 1.23, for
  21,381 lines ([0061](docs/decisions/0061-one-look-through-and-a-plain-one-to-judge-it.md)).
  The 976 million leaves a second we published were those of a kernel that no
  command used. It is gone, and so is the number.
- What our documents said about labels on every value was not so, and the labels
  are gone. A proposal that a stranger's text had a part in is marked, as before.
- The promises, the benchmarks and the manual are short pages that lead to one
  for each subject.

### Payments, letters, the server and strategies

- **A payment house**: `laicai pay`. A payment is final at once or waits in
  the ledger; payments that wait for each other settle together, as many as
  can be, with a proof; trades settle in both legs or neither; priorities,
  times, limits and money kept back; a day that closes with nothing undone;
  its figures, and a plan of how the day goes with less money. On twenty real
  days a house of 400 parties settles whole with 73% of the money it takes
  when nobody waits. Beside three other programs it gives the same answers,
  2.8 times as fast as the fastest with 400 parties and slower with ten
  ([why](docs/decisions/0054-a-payment-waits-or-is-final.md),
  [figures](docs/benchmarks/clearing.md#a-payment-day),
  [race](docs/benchmarks/clearing.md#the-payment-day-raced)).
- **A total everybody can check**: `pay --statements` gives each party a
  signed proof that its balance is counted, and `verify-balance` checks it.
- **Signed orders**: with keys in the house file, `pay` does only what the
  party whose money it is has signed, once. `sign-orders` and `order-key` are
  the signer's side
  ([why](docs/decisions/0055-an-order-is-signed-as-text.md)).
- **The simulator runs a payment house** beside the office, with crashes,
  damaged journals and orders nobody gave.
- **Closing out a party that fails**: `net --close-out`.
- **camt.053** is read from the inbox beside MT940.
- **The README and the site** open with the scammer who wrote to an agent, and
  the pictures show the payment race.
- **`verify_claims` no longer marks what is right.** The paper found it
  objecting to round amounts, to numbers inside the names of funds and
  issuers, and to one share that `exposure` shows. On the paper's 72 letters
  the false marks fall from 271 to 7, and every wrong figure is still marked
  ([0056](docs/decisions/0056-a-letter-may-round.md)).
- **An amount with spaces between its thousands is refused in a document**
  and not read as its last part: `1 330,00 EUR` was taken for `330,00 EUR`.
- **laicai can be installed without a compiler**: `scripts/install.sh` takes
  the latest release and checks its digest.
- **Whether a slow market can be caught**: `laicai lag` sends orders into
  recorded days and keeps their money in a book. On Polymarket's
  five-minute Bitcoin markets a replay says yes on the days recorded up to 13 December 2026
  and no since the 18th; resting orders, favourites and
  longshots were tried on the days since, and none was ahead ([how](docs/benchmarks/strategies.md#a-slow-market-and-whether-it-can-be-caught)).
  Five rules frozen on 395 million trades in all of Polymarket's markets
  made nothing that can be told from luck on the two months kept back
  ([how](docs/benchmarks/strategies.md#and-on-every-other-market)).
- **A strategy's account in the ledger**: `laicai replay` keeps a strategy
  through recorded days, funding and fees booked and its margin a
  reservation, and closes it when that cannot be held. One rule on crypto
  futures, of 26 judged on 2023 to 2026 after they were pushed, holds on every
  weekday ([how](docs/benchmarks/strategies.md#one-strategy-that-held)).
- **The training ground hears another venue.** A recorded day can carry a
  price from outside its market (`says` 5 in the rows `laicai gym build`
  reads), and an agent sees it now, a second ago and at the opening. With
  it the slow market became a task: agents first taught the fixed rule beat
  it on unseen days of the old engine, and none is ahead on the new one
  ([how](docs/benchmarks/strategies.md#agents-trained-on-it)).
- **Nobody at the door keeps the others out.** Tokens are checked before
  bodies are read, agents take turns at the books, and each has a share of
  the connections and the memory. Clients that never read, forged tokens with
  large bodies and one agent on hundreds of connections could each hold up
  everybody else. *New:* a 429 for an agent that asks for too much at once.
- **One signature for a flush** and answers that are moved and not copied:
  two thirds to nine tenths more calls a second with many connections.
  *Changed promise:* answers given together carry the same signed head, each
  with its own receipt. Archives written before open as they are.
- **A server that is told to stop** answers what it was asked and exits with
  0. A container gets that far too: it used to ignore `SIGTERM`.
- **Memory** grows by about a hundred bytes a call, and not by nearly four
  hundred.
- **`laicai_request_seconds`** counts from when the request was read, and so
  is higher than it was for the same service. `laicai_wait_seconds` is new.
- **`make fuzz`** runs every reader of outside bytes under a fuzzer.
- **Large offices open in seconds.** Securities are found by ISIN in an
  index: 45,466 of them with 546,744 holdings open in 5 s, where it took
  165, and a file of prices for them holds the server up for 51 ms, where it
  was 5 s.
- **`laicai market` shares a flush** between orders that wait together, and
  is 8 to 9 times as fast on one market's orders, made from real fills. *Changed promise:* the
  same orders still write the same commands with the same digest, but no
  longer the same bytes, since a journal records which commands shared a
  flush. Journals written before open as they are.
- **`laicai report --every-client`** prints everyone's report from one
  reading of the journal.
- **A large inbox** no longer slows every request. With more than 256 files
  in it a new one may be seen up to a second later.
- **`performance` and `propose_booking`** no longer take longer because the
  office knows more securities.
- **The paper is written anew**, as *Keeping Exact Books with Inexact Agents*
  ([`paper/laicai.pdf`](paper/laicai.pdf)): six theorems with proofs, three
  new experiments with their raw results, and a program that prints its
  figures from them.

## 0.2.0, 2026-12-26

The first release was a gateway in front of a book. This one is the rest of
the building.

- **A market** whose waiting orders are reservations in the ledger, for one
  instrument or thousands: `laicai market`.
- **A clearing house** for debts that run in circles, with a proof that no
  more could be cancelled: `laicai net`.
- **A payment watch** that shows loops, spreads and gatherings to the person
  who approves: `laicai shapes`.
- **A training ground** for trading agents, on recorded days: `laicai gym`
  and `extensions/gym`.
- **A bank's own files**, taken while the server runs: SWIFT MT535, MT536 and
  MT940, prices by day, and capital calls held to the bank details on file.
- **Copies on other machines** that must agree before anyone is answered:
  `serve --replicas`.
- **Funds that own each other**, solved exactly, where 0.1.0 refused them.
- **The books in SQL**, through a DuckDB extension.

**Before you upgrade**

- `nav` and `custody` answer with the largest positions and hand out the rest
  in pages. A caller that read everything from one answer now asks for more.
- `valuations.known` in an office file is refused; give dated `prices`.
- A flag laicai does not know is an error, and so is a second process on the
  same journal.
- Building it needs Rust 1.89. A `--history` directory is built again on the
  first start. Journals and archives of 0.1.0 open as they are, with the office
  file they were begun with. The fictional office built into the binary has
  other bookings now, so a journal begun on that one is refused; begin a new
  one.

**What to know before using it**

- Nobody outside the project has audited it, and it has not yet run on a real
  client's books. [`docs/AUDIT.md`](docs/AUDIT.md) says where to attack first.
- One process writes. When its machine is lost, a person starts the next one.

**Everything, newest first**

- Nearly every race was run again on the code of this release: the six records
  of trading, both ledger races, netting, fund look-through, and payment shapes
  on two of three datasets. The figures in the entries below are the ones of
  their day. Over six records of real
  trading, 424 million orders, the settled market with four threads is 1.47
  to 2.16 times `exchange-core` in its default configuration and ahead on 267
  of 268 days and sessions; with one thread
  it is 0.58 to 0.94 times it
  ([benchmarks](docs/benchmarks/market.md#a-market-on-six-records-of-real-trading)).
  On ten million real payments the ledger posts 4.6 times as fast as
  TigerBeetle, and is faster in 237 of 252 comparisons
  ([benchmarks](docs/benchmarks/ledger.md#the-same-race-on-real-payments)).
- A capital call or a fee that would complete a shape among the client's
  payments of thirty days says so to its reviewers: `completes`
  names the loop, the spread or the gathering and lists the payments that
  make it. Such a proposal is approved with `"reviewed": true`, by somebody
  who was shown what it completes now, or not at all. The agent that proposed it is told nothing. Entries on decisions
  in the log have a `salt`, and what the reviewer was shown.
- `laicai shapes --payments <file>` reads payments in order of time and
  prints the shapes each one completes among those before it. `--figures`
  prints whole numbers for every payment instead, to train a model on.
- `laicai_gym.teach` trains an agent that starts as a simple rule: every
  other choice is tried at moments of games the rule plays, in a replay
  of the very game, networks learn what each choice is worth, and the
  agent leaves the rule only for a choice worth over $2 more than the
  rule's own, and is kept only if it then beats the rule on days it was
  not fitted on. On the twenty test days it does not beat TWAP ($0.78 a
  game behind, 2.20 behind to 0.63 ahead), where PPO from nothing lost to
  it by $3.70
  ([0048](docs/decisions/0048-an-agent-starts-as-a-rule.md),
  [benchmarks](docs/benchmarks/gym.md#starting-from-the-schedule)).
- The settled market is faster on days of thousands of instruments: 1.25
  times with four writers and 1.55 with one, over five days, and it holds
  under half the memory. Four writers are now ahead of `exchange-core` on
  the two days of 2026 they used to lose, and level with it on one of them
  when it is configured for latency. With orders taken in rounds of
  16,384 they are 1.55 times its default configuration and 1.82 times that
  one, and ahead of both on each of the five days
  ([benchmarks](docs/benchmarks/market-earlier.md#when-a-day-has-thousands-of-markets)).
  Over the busiest day of every month from 2022 to 2026 four threads are
  2.07 times `exchange-core` where they were 1.52, and ahead on all 71
  days where it was 69. One thread is 0.86 times it, and was 0.41
  ([benchmarks](docs/benchmarks/market-earlier.md#all-71-days-again)).
  A transfer is kept in 64 bytes and every one is still there
  ([0046](docs/decisions/0046-a-transfer-is-one-cache-line.md)).
- In `laicai-book`, `Book::transfer`, `open_reservations`, `postings` and
  `postings_of` give values where they gave references, because the book
  no longer keeps those structs. Reading the whole history of a book in
  memory takes two to seven times as long as it did.
- The settled market is about a fifth faster with one writer, on a day of
  orders that the search for the change never saw. What it answers and
  writes is the same to the byte. `scripts/faster.py` is the judge that
  decided what to keep.
- `laicai market` runs several instruments at once: `--venue` and
  `--journal` once for each, and `instrument` on every line of orders.
  `--writers` says how many threads, one for each core if it is not
  given. Answers come in the sequence of the lines, and journals are the
  same to the byte whatever the number.
- Nobody has an instrument of their own on that floor: orders are taken a
  round at a time and the longest pile goes to the first free thread
  ([0043](docs/decisions/0043-the-longest-queue-goes-to-the-first-free-thread.md)).
  On four days of Hyperliquid's own perpetuals, where a few contracts are
  most of the day, four threads are 1.49 times what they were with the
  instruments dealt out by number, and went from behind `exchange-core`
  to 1.09 times its default configuration
  ([benchmarks](docs/benchmarks/market-earlier.md#when-a-few-instruments-are-most-of-the-day)).
- `laicai market`: a continuous market in one instrument, settled in the
  book. An order that waits is one open reservation and is kept nowhere
  else, so a restart reads the order book back from the journal. Price
  then time, at the waiting price; nobody trades with themselves; an
  order sent twice under its key happens once. A new crate,
  `laicai-market`, and a section of promises, K1 to K9
  ([0033](docs/decisions/0033-an-open-order-is-an-open-reservation.md)).
- The market's order book keeps the orders at a price as a chain, and a
  cancel no longer searches. `scripts/race-market` races it on two real
  days of Polymarket orders against lobster, orderbook-rs and
  exchange-core, with every engine held to the same trades: the order
  book is three times lobster, the settled market with a writer for each
  instrument is ahead of exchange-core, and with one writer it is behind
  ([benchmarks](docs/benchmarks/market-earlier.md#the-market-on-a-real-day-of-orders)).
  On the chain's own record of trades, where every order trades, the
  order book is ten times lobster.
- An order that trades, and whose trader can cover all of it, pays the
  orders it meets directly and is no longer held first: three transfers
  for a fill where there were five
  ([0038](docs/decisions/0038-an-order-that-trades-pays-directly.md)).
  On the chain's record the settled market with four writers went from
  level with exchange-core to 1.17 and 1.21 times it on two days raced
  thirteen times, and 1.52 times it over the busiest day of every month
  from 2022 to 2026, ahead on 69 days of 71. One writer went from a
  quarter of exchange-core to a third and is still behind.
- `laicai balance` says what one account holds from the last checkpoint and
  the end of the journal, 0.9 ms after ten million payments, and changes
  nothing. In the library, `Starting` does the same while the rest of the
  book comes back. The checkpoint in a `--history` directory has a new
  format, so the first start after this upgrade builds the directory again.
- A new journal's name is made durable with the first bytes in it, no
  longer when it is opened.
- The race was run again. On real payments laicai is faster in 243 of 252
  comparisons, where it was in 230.
- `laicai gym` is a training ground for trading agents: many games at
  once among the orders of a recorded day, in the market's own order
  book, with every trade and fee of an agent booked. `gym build` makes
  a day from a file of rows, `gym serve` plays over standard input and
  output, with `--record` so that it survives being killed, and `gym
  check` plays a record again. `extensions/gym` is the Python side:
  two tasks and a benchmark of twenty unseen days, PPO, and
  environments for Gymnasium and OpenEnv; `make gym` checks it.
- A clearing longer than one chain, which is 70,000 transfers, is no
  longer refused. It is split into whole loops and booked as several
  chains, up to 256. The book is fair after each, and a run that dies between two is
  finished by the next. All twenty real days now clear, in one to five
  chains, where five did; the largest, 382,310 debts, goes through `laicai
  net` in fourteen seconds
  ([0049](docs/decisions/0049-a-large-clearing-is-several-fair-ones.md)).
  Promise C3 says so.
- `laicai net` cancels debts that run in loops among the parties of a
  circle, with nobody paying or with the cash some of them offer. It
  finds the most there is to cancel and proves it, an agent proposes it, a
  person approves it, and it is booked as one chain or not at all. Every
  party gets a statement with a receipt. New promises C1 to C7
  ([invariants](docs/invariants/clearing.md#debts-around-loops)), and
  `scripts/race-netting` races it against OR-tools and LEMON on twenty
  days of real payments ([benchmarks](docs/benchmarks/clearing.md#debts-around-loops)).
- `extensions/duckdb` is a DuckDB extension that reads a journal, and
  the settled history beside it, where they lie: `laicai.journal`,
  `laicai.accounts`, `laicai.transfers` and `laicai.postings` are
  tables to ask in SQL, worked out by the book's own code and changing
  nothing. It is a crate outside the workspace; `make tables` checks
  it.
- `serve --replicas <address,...>` answers only once enough machines
  hold the record, and `laicai replica` is such a machine: it keeps
  copies of the journal and the log that a server can be started from.
  `--agree` says what is enough: `majority` (the default), `group` for
  more than half of the server's own data centre, or `all`. A replica
  that was away is sent what it missed; a server that cannot reach
  enough stops without answering, and does not start. A copy counts as
  the last whole state its machine acknowledged, and `laicai replica
  --to <directory>` says how much that is.
- `performance` keeps each client's daily values and the return linked
  from them, and brings them forward by what changed: a corrected price
  values its day and the days up to the security's next price, for the
  clients who hold it, and a booking its day and those after. A
  question asked again values nothing. The answer's new `refresh` says
  which way was taken and how many days were valued and linked again.
  The figures are the same as before, to the last digit.
- A price has a day. An instrument's `prices` in the office file give
  what it cost on other days than the file's, and a file of prices
  dropped into `serve --inbox` (`date;isin;currency;price`) is taken
  while the server runs, books nothing, and is in the signed log, so a
  restart has it. `nav` takes `on` and says what the client was worth at
  the close of that day, each holding at the last price given for that
  day or one before it. `performance` is measured on those values and on
  the money the book says came or went.
- **Changed:** `valuations.known` in an office file is refused. Values
  are worked out and no longer handed in; keep `reported` and
  `flows_at`, and give dated `prices`. `performance` answers with
  `carried_forward` and, on request, `values`.
- `read_document` reads capital calls, and a call proposed from its
  notice is held to the bank details on file. A private holding's new
  `pay_to` in the office file lists the IBANs it is paid into; a notice
  that asks for payment anywhere else, or names no account, is booked
  only when two different people have approved it. `/review` answers
  `waits_for_a_second_person` after the first.
- `serve --inbox <directory>` takes a custodian's files while the server
  runs: SWIFT MT535 (holdings), MT536 (movements) and MT940 (cash). A file
  is filed with the client whose account it names (the new `account` key
  of a custody entry in the office file) and books nothing. `reconcile`
  takes a filed statement as `document` and says which lines differ, and
  `read_document` reads one movement of an MT536 for `propose_booking`,
  where a person decides. The same file a second time, under any name,
  changes nothing, and a movement is booked once however many files
  report it.
- A refusal of a plan's step no longer says why when the step was given
  figures read off a document; the reason is in the log. A reading that
  does not match its evidence is told so without the figure repeated.
- `propose_booking` takes a `purchase` and a `sale`. Units, cost and cash
  move together once a person approves; cost is the client's average for
  the security, and a first purchase opens the accounts it needs. One
  booking of a security's units or cost waits at a time, splits included.
  What is built next, and in what order, is in
  [`docs/design/0003-what-comes-next.md`](docs/design/0003-what-comes-next.md).
- `nav` and `custody` answer briefly. They list the largest positions,
  twenty-five for `nav` and five for each custodian, and give `holdings`
  and `held` for everything; `top`, `skip` and, for `custody`,
  `custodian` reach the rest. For a client with 2,000 holdings at twelve
  banks the answers are 2 KB and 7 KB where they were 386 KB and 574 KB.
  **A caller that read every position from one call now asks for pages.**
- `exposure` rounds its total once. It could be a cent away from
  `breakdown` for a client holding a fraction of a fund's unit.

**Measured**

- The market race on five more records: Hyperliquid's orders as they
  were sent, Hyperliquid's fills, Kalshi's trades, a second record of
  Polymarket and the record of its second exchange, 368 million orders
  over 197 days and sessions.
  The order book alone is never less than 12 times the other Rust
  books on any of them. The settled market with four writers is 1.39 times
  `exchange-core` on the real orders and 1.25 on Polymarket's second
  exchange, level with it on the other fills, and behind it on the
  largest days. `scripts/race-market` reads all five,
  and `docs/BENCHMARKS.md` has every table.

**Fixed**

- `--archive` pointed at a file that is not an archive cut it back to
  nothing. Such a file is refused and left as it is.
- A flag that does not exist, one without its value, one given twice and a
  word too many are errors, for every command. They were passed over, so
  `serve --polcy rules` served by the shipped rules. **A script that passed
  a flag laicai ignored now fails.** `laicai <command> --help` prints what
  that command takes, and `laicai --version` the version.
- A second process on a journal, an archive, or the directory of a replica
  or a standby copy is
  refused before it touches anything. Two at once wrote over each other
  ([0051](docs/decisions/0051-one-process-writes-a-file.md)). This needs
  Rust 1.89 to build.
- A replica reached under two addresses was counted twice by `--replicas`.
- A venue with more traders than one journal frame holds is refused before
  its journal is begun, not halfway.
- `balance` works on a journal it may read and not write, and `report`
  prints the number of each account.
- `exposure` could overflow and end the server for a client worth more than
  about 10²⁰ in cents.
- Errors about archives and capabilities are sentences, and `verify-log`
  on an archive without a signed head is an error.

- A whole amount from 1900 to 2100 was taken for a year even with its
  currency beside it, so `verify_claims` passed "2000 EUR" whether or not
  anything backed it. A year on its own is still a year.
- Funds that hold each other are looked through. They used to be refused;
  now what each of them holds in the end is solved for exactly, whatever
  the length of the ring, and `exposure`, `breakdown`, `check_trade` and
  `overview` name such funds under `funds_holding_each_other`. Only funds
  that hold nothing but each other are still refused, by name. Flattening
  a quarter of the fund market takes 107 ms where it took 381.
- What funds hold can be filed while the server runs: a file of
  `date;fund;isin;weight` in `serve --inbox` replaces what those funds
  held, works out again only what depends on them, and is in the signed
  log, so a restart and `reproduce` have it.

## 0.1.0, 2026-12-24

The first release: a gateway between AI agents and books of account, in
one binary for Linux (x86-64 and Arm) and macOS (Apple silicon).

**What is in it**

- A double-entry book, exact to the cent, with a journal that survives a
  crash. It remembers when it learned each thing, so any past day can be
  read as it was known then. `serve --history` keeps settled history on
  disk.
- Fifteen tools for agents over MCP, on stdio or over HTTP for many agents
  at once: what a client has and where, look-through exposure, returns,
  holdings without a price, a trade held against the mandate.
- Proposals that wait for a person. Accounting rules check each one, and
  untrusted text reaches the agent as handles, never as words.
- Signed capabilities that expire and can be revoked, or your company's
  own login, under a Cedar policy you can read and replace.
- A receipt for every answer, from a signed log that anyone can audit with
  one public key.
- Other vendors' MCP servers behind the same door, their tools pinned.
- Ways to check up on it without the server: `verify-log`,
  `check-journal`, `witness`, `reproduce`, `report` and `recheck`.

**What to know before using it**

- Nobody outside the project has audited it. `docs/AUDIT.md` is written
  for whoever wants to.
- It is one process with one writer. It does not replicate and does not
  terminate TLS. Prices and other reference data are trusted as given.
- Until 1.0, commands, tool definitions and the office format may change
  between minor versions. Journals and archives written by this release
  will be read by every later one.
- It is new: the first commit is from 21 December 2026. Do not take it on
  trust: `docs/INVARIANTS.md` names the tests, simulator checks and proofs
  that hold each promise.

`docs/RUNNING.md` is the manual, and `docs/BENCHMARKS.md` has every
measurement with its method, including the races laicai loses.

## Before 0.1.0

What changed while it was being built, for anyone who ran it from source.

The first cut. Everything is new:

- An exact double-entry book with two-phase transfers, linked chains,
  cells, bitemporal reads and a crash-safe journal.
- Look-through exposure over funds of funds, maintained incrementally.
- An accounting gate for dividends, returns of capital, splits and fees.
- Labels, sealed memos, signed capabilities and a Cedar policy.
- A Merkle audit log with receipts, freshness proofs, an archive auditor
  and a claim checker for numbers in prose.
- An MCP server speaking the 2026-07-28 revision over stdio.
- A deterministic simulator, and the `laicai` command line.

Since then:

- A damaged last record is no longer taken for a crash. One flipped bit
  there used to drop an acknowledged booking and report that every
  invariant held; now nothing opens on it.
- The signed log records the journal's position, and a restart compares
  the two. A booking whose approval never reached the log is taken back,
  on the record. `check-journal` takes `--archive` and `--notary` to make
  the same comparison, and `serve --adopt-journal` accepts a restored file.
  A deployment that already keeps both files needs that flag once, at its
  first start on this version: its log says nothing of the journal yet.
- A new journal or archive has its directory synced too, so a power cut
  cannot take away the file's name.
- The journal's frames are chained, and know their batch and their place in
  it (`LCJ4`). Journals in the earlier formats are read and carried on. Do not open a new
  journal with an older build: it would take the new frames for a torn
  tail and cut them off.
- Batches of eight or more in the journal are packed to the bit, which takes
  about a tenth of the space. A journal packed by column, as they were for a
  while, is read and carried on. An older build refuses the new one.
- History on disk is packed the same way and takes a third less, and a
  statement of one account follows links from movement to movement: 7 µs
  where it was 26. The first start with `--history` after this upgrade
  builds the directory again from the journal and says so. It needs room
  for both until it is done.
- The signed log records its own digest every 2,048 entries. A restart that
  finds the file unchanged up to there does not check its signatures
  again, which for 200,000 answers takes 0.2 s in place of 5. Any change
  to the file is found as before.
- A restart puts the accounts in place on every core, and so does the
  look-through with the graph of funds, which is six times as fast.
- `laicai serve` answers one agent at a time a quarter faster: a thread
  that was just busy looks for more work for a moment before it sleeps.
- The race runs on real payments too, with laicai behind a socket and with
  account statements timed.
- `serve --history <dir>` keeps settled history on disk: sorted files of
  checksummed pages, merged in the background, and a checkpoint the signed
  log names. The time and memory the book needs to come back then follow
  the number of accounts and not the length of history. Without the flag nothing
  changes. The files are derived from the journal and can be deleted.
- The `state` digest that `check-journal` and `check-office` print is
  computed differently, so that it can be read from disk in one pass. Do
  not compare one with a digest printed by an older build.
- `laicai sim` runs a seed per core.
- The book keeps its rows in arrays that grow a block at a time, found by a
  small index, in place of the standard maps. It is two to three times as
  fast on large books and no batch waits for a table to double.
  `Book::postings` returns an iterator and no longer a slice.
- Small batches are written into journal space zeroed beforehand, so a sync
  need not record a new file size. A journal file ends in up to 4 MiB of
  zeros, which a start cuts off.
- The operating manual moved from the README to `docs/RUNNING.md`.
- The published time for a call, 35 µs, is withdrawn. Logging who asked
  what added about 19 µs to each on the machine where both were measured;
  `docs/BENCHMARKS.md` has the figures.
- The ledger is raced against TigerBeetle, SQLite and PostgreSQL, each
  through its native client (`scripts/race`). The earlier ledger figures,
  which drove the databases from Python, are withdrawn.
- CI runs the site's receipt tests, which a newer Node had been failing
  to find, and splits its thousand simulator seeds over four machines.
  `scripts/sim.sh` does the same over the cores of one.
- The coding agents' hooks see committed work, new files and worktrees,
  and `scripts/test_hooks.py` proves each of them can object.
- `laicai recheck`: works a client's net asset value out again from
  statements, prices and rates signed by the banks and price sources
  themselves, and notices an account that was left out. The claim may
  come from any system. `laicai sign` and `laicai pack` make the files,
  and `site/recheck.js` is a second checker in another language.
- A call no longer slows down with the number of different questions
  asked before it. The freshness map is a trie, where it was a sorted
  list rehashed whole for every new question; after 15,000 different
  questions a call takes about what the first one did. Archives have a
  second format for it, and those in the first still audit. Receipts
  changed shape: `fresh` carries `bits` and `path`.
- The log says who was told what. Each answer is preceded by an entry
  naming the agent, the client, the tool and the question, and
  `laicai read-log` prints them. `laicai proxy --agent` names the agent
  for a proxied server's log.
- A restart keeps the review queue. What was waiting for a person is put
  back from the journal and the archive, findings and all.
- A client can be added to an office file after its journal was begun,
  and is opened in the book at the next start.
- A full server makes room for a new connection by closing the one that
  has waited longest, so silent connections no longer lock everyone out.
- An agent's own second reading no longer makes a proposal routine. It
  goes to review, and the reviewer is told whose the readings are.
- An office file carries statement lines (`transactions`) and notices
  (`documents`). Their memos and texts are sealed and reach an agent as
  handles, which until now only the demo office had any of. The
  `transactions` tool lists the notices.
- The server no longer holds the seed that signs capabilities. It checks
  them with `LAICAI_ISSUER_PUBLIC`, which `laicai issuer-key` prints, and
  refuses to start with `LAICAI_ISSUER_SEED` in its environment.
- Capabilities can be revoked: `laicai revoke` adds one, or everything
  made out to one name, to the list `serve --revoked` reads.
- `serve --policy <file>` serves by a deployment's own Cedar rules, over a
  floor of `forbid`s no file can lift. `laicai policy` prints the shipped
  rules and `laicai check-policy` says who may do what.
- Over HTTP an expired capability is answered with 401 and not with a
  refusal inside a 200, so that a client knows to get another. The attempt
  is logged as before.
- `serve --servers <file>`: other vendors' MCP servers behind the same
  address, tokens and log as the books, for many agents. Each tool is
  pinned and either allowed or held until a person lets the call go. A
  capability or a login rule has to name `servers` among its tools.
- A vendor's server that does not answer within a minute is given up on,
  and none is handed laicai's own environment. Both hold for `laicai
  proxy` too: a vendor that is itself configured through `LAICAI_…`
  variables needs them in its command.
- `serve --sso <file>`: agents and people can come in by the company's own
  login. laicai checks the provider's access tokens, publishes the
  protected-resource metadata MCP clients look for, and maps claims to
  clients and tools by rules in a file.
- `/mcp/<client>` and `/review/<client>` name the client a request is for.
- The proxy reads a vendor's errors as it reads its answers: one holding
  something marked sensitive is withheld, and every error is logged.
- `serve --listen`: MCP over HTTP for many agents, a session each over
  one ledger and one log, with `/metrics` and `/healthz`; `laicai load`
  to measure it.
- The server syncs once for all the answers waiting, and holds each
  reply until its record is on disk. Durable throughput follows the
  number of agents asking instead of the speed of one sync.
- `laicai proxy`: laicai in front of another vendor's MCP server. The
  agent sees only tool definitions an operator pinned, a definition that
  changes is withheld and logged, and every answer gets a receipt.
- `serve --office <file>`: an office read from one strict JSON file in
  place of the built-in fictional one, and `laicai check-office` to
  validate a file. `examples/office.json` is the fictional office in
  that format; `scripts/corpus.py` writes synthetic ones of any size.
- Custodians. A holding and a cash balance are kept at a named bank,
  in the book itself; `custody` shows a client's worth bank by bank,
  adding up to `nav` to the cent, and `reconcile` holds a bank's
  statement against the book line by line. A booking says which bank
  it happened at, and a dividend moves cash only there.
  `examples/three-banks.json` is a family with three.
- Holdings without a price. A commitment to a private fund is in the
  book: what was promised, drawn and is still callable, beside the money
  paid in and sent back. Capital calls and distributions go through the
  gate, and a call beyond the promise is refused, counting calls still
  waiting. `private_assets` reports each holding with the manager's
  last valuation and its date, the multiples, and an internal rate of
  return given as two bounds the true rate lies between; when more than
  one rate fits the cash flows it names none.
- `overview`: the first screen of a client portal in one call. Wealth
  with its listed and private halves, cash against what can still be
  called, worth by bank, the largest issuers, breaches. Its parts are
  asked through the same door as any call, so a session without one of
  them does not get it by asking for the page.
- laicai beside DuckDB, SQLite and PostgreSQL on public data: a quarter
  of the SEC's fund filings for look-through. `scripts/real/bench.sh` downloads, prepares, runs and redraws.
  Results, method and the round laicai loses are in
  `docs/BENCHMARKS.md`.
- What the real filings found. Two funds that own each other: a cycle
  now names the funds in the ring, where it used to name every fund
  stuck behind it as well. A market 650,000 issuers wide: `Graph::exposure`
  reads only the issuers a portfolio reaches, where the dense kernel
  read them all. And flattening a fund of a quarter of a million lines
  is one sort now, not a quarter of a million insertions.
- `laicai follow`: a standby copy of a journal and an archive that
  grows only by what replays, audits and continues what it held.
- The book threads each account's movements together, so one account's
  history is read without anyone else's.
- The journal and archive formats are pinned by files written once and
  kept: a later change that cannot read them fails the build.
- A container file, a systemd unit, and a release workflow that rebuilds
  each binary twice more and compares before attesting it.
- An exhaustive check of the book in a small scope: every history of
  four commands over two accounts, about 119,000 of them, against a
  second telling of the rules.
- A receipt verifier in plain JavaScript (`site/verify.js`), with its
  own BLAKE3, held to the Rust by shared vectors and by the real
  server's answers. The site checks a sample receipt in the browser.
- `laicai check-journal`: replays a journal read-only, checks the book
  it rebuilds and prints a digest of all of it, for comparing copies.
- `verify-log` and a restart check the log's signatures on every core.
- Reviewers have capabilities of their own (`laicai token --reviewer`)
  and an endpoint, `/review`, to see what waits and decide it. Decisions
  are entries in the signed log, with the reviewer's login.
- Four more tools: `breakdown` (by country, sector or currency, net of
  hedges, consolidated across owned entities), `performance`
  (time-weighted and modified Dietz, with restatements explained),
  `check_trade` (a trade against the mandate before it exists) and
  `calculate` (exact arithmetic on figures already served).
- The claim checker knows what a figure measures. A percentage is no
  longer backed by an amount with the same digits, nor euros by dollars.
  It reads bracketed negatives and `TEUR`, and lists dates the session
  never served.
- `propose_booking` takes evidence: where in the source document each
  figure stands. A figure the document does not state there is refused.
- `read_document` and `run_plan`: the gateway reads a dividend notice
  and a plan carries what it read to the gate, so the figures never
  pass through the model.
- Witnesses countersign log heads and keep the evidence of a fork;
  `laicai witness`. A log now continues across restarts.
- Refusals are entries in the signed log.
- `laicai attacks`: twenty-four attacks from the threat model, mounted.
- Policies are validated against a schema when loaded.

- `laicai report`: a client's cash and units for any day, as the book
  knew them at any moment, with what was restated since.
- `laicai reproduce`: an archived answer asked again of the books as they
  stood, from the journal, and compared. The simulator does it to a
  sample of its own answers at the end of every run.
- Machine-checked proofs, with Kani, of the book's arithmetic, of
  rounding, and of the verifiers behind receipts and witnesses.
  `scripts/prove.sh` runs them and `scripts/prove_gates.py` shows they
  can fail.

Fixed, each with the test that reproduces it: cash in a currency other
than the one a client reports in was left out of their net asset value;
arithmetic at the edges of
`i128` in rounding, allocation, valuation and look-through; a position
with no exchange rate valued at zero; `31 February` accepted as a date;
a split ratio of zero reaching the gate; a consistency proof from an
empty tree accepting any root; a witness blind to a second freshness
root; a handle with more than one spelling; `.5 million` read as five
million; a concentration breach dropped when the share was beyond
counting; the share of a very large position shown as nothing; unmapped
exposure missing from a short list; a retried partial post taken for a
full one; the ledger audit overflowing on its own sums; `4,3` accepted
for 4.35; the first of two figures under one label of a notice read as
the figure.
