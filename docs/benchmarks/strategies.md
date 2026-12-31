# Trading, replayed

What a slow market was worth, and one strategy that held. No order was sent.
[All races at a glance](../BENCHMARKS.md), with the machines and the method.

## A slow market, and whether it can be caught

When Bitcoin moves on Binance, the quotes of Polymarket's five-minute
Bitcoin markets are wrong until somebody changes them.
[OpenMarket](https://arxiv.org/abs/2607.26245) measured a median of 347 ms
in the spring of 2026, among the 28% of moves that were answered at all. It
claims no profit. Could somebody with laicai have taken that? **On the
recorded days up to 13 December, in a replay, yes. Since 18 December, no.**

| | 17 Oct to 8 Nov, 10 to 13 Dec | 14 to 18 Dec, 15:00 UTC | 18 Dec, 16:00 UTC, to 28 Dec |
|---|---:|---:|---:|
| Recorded days | 27 | 5 | 11 |
| Quotes answered, median | 272 ms | 75 ms | 39 ms |
| Order matched after | 160 ms | 160 ms | 110 ms |
| Orders sent | 1,892 | 1,572 | 1,689 |
| Cents an order, by the quotes 30 s later | **+5.13** (3.8 to 6.5) | +0.16 (−0.1 to 0.4) | **−0.26** (−0.7 to 0.2) |
| Cents an order, by how the round ended | **+4.53** (3.4 to 5.7) | +0.56 | **−0.68** (−2.1 to 0.3) |
| Days up | 26 of 27 | 3 of 5 | 3 of 11 |
| The same orders a minute late | −1.94 | −1.73 | −1.99 |
| The test | passed | cannot pass | failed |

Cents are for a share, after the taker's fee, and an order that bought
nothing counts as zero. Ranges are 95%, from `judge.py`, with days as the
unit. The record has no days from 9 November to 9 December. Five days
cannot pass the bar whatever they hold, so the middle column decides
nothing; it is there because the change is in it.

**Method.** The [test](../../scripts/lag/PROTOCOL.md) was committed before any
result was seen: which days, which moves, the delays, the fee and the bar.
What was changed afterwards is listed at its end. An order is sent when a
move of five basis points in a second has reached the recording machine,
at the ask that machine had last heard, for what was shown there and at
most 100 shares. It is met with the book as it stood at the venue once the
order had travelled and the venue's hold was over, 150 ms and then 100. To
pass, a period needed p below 0.01 after correcting for three periods, a
gain that held to the end of the round, and a control that gained nothing.

**No delay is short enough.** Matched at the very moment the move arrived,
which no hold allows, an order since 18 December makes 0.35 cents (−0.2 to
1.1), which luck explains. A machine in London hears Binance some 15 to 20
ms sooner than the recorder did. That is worth nothing here: 90 ms gives
−0.24. The delays are also a little kind to the order, by about the 10 ms a
quote takes to reach the recorder; 140 ms gives −0.27 since the 18th and
260 ms gave +4.48 before.

**A better rule did not help.** One was fitted on 17 October to 8 November:
what a share is worth, from Bitcoin's distance to where the round opened
and the time left, bought when that is above the ask, the fee and half a
cent. It was written down and then run on December once. On 10 to 13
December it made 3.25 cents an order on all four days, which is too few
days to pass. From the 14th to the 18th it made nothing. Since then it lost
1.5 cents an order, on every one of eleven days.

**Were the old prices real?** Other people's trades say so
(`scripts/lag/trades.py`, an extra look that was not in the test). In the
first period whoever bought at the old price or better between 150 ms and a
second after a move was, all of them together, $1.73 ahead for each move
(1.08 to 2.47), on 24 of 27 days. The replay gives one buyer alone $2.96, so
it finds more than anybody was seen to take, and what a newcomer would have
got is less than it says. From the 14th to the 18th the buyers were at
−$0.02 (−0.47 to 0.38). Since then they are at $0.84, on 5 days of 11, and
the range is −1.00 to 2.54.

**Matches that never settled** were not what closed the window. A match on
Polymarket settles on a chain a little later and can come back. If only
winners come back, the first period still ends 3.22 cents ahead with 8.5% of
them lost, the worst day in [a study of such
matches](https://arxiv.org/abs/2606.16852), and 0.82 ahead with 24.3%, its
worst hour. At 0.04%, where the study puts the average after Polymarket
changed its wallets in May, none of some 700 winners is due back. In the
book such a match is a reservation that is let go, and no balance moves.

**Twice, by two programs.** `laicai lag` keeps each order in a ledger, in
whole numbers. `judge.py` is a separate program with floating point. On 41
days (all but 18 December, which the periods divide) they send the same
orders, buy the same number and end with the same money to the cent:
$4,785.70 in the first period at 160 ms. They did not at first. The Python
had turned away eighteen orders because 1 − 0.9 is a little less than 0.1.

### What this does not show

- **No order was sent.** That Polymarket would have accepted and filled ours
  is assumed from its rules and the record.
- **Nobody reacts.** Makers who are hit again and again quote wider. The
  gain of the first period is at most what the first dollars would have made.
- **The end of a round is read from its last quotes,** above 90 cents or
  below 10 in the last twenty seconds, and not from the oracle that pays.
  Rounds that ended in between are left out of that row.
- **Why it closed is not shown.** Polymarket started a new engine on the day
  it did, and moved these markets to it four days later.
- **One kind of market, one recorder, eleven days.** A window can open again,
  and `laicai lag` will say so of any day somebody records.

All figures are in [`bench/lag.txt`](../bench/lag.txt), both programs', and
[`scripts/lag`](../../scripts/lag/README.md) says how to repeat them.
All 42 days were fetched and sent again on 31 December 2026. Every one came out the same, but
for one order more on 19 December, which changed no cent.

![A window that closed. Until 13 December the quotes answered a move of Bitcoin after a median of 272 ms and an order sent at each move was 5.1 cents a share ahead after fees. Since 18 December they answer after 39 ms and the same order is 0.3 cents behind.](../bench/lag-window.svg)

### What else was tried on the days since

If taking stale quotes no longer pays, does anything? A second
[test](../../scripts/edge/PROTOCOL.md) was written down first: explore on 14 to
22 December, freeze whatever looks good, run it once on 23 to 28 December,
and believe it only after ten days that had not been recorded yet. Nothing
got as far as being frozen, so the later days are still unopened.

| Tried on 14 to 22 December | Rules | Best of them | Days up |
|---|---:|---|---:|
| Resting at the best price, withdrawn when Binance moves | 5 | −2.85 cents a share | 0 of 9 |
| The same with half, a tenth or nobody ahead in the queue | 8 | −0.52, with nobody ahead | 0 of 9 |
| Selling only the cheap share, at 3, 5 or 10 cents | 8 | −1.10; +0.07 with nobody ahead | 2 and 6 of 9 |
| Buying the dearer share at 80 to 99 cents, 2 to 240 s before the end | 20 | from −16 to +6, the extremes on a handful of fills | 9 of 9 once, on 51 fills |
| Everybody's taker trades, by price, time left and size | 50 buckets | behind after the fee in all but a few | |

A resting order of 20 shares joins behind everything shown at its price and
moves up only when somebody trades there, which is the worst that can
happen to it. With nobody ahead, which is better than anybody gets, it
still loses half a cent a share, and the maker's rebate of a fifth of the
fee gives back 0.3. The rows that are ahead are small and were picked from
twenty; none would survive being counted as one of twenty.

What the trades themselves say is plainer. Over the nine days takers and
makers were about level before the fee, within a few tenths of a cent a
share in most prices and minutes, and takers paid from 0.1 to 1.7 cents in
fees. So the average taker lost about the fee, makers together kept little
more than the rebate, and the fee was the one steady winner. Small takers
were ahead of large ones, which is why a small resting order does worse
than makers do together. Somebody with a better place in the queue or a
better forecast than these rules may well be ahead; this record cannot show
who.

The same limits hold as above, and one more: a replay cannot know how many
of the orders ahead were cancelled, so the truth for a resting order lies
between the first two rows. Every rule that was tried is in
[`bench/edge.txt`](../bench/edge.txt).

### And on every other market

The five-minute markets are one corner. A third
[test](../../scripts/odds/PROTOCOL.md), again written down first, took every
trade in every market of Polymarket that has since been decided, from a
[public record](https://huggingface.co/datasets/TimeSeventeen/Polymarket-v2)
of 269 days: explore on 3 April to 30 September, freeze at most five rules,
and run them once on October and November.

The months of exploring hold 395 million trades in 983,297 markets. Somebody
who bought at the price shown, at any price from 1 to 99 cents, was within
a cent and a half a share of even, and over all of them 0.02 behind. Sports,
crypto, politics and the rest look the same, and so do markets an hour, a
day or a week from their close. One thing stood out: in markets more than a
week from their close the dear share was a little too cheap and the cheap
one too dear, by one to two cents. Five rules were frozen on that.

| Frozen rule | April to September | October and November | Weeks up |
|---|---:|---:|---:|
| Buy at 90 to 98 cents, more than a month out | +2.33 (0.5 to 3.5) | +0.67 (−7.8 to 5.2) | 8 of 9 |
| Sell at 2 to 10 cents, more than a month out | +2.15 (0.1 to 3.6) | −2.80 (−18.3 to 5.7) | 7 of 9 |
| Buy at 90 to 98 cents, more than a week out | +1.31 (−0.6 to 2.6) | +0.26 (−2.8 to 2.7) | 6 of 9 |
| Sell at 2 to 10 cents, more than a week out | +1.87 (−0.3 to 3.1) | −1.86 (−10.1 to 3.6) | 7 of 9 |
| Buy at 90 to 98 cents, a week to a month out | +0.90 (−1.4 to 2.5) | +0.09 (−2.9 to 2.3) | 4 of 9 |

Cents a share, and the range that 99 of 100 redrawings of the markets give.
None passes, and none comes near: the chance of doing as well by luck is
about a half for each. The second and fourth rows show why. Selling the
cheap share wins a little in most weeks and then one market that was not
supposed to happen does, and takes more than the weeks gave. That is the
trade and there is no free form of it.

![Prices that are fair. At every price from 1 to 99 cents, people who bought at the price shown were within a cent and a half a share of even. Five rules chosen on those months made 0.9 to 2.3 cents a share there, and on October and November none can be told from nothing.](../bench/odds-fair.svg)

What this cannot show. It counts a trade at the price somebody else got,
for at most 100 shares, as if ours had been there instead; a resting order
of ours would have stood behind theirs. A trade in October in a market more
than a month from its close counts only if the market was decided by 28
December, which is early, and markets decided early are not like the rest.
December itself, where two of the rules look splendid, is exactly that
sample and decides nothing. The record's older days carry no time of
decision, and it has no file for 29 October. Its licence allows no
commercial use, so only sums are kept here:
[`docs/bench/odds.txt`](../bench/odds.txt).

Taken with the two tests above, that is the lag trade, 41 rules on the
five-minute markets and these five, and the one that paid stopped paying
on 14 December. Nothing here
says no trade pays. It says that none we could write down beforehand and
check on days it had not seen did.

### Agents trained on it

A fixed rule is one way to trade a slow market. The last
[test](../../scripts/lag/GYM.md), written down before any network was trained,
let agents learn their own in `laicai gym`. For this a recorded day can now
carry a price from outside the market, and an agent sees Binance's price
beside the order book. A game is half a minute from a sharp move of
Bitcoin: 20 shares either way, a choice every 40 ms, the venue's fee, the
venue's hold on an order before it reaches the book, and whatever is held
at the end sold back into the book. Four networks were trained by PPO from
nothing and four were first taught the rule and then trained on, once on
the old engine's days and once on the new one's, 6 million steps each. The
days they were judged on were played once.

| Dollars a game, where Bitcoin had moved | old engine, 10 to 13 December | new engine, 23 to 28 December |
|---|---:|---:|
| does nothing | 0.00 | **0.00** |
| the rule of `laicai lag` | +0.59 (0.48 to 0.69) | −0.09 (−0.16 to −0.01) |
| PPO from nothing, 4 networks | −0.63 (−1.00 to −0.22) | −0.16 (−0.36 to 0.01) |
| PPO taught the rule, 4 networks | **+1.08** (0.66 to 1.50) | −0.34 (−0.48 to −0.20) |
| the taught networks against the rule | +0.49 (0.18 to 0.80) | −0.25 (−0.33 to −0.18) |
| days the taught networks were up | 4 of 4 | 0 of 6 |

Ranges are 95%, from drawing days and networks again together; 1,299 games
on the old engine's days and 1,665 on the new one's.

**Where there was a trade, a taught agent found more of it than the rule.**
On four December days of the old engine that no agent had seen, the rule
made 59 cents a game and 7.0 cents a share, close to what `laicai lag` had
counted for it on the same days by other means (5.7 to 10.4 cents a share
a day there, 6.1 to 8.8 here). The networks that started from the rule
made $1.08 a game: they trade in four games of five where the rule trades
in two, for 5.6 cents a share. Networks that started from nothing lost
money on every day. Four days decide little, and these are days of a
market that has since changed.

**On the engine that runs now, nothing learned is ahead.** The rule loses,
both kinds of network lose more, on every one of the six days, and the
two networks that came out best had all but stopped trading: one traded
nothing at all, the other 1,167 shares in 1,665 games for 3 cents a game.

**The gate did its work and was too strict once.** A network was to play
on the judged days only if it had been ahead of doing nothing on the tuning
days. On the new engine it let none of the eight through, which was right.
On the old engine it let through two of the four taught networks, because
the tuning week held few moves and two of them ended it a few dollars
down; what it let through made $0.54 a game (0.00 to 1.11), no better than
the rule.

![Agents in a slow market. old engine, the rule: +0.59; old engine, PPO from nothing, 4 networks: -0.63; old engine, PPO taught the rule, 4 networks: +1.08; new engine, the rule: -0.09; new engine, PPO from nothing, 4 networks: -0.16; new engine, PPO taught the rule, 4 networks: -0.34.](../bench/gym-lag.svg)

What this cannot show, beyond what the replay above cannot: an agent
decides every 40 ms and not at once. The book further than ten cents from
the price is left out. On the old engine a fifth to a quarter of what was
traded finds nobody in the rebuilt book, because the record heard of
trades late, so an agent that waits is filled less often there than it
would have been. The quiet games lie a minute from a move and are not
quiet: the rule made 11 cents a game in them on the old engine. Numbers:
[`docs/bench/gym-lag.txt`](../bench/gym-lag.txt).

## One strategy that held

**Follow the buyers.** Once a week, of the fifty most traded coins on
Binance's futures, own the ten that buyers had been taking from the offer
most over seven days, and be short the ten they took least. The rule, its
costs and the bar were [pushed](../../scripts/strategies/PROTOCOL.md) before any
day after 2022 was read. From 2023 to 2026 it made 99% a year after costs, at
a Sharpe ratio of 1.50. (Yearly figures in this section are daily results
added up, without compounding.) It is one of 26 that were judged together,
and with all 26 tries allowed for, luck does as well 2.4% of the time.

![Ten thousand dollars that followed the buyers. Prices came from Binance through a record on Hugging Face. Every Sunday the strategy owned the ten coins bought hardest and bet against the ten bought least. laicai kept the account. 10,000 dollars became 219,113; the same money kept in Bitcoin became 29,741, and coins drawn by lot left 5,963 in the middle case. It fell by 46% on the way. Four other programs, NautilusTrader, vectorbt, bt and backtrader, came to between 219,002 and 219,114.](../bench/strategies-story.svg)

Most of the gain came late: at the end of 2024, after two years, the 10,000
dollars were 17,992, and the same money in Bitcoin was far ahead. Bitcoin is
shown bought once, without costs. The account pays all of its own, and begins
with what the rule had chosen the Sunday before. Its deepest fall, 46%, ran
from 11 June to 7 September 2026.

![Follow the buyers. Every week, own the ten coins buyers were taking most and be short the ten they took least, 2023 to 2026. A dollar became 13 to 62 dollars, on whichever weekday it traded. Of 7,000 accounts that drew their coins by lot, 4 ended with as much.](../bench/strategies-winner.svg)

**Luck, asked again.** For each weekday, 1,000 accounts drew their coins by
lot from the same fifty on the same days. They were paid the same funding and
charged no costs, and the rule paid its own. Of the 7,000, 4 ended with as
much as the rule and 10 had as good a Sharpe ratio, nearly all on Tuesdays,
its worst day. The lot in the middle lost half of its money, and 1,364 were
closed for want of margin.

**It is not a comfortable thing to own.** On its seven weekdays it ended with
13 to 62 times what it began with, and fell by 38 to 59% on the way.

| | A year | Sharpe | |
|---|---:|---:|---|
| As tested, on Sundays | +99% | 1.50 | deepest fall 46% |
| A seventh on each weekday | +108% | 1.87 | |
| At 30 basis points a side instead of 10 | +73% | 1.10 | |
| At 50 | +47% | 0.71 | 2024 lost 61% |
| Without its five best and five worst coins | +64% | 1.09 | 2026 is at −23% |
| Without ten and ten | +45% | 0.80 | 2026 is at −30% |

Five of the 317 coins it held gave more than half of what it made. In 2024
the Sunday account lost 18%. The fiftieth coin turns over some 31 million
dollars a day, so this is for small money.

### What laicai adds to it

laicai did not find these coins. The rule did. What laicai adds is an answer
to three questions a backtest usually leaves open: what the rule really came
to, whether the account was alive all the way, and whether the record of it
can be believed.

![What laicai adds to it. The Sunday account began with 10,000 dollars: prices gave 101,604, funding 140,387, fees took 32,879, and it ended with 219,113. Without funding it would read 56,485. Borrowing up to 1.5 times, all seven weekday accounts live; at 4 times none does. laicai closes 21 of 49 accounts; vectorbt closes none, though 10 of them had been below nothing.](../bench/strategies-edge.svg)

**What it came to.** `laicai replay` keeps the account in the ledger, and
every gain, fee and funding payment is a booking. Funding passes
between those who own a contract and those who are short of it, and this
rule was paid more than it paid: a quarter of what its days add up to.
Leave it out and the seven accounts end with 3.8 to 22 times what they began
with, not 13 to 62. Three open programs were given the same closes and weights as they come,
which is without it. ([Taught to count it](#beside-four-other-programs),
they agree with laicai there too.)

| Sundays, 10,000 dollars to begin with | Funding counted | Without |
|---|---:|---:|
| **laicai** `replay` | **219,113** | 56,485 |
| [vectorbt](https://github.com/polakowo/vectorbt) 1.2.3 | | 56,486 |
| [backtrader](https://github.com/mementum/backtrader) 1.9.78 | | 56,486 |
| [bt](https://github.com/pmorissette/bt) 1.4.1 | | 56,512 |

**How far it can be pushed.** The margin is a reservation, and when the book
has no room for it the account is closed. Holding up to 1.5 times the account
on each side, all seven live. At 2 times the Monday account is closed, on 14
June 2026, and at 4 times all seven are. Of 49 such accounts laicai closes 21.
vectorbt, as it comes, closes none, and 10 of them had been below nothing. It
places no orders for an account while it is there, but it keeps what the
account holds, and if prices come back it carries on. The Monday account at
2.5 times was 23 times its money in debt on 14 June 2026, and is reported to
end with 61 times what it began with. bt and backtrader, on Sundays only,
stay above nothing up to 4 times and end below it at 5. In laicai the margin
can be set to nought, and an account with nothing left is closed all the same.
While the accounts live, laicai and vectorbt agree within 0.04%.

Two of the 21 lost more than they had, both on Mondays: 409,794 dollars more
at 2 times and 746,837 at 3. laicai's book ends at nothing there, because an
account cannot pay what it has not got, and `replay` says the rest as
`unpaid`. A venue may ask for it.

A closed account is not always an empty one. The margin is asked for at the
close of each day, and what is left after the sale is kept. With `--worst`,
at the worst moment of each day and everything against the account at once,
one of the seven is closed even without borrowing.

**Whether to believe it.** The account was worked out a second time in
Python, with nothing of laicai's but the tape. In whole numbers, with the
same rounding, it is the ledger's to the millionth of a dollar at the end of
every one of 1,455 days on all seven weekdays. With fifty decimal places and
no rounding it is never more than 35 cents away, in accounts that end with up
to 622,327 dollars. The Sunday journal holds 58,048 postings, and `laicai
check-journal` runs through them again. One bit was flipped in it at 300
random places, one at a time, and it refused all 300. That shows damage. It
does not show who wrote a journal: whoever makes one up from a false tape gets
one that checks.

### Beside four other programs

![The same strategy in five programs. With funding, ten thousand dollars became 219,113 in laicai, 219,112 in NautilusTrader, 219,114 in vectorbt and backtrader and 219,002 in bt. laicai has funding and the closing of an account built in, NautilusTrader in its newer engine, and the other three needed our add-ons for funding. Only laicai was found to have a journal that refuses a flipped bit. One account took vectorbt 0.09 seconds once compiled, laicai 0.13, bt 1.21, NautilusTrader 5.74 and backtrader 6.46. NautilusTrader and backtrader send live orders, laicai does not.](../bench/strategies-rivals.svg)

**Five programs, one answer.** None of the other four counts this funding in
the engine we timed, and each can be taught to in a few lines, which we wrote
(`rival_times.py`, `rival_nautilus.py`). Then all of them say what laicai says:

| Sunday account, funding counted | Ends with, dollars | One account | 100 accounts, no funding |
|---|---:|---:|---:|
| **laicai** `replay` | **219,112.51** | 0.13 s | **12.0 s** |
| vectorbt 1.2.3, our order function, compiled | 219,113.87 | **0.09 s** | 14.3 s |
| bt 1.4.1, funding as coupons | 219,002.07 | 1.21 s | |
| NautilusTrader 1.231, standard engine, our module | 219,112.35 | 5.74 s | |
| backtrader 1.9.78, funding as added cash | 219,113.87 | 6.46 s | |

**vectorbt is the quicker one on a single account,** once it has compiled for
5 seconds. laicai is a whole process that reads its tape as text, and the
others start from arrays or objects in memory. Its tape here holds the prices of
the coins that are held; given every coin of the market, 355 a day, it takes 0.22 s. A hundred
accounts one after another are close to a tie: 12.0 s against 14.3 for
vectorbt's ready-made Rust engine and 18.5 at best for its Numba one. Beside
the other three laicai is 9 to 50 times as fast.

**What laicai has that had to be added, or was not there:**

- *Funding.* It is a column of the tape, and each payment is a booking. Only
  NautilusTrader's newer engine has it too.
- *A margin that cannot be forgotten.* laicai closes an account that cannot
  hold it, always, and says what was lost beyond it. NautilusTrader's newer
  engine does if told to. The other three carry on: vectorbt's curve does show
  an account below nothing, and no warning comes with it.
- *A record that can be checked.* `laicai check-journal` refuses a journal
  with one bit flipped. We found nothing like it in the other four.

**What they have that laicai has not.** NautilusTrader and backtrader send live
orders, fill them inside the day and know many more kinds of them. vectorbt
draws and compares. `laicai replay` does none of that.

**NautilusTrader comes closest.** Its newer engine was given 2026 alone, on
seven weekdays at seven levels of borrowing, with the same margin of 5%. Of 49
accounts both programs kept 26 and both closed 21; two more were closed by
NautilusTrader only. Of the 26, 23 are never more than 4 cents apart, two 12
and 31 dollars, and one 31,735: there NautilusTrader sold most of the account
on the worst day and went on. Of the 21, 7 were closed on different days, and
what is left differs widely, because it sells coin after coin where laicai
sells all at once, and our strategy there buys again a week later where laicai
has stopped. On Thursdays at 4 times it so ended with 370,559 dollars and laicai
with 8,736. Neither is wrong; they are two ways to go on from the same
trouble.

**Not every rival was run.** QuantConnect's LEAN has models for funding on
crypto futures and for margin calls, and Freqtrade keeps each position's margin
apart, by its documents, so it could not hold this as one account. Neither was
tried. So this does not say that laicai is ahead of everything, or of these
four in everything.

### What laicai decided

The test ranked another strategy first. Coins that rose for four weeks made
more (+123% a year against +99%), at a better Sharpe ratio (1.53 against 1.50)
and with less luck in it (0.007 against 0.024). In the ledger its account is
closed on three of seven weekdays, on 8 September 2025, and this one's on none.
That is why this section is about the second.

laicai was not the only way to see it. The first sign was a sum in Python that
made no sense, 28,562% a year, and `laicai replay` was written to find out why.
vectorbt shows heavy losses on those three days as well, ending with 42, 38 and
5% of the money, and does not say that the account had been below nothing
(`others.py`, [output](../bench/strategies/rivals-first.txt)).

### What this does not show

- **Tomorrow.** All of this is about days that are over. `forward.json` holds
  the rule, spread over the weekdays, and its bar, for 30 December 2026 to 31
  December 2027. That is the only test nobody could have bent.
- **That it can be traded.** No order was sent, and closes are taken as prices
  one could have had. A coin that trebles in a day has no such price for
  anybody in a hurry.
- **That it was chosen blind.** The days were kept back and the rules were
  not: whoever picks from the literature in 2026 knows some of what 2023 to
  2025 were like. The protocol lists what had been read. The weekdays, lots
  and leverage were thought of after the pass.
- **That it was the only one tried.** Twenty-five rules were, from carry and
  momentum to earnings, and fourteen of them in one book. One other passed,
  coins that rose for four weeks, and its account is closed on 8 September
  2025 if it trades on a Wednesday, Thursday or Friday. The other 24 did not
  pass. [All 26 rows](../bench/strategies/held-out.txt) and what was mended
  after the run are kept, because a winner means little without the number
  of tries.

## Bets that belong together

If one of three teams wins, the prices of a bet on each should add up to about
one. Do they? `laicai odds` went through the books of Hyperliquid™'s outcome
markets for every minute it has a picture of from 1 August to 1 October 2026: 79,747
pictures, 3.5 million books, and 660 things the venue itself says of its bets.

| What the venue says | Said | Contradicted | Minutes in all | Sure gain in the middle | At most | All of them |
|---|---:|---:|---:|---:|---:|---:|
| At most one outcome of a match or tournament wins | 97 | 532 times | 10,999 | $0.04 | $165 | $375 |
| One of the ranges of a price is hit | 44 | 4 | 45 | $0.43 | $4 | $5 |
| Above the higher mark means above the lower | 519 | 28 | 280 | $0.81 | $375 | $615 |
| **All of them, without a fee** | 660 | **564** | 11,324 | | | **$995** |
| With 0.2% on every order | | 181 | 2,505 | | | $914 |

**There is hardly anything in it.** A thousand dollars in two months, over half of it in
two moments, and most of the rest is cents. Of the 564, 185 are in one picture
and gone from the next. The paper that made us look
([Combinatorial Arbitrage in Prediction Markets](../design/0002-sources.md#markets-and-payments))
found far more on Polymarket™, between bets whose link a language model had
guessed. We ask only for links the venue puts in words, because on a guess the
gain is not sure.

**Whatever happened, the gain was there.** `laicai odds` says what its orders
bring in the worst case. How the bets ended is known for 512 of the 564, and not
one brought less than was promised.

What this does not show: that anybody would have been in time, since a picture a
minute says nothing about the seconds between; what two statements contradict only
together, which is not looked for; and what one can do without the bets to sell.
The rules were written after one minute and the fees of one day had been
looked at, and before anything else was. They are at the top of
[`scripts/odds/together.py`](../../scripts/odds/together.py), which
repeats all of it; the [figures](../bench/together.json) are all we keep. Books:
Hydromancer, CC BY 4.0. Which bets belong together and how they ended: Ironflow,
CC BY-NC 4.0.
