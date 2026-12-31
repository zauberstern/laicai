# Twenty-five ways to make money. The test, fixed before the answer

Written on 29 December 2026, after the rules had been run on the design
years and before any of them was run on a day after that.

## The question

Three tests on Polymarket (`scripts/lag`, `scripts/edge`, `scripts/odds`)
found nothing that still pays. Those are a few corners of one venue. Here
are twenty-five rules from the literature and from practice, on coins,
American funds and shares, and outcome contracts. Which of them made money
in the last four years, after costs, by more than luck and more than the
market it was in gave anyway?

## The records

| Record | What it holds | Revision |
|---|---|---|
| `takashi-doyle/binance-futures-daily-every-coin` | Binance's USDT perpetuals by the day, November 2020 to 26 December 2026, 680 contracts of which 168 have ended; funding paid | `c2ceac7e` |
| `linxy/USDT-M_Perpetual_Futures` | Bitcoin by the hour; the spot index of Bitcoin and Ether by the day | `8b26060e` |
| `defeatbeta/yahoo-finance-data` | American shares and funds by the day to 28 December 2026, dividends, dates of earnings since 2023, Treasury bills | `08b1f8e4`, since gone from the server; `7384fb04` gives the same figures |
| `ironflow/hyperliquid-outcomes` | every fill on Hyperliquid's outcome contracts, August and September 2026; not for commercial use | `eb98f9e6` |

`fetch.sh` names them in full. Only sums and daily results of rules are kept
in this repository.

## Days

* **Design:** to 31 December 2022. For rules 23 and 24, whose record begins
  in 2023, that year. For rule 25, August 2026.
* **Held out:** 1 January 2023 to 24 December 2026; 2024 to 2026 for rules
  23 and 24; September 2026 for rule 25. Run once, on the commit after the
  one that adds this file.

## The rules

All numbers in them are the usual ones of the literature or round ones. None
was searched for: each rule was run on the design years as first written.
The program is `rules.py`; this is what it does.

A side costs 10 basis points for coins (15 where the coins are small), 1 for
the large funds, 5 for shares and for the funds on volatility. Funding is
what was paid. Money tied up in shares or coins is charged the three-month
Treasury bill, so every figure is above cash. Shares sold short cost half a
percent a year, volatility funds 3%. A side of a long and short book is one
unit of capital.

| | Rule | From |
|---|---|---|
| 01 | Of the 50 most traded coins, long the fifth with the lowest funding over 7 days, short the fifth with the highest; weekly | funding carry |
| 02 | The same by the price's change over 28 days, long the risers | Liu, Tsyvinski and Wu 2022 |
| 03 | The same by yesterday's change, long the fallers; daily | short-term reversal |
| 04 | The 20 largest coins, each held by how many of its 10, 20, 40 and 80 day means it is above, sized by risk | Zarattini, Pagani and Barbon 2025 |
| 05 | Of the 50, long the fifth with the least risk over 60 days, short the most; weekly | low volatility |
| 06 | Short every coin from day 7 to day 90 after its listing, long Bitcoin for as much; weekly | listings fall |
| 07 | Of 100, short the fifth with the largest single day in 28, long the smallest; weekly | Bali, Cakici and Whitelaw 2011 |
| 08 | Of 50, long the fifth where buyers took most over 7 days, short the least; weekly | order flow |
| 09 | Own Bitcoin and Ether, short their perpetuals, while funding over 30 days beats Treasury bills | cash and carry |
| 10 | Own Bitcoin from 21:00 to 23:00 UTC; 6 basis points a side | time of day |
| 11 | Own SPY from the close to the open | the night's return |
| 12 | Own SPY from the close before the month's last day to the third close of the next | McConnell and Xu 2008 |
| 13 | Own SPY in months that begin above its ten-month mean | Faber 2007 |
| 14 | Eight funds (shares, bonds, metals, oil, goods, the dollar), long or short by their last year, sized by risk; monthly | Moskowitz, Ooi and Pedersen 2012 |
| 15 | Half in SVXY while near volatility futures have lost more than far ones over 10 days | the volatility premium |
| 16 | Short VIXY, long VIXM so that they move together; weekly | the slope of that curve |
| 17 | SPY, IWM, DIA: buy after a close in the lowest fifth of the day's range, sell after one in the highest; at the next open | short-term reversal in indices |
| 18 | Five days before the month's end, against whichever of shares and bonds is ahead that month | Harvey, Mazzoleni and Melone 2025 |
| 19 | Own TLT for the last five days of a month | Hartley and Schwarz 2019 |
| 20 | Of the 500 most traded shares, long the tenth that rose most over a year without the last month, short the least; monthly | Jegadeesh and Titman 1993 |
| 21 | Of 500, long the tenth that fell most in five days, short the risers; weekly, at the next open | Jegadeesh 1990 |
| 22 | Of 500, long the fifth with the least risk over a year, short the most; monthly | Ang and others 2006 |
| 23 | Of 1,000, follow the largest and smallest fifth of reactions to earnings for 40 days | Bernard and Thomas 1989 |
| 24 | Of 1,000, own what reports in two days, sell the close after, short SPY for as much | Frazzini and Lamont 2007 |
| 25 | On outcome contracts, buy the likely side at 90 to 98 cents, at most 100 a fill, to the end | longshots are dear |
| 26 | Rules 01 04 05 08 09 12 13 14 15 16 17 18 19 20 in one book, each at the same risk by its last 60 days | those ahead on the design years, after twice the cost |

## The bar

Twenty-six are judged, so luck has twenty-six chances. One **passes** if all
of this holds on the held-out days:

1. its gain beyond its market (Bitcoin for coins, SPY for the rest; the
   beta is fitted) is above zero with p below 0.05 **after Holm's correction
   over all 26**. The p is the larger of two: a t-test that allows for ten
   days of memory, and flipping the signs of whole weeks 200,000 times;
2. it made money after costs, over the period and in 2026 alone;
3. it still did at twice the cost;
4. it still did when everything decided from a price was done a day later.

For rule 25 the first is p over days and over events, whichever is larger.

**How large a gain can be seen.** The best of 26 needs p below 0.0019, about
2.9 standard errors. Over four years that is a Sharpe ratio of 1.45. A rule
with a true ratio of 0.5, which is a good one, will most likely fail here.
Failing means not shown and does not mean worthless.

## Seen before, and so not blind

* The rules were chosen by somebody who knows this literature, some of which
  covers part of the held-out years. While choosing, one study was read that
  gives results for rules close to 01 (0.4 to 1.2 a year in Sharpe for 2024
  and 2025) and 09 (falling every year, below bills in 2026), and a card of
  the coin record that says the middle coin lost 60% in 2026.
* No rule was run on a held-out day, and none was changed for its result on
  a design day. What was changed on the design days were errors: prices of
  another company under the same letters, dividends in wrong units, and
  borrowing charged on days with nothing borrowed.
* `check.py` cuts the record off a year earlier and runs rules 01 to 22
  again. No day before the cut changes, so none of them uses the future. It
  leaves out the last five days before the cut, where a rule may still be
  waiting for a price it trades at.

## What this cannot show

* **No order was sent.** Costs are assumed, and closes are taken as prices
  one could have had.
* **Shares that are gone.** The share record keeps few companies that ended
  before mid-2024. Rules 20 to 22 before that are run on survivors.
* **Small money only.** Nothing here says how much a rule can carry.
* **SVXY** moved once against its index until February 2018 and half since.
* Rule 24 knows the day of a report two days before; most companies say it
  weeks ahead, and the record does not say when.

## Added on 29 December, after the held-out run

1. **The run was made once,** on commit `2f8d2e0`. Rules 02 and 08 passed.
   Its output is `docs/bench/strategies/held-out-first.txt`.
2. **One error was found by it and put right.** The spot index that rule 09
   needs ends on 17 September 2026. After that the program counted the short
   contract without the coin beside it, which is why a hedged trade seemed
   to have made 19.5% this year. Rule 09 now ends with its record. It failed
   before and it fails after; its p went from 0.041 to 0.0025, which is
   0.060 after Holm, and in 2026 it is behind Treasury bills. Rule 26, which
   contains it, failed both times. `held-out.txt` is the run with this and the
   next point mended, and the tables and pictures use it.
3. **A review found three more,** none in a rule that passed.
   * Rule 21 was traded a day later than its row above says. As written it
     makes 5.9% a year where the first run said it lost 4.6%, and fails as
     before: p is 0.34, and at twice the cost it loses. On the design years
     it went from a loss to a gain and would still not be in rule 26,
     because at twice the cost it loses there too.
   * Rule 24 did not pay for trading the SPY it is short. It fails as before.
   * Rule 26 was not put to points 3 and 4 of the bar. It has been now, and
     passes both. It fails on the first.
4. **Rule 25 saw only some of its fills.** The record says how a contract
   ended for those that had ended when it was made, on 29 September. Of the
   September fills that fit the rule, 21,008 of 36,415, with 59% of the
   shares, were on contracts still open, and are not counted; of August's,
   319. Whether they would have helped is not known. The rule failed, and
   its figure should be read as that of quick contracts only.
5. **Rule 24 is not in rule 26** although it was ahead on its design year.
   That year is 2023, which is held out for rule 26.
6. **The two that passed were then attacked** (`stress.py`, `weekdays.py`).
   All of that was chosen after the answer was known, and none of it can
   turn a fail into a pass. It took one of them down: rebalanced on
   Wednesday, Thursday or Friday, rule 02 loses everything on 8 September
   2025. The bar should have asked for all seven days, and did not.
7. **The arithmetic here cannot go bankrupt.** It multiplies weights by
   returns, so it has an account that lost more than it had trade on. That
   is why both were also run in `laicai replay`, whose daily results on the
   Sunday rule agree with these within 0.21% of the account on every one of
   1,454 days.
8. **What comes next is written down.** `forward.json` is rule 08 spread
   over the seven weekdays, to be judged once on the days to 31 December
   2027. With the Sharpe ratio it had, 1.9, that year would still leave it
   short of its bar about four times in ten.
9. **Rule 08 was then asked four more things,** by `winner.py`, written and
   pushed before any of them was run. They come after the answer and cannot
   make the pass any stronger as a test. All of what they say is printed,
   whichever way it goes.
   * **Could a blindfold have picked as well?** For each weekday, 1,000
     accounts that draw their coins by lot from the same fifty on the same
     days, as many long and as many short, with the same funding, and that
     pay no costs while rule 08 pays its own. Counted: how many end with as
     much, and how many have as good a Sharpe ratio.
   * **How much of it can be borrowed for?** The rule at 1, 1.5, 2, 2.5, 3,
     4 and 5 times the account, on each weekday: in `laicai replay` as it
     ships, and without funding in laicai and vectorbt, and on Sundays in bt
     and backtrader too.
   * **Is the arithmetic right to the cent?** A second replay in Python with
     fifty decimal places, day by day beside the ledger.
   * **Can the record be bent?** One bit is flipped at 300 random places in
     the account's journal, one at a time, and `laicai check-journal` is
     asked about each.

   What came of it: 4 of 7,000 lots ended with as much and 10 had as good a
   Sharpe ratio; all seven weekdays live at 1.5 times the account and none at
   4 times; the two replays are never more than 35 cents apart, so not to
   the cent, and that is rounding: a third in whole numbers, added after a
   review, has no day off by a millionth; and all 300 bent journals were
   refused, which shows damage and not who wrote one. On Sundays bt and
   backtrader stay above nothing up to 4 times and end below it at 5.
   `docs/bench/strategies/winner-*` holds it.
10. **Four other programs were then given rule 08** (`rival_nautilus.py`,
   `rival_times.py`). None of this was written down before. The programs are
   NautilusTrader, vectorbt, bt and backtrader. All 49 accounts of 2026 are in
   `rivals-2026.json`, also where the two disagree. A review found the first
   comparison unfair: it said that only NautilusTrader could count funding, and
   timed two of the others in slow setups. All four count it now, in the
   quickest setup we found, and the claim that laicai was ahead of all of them
   on speed went: vectorbt is. The same review found that laicai closed an
   account at nothing without saying what it still owed. It says so now, and
   `unpaid` in `winner-leverage.json` was added from a second run in which
   nothing else moved.
11. **Two words about the dates.** The held-out run was made on the commit that
   added this file, `2f8d2e0`, not on the one after it, as is said above. And
   the accounts in the ledger begin on 31 December 2022 with what the rule had
   chosen the Sunday before; beginning with cash and the choice of 1 January
   would have ended 1% higher.
