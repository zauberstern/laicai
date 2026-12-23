//! Holdings without a price.
//!
//! A listed share is worth what the market says this afternoon. A stake
//! in a buyout fund is worth what its manager wrote in a letter last
//! quarter, give or take everything that has happened since. The book
//! knows exactly what was promised, called and sent back, to the cent and
//! the day; the valuation it can only quote, with its date. This tool
//! keeps the two apart, and says how old the quoted part is.

use laicai_book::code;
use laicai_core::{AccountId, Currency, InstrumentId, Money, Ppb, Rounding, money::div_round};
use laicai_gate::chart;
use laicai_lens::private::{self, Flow, NoRate};
use laicai_seal::claims::{Decimal, Fact};
use serde_json::{Value, json};

use super::analysis::day_number;
use super::{Gateway, Refusal, amount, date, percent};

/// A rate is shown to a hundredth of a percent.
const SHOWN: Ppb = Ppb(100_000);

impl Gateway {
    /// Every commitment the client has made: what was promised, called
    /// and sent back, what is left to call, what the stake was last said
    /// to be worth and when, and what it has returned.
    pub(super) fn private_assets(&mut self) -> Result<Value, Refusal> {
        let cell = self.session.grant.cell;
        let base = self.base();
        let commitments: Vec<(InstrumentId, Currency)> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|account| account.code == code::UNFUNDED)
            .filter_map(|account| Some((chart::sub_of(account.id), account.ledger.as_currency()?)))
            .collect();

        let mut holdings = Vec::new();
        let (mut worth, mut callable) = (0_i128, 0_i128);
        for (fund, currency) in commitments {
            let Some(holding) = self.world.private.get(&fund) else {
                continue;
            };
            let name = holding.name.clone();
            let of =
                |code| chart::account(cell, laicai_book::Ledger::currency(currency), code, fund.0);
            let balance = |code| {
                let credit = self
                    .world
                    .book
                    .account(of(code))
                    .map_or(0, laicai_book::Account::credit_balance);
                Money::from_minor(credit.abs(), currency)
            };
            let (committed, called, distributed, unfunded) = (
                balance(code::COMMITTED),
                balance(code::PAID_IN),
                balance(code::DISTRIBUTED),
                balance(code::UNFUNDED),
            );
            let mut flows = self.flows(of(code::PAID_IN), of(code::DISTRIBUTED))?;
            let mut row = json!({
                "fund": fund.0, "name": name, "currency": currency.code(),
                "committed": amount(committed), "called": amount(called),
                "distributed": amount(distributed), "unfunded": amount(unfunded),
            });
            self.session
                .facts
                .extend([committed, called, distributed, unfunded].map(Fact::from));
            callable += self.in_base(unfunded, &name)?.minor();
            self.multiple(&mut row, "dpi", distributed.minor(), called.minor());

            let mark = self
                .world
                .marks
                .get(&(cell, fund))
                .and_then(|marks| marks.last());
            if let Some(mark) = mark.copied() {
                // What the manager said, moved forward by the money that
                // has gone in and come out since: the usual way to carry
                // a quarterly figure to today, and no better than that.
                let since: i128 = flows
                    .iter()
                    .filter(|(on, _)| *on > mark.date)
                    .map(|(_, flow)| -flow)
                    .sum();
                let moved = flows.iter().filter(|(on, _)| *on > mark.date).count();
                let value = Money::from_minor((mark.value.minor() + since).max(0), currency);
                self.session
                    .facts
                    .extend([mark.value, value].map(Fact::from));
                self.session.dates.insert(mark.date);
                row["valued"] = json!({
                    "on": date(mark.date), "stated": amount(mark.value),
                    "flows_since": moved, "carried_forward": amount(value),
                });
                worth += self.in_base(value, &name)?.minor();
                self.multiple(&mut row, "rvpi", value.minor(), called.minor());
                self.multiple(
                    &mut row,
                    "tvpi",
                    distributed.minor() + value.minor(),
                    called.minor(),
                );
                let last = flows
                    .last()
                    .map_or(mark.date, |(on, _)| (*on).max(mark.date));
                flows.push((last, value.minor()));
                self.rate(&mut row, &flows);
            } else {
                row["rate_unmeasured"] = json!("nobody has said what the stake is worth");
            }
            holdings.push(row);
        }

        let cash = self.cash_in_base()?;
        let figures =
            [worth, callable, cash, (callable - cash).max(0)].map(|m| Money::from_minor(m, base));
        self.session.facts.extend(figures.map(Fact::from));
        Ok(json!({
            "currency": base.code(), "holdings": holdings,
            "carried_forward": amount(figures[0]), "unfunded": amount(figures[1]),
            "cash": amount(figures[2]), "uncovered": amount(figures[3]),
            "as_of": self.book().clock(),
        }))
    }

    /// Cash at every custodian and in every currency, in the reporting
    /// currency.
    fn cash_in_base(&self) -> Result<i128, Refusal> {
        let mut sum = 0;
        let cell = self.session.grant.cell;
        for account in self.book().accounts_between(chart::of(cell)) {
            let held = account.credit_balance();
            if account.code == code::CASH
                && held != 0
                && let Some(currency) = account.ledger.as_currency()
            {
                let held = Money::from_minor(held, currency);
                sum += self.in_base(held, &format!("cash in {currency}"))?.minor();
            }
        }
        Ok(sum)
    }

    /// Calls (negative) and distributions (positive) with their dates,
    /// oldest first, as the book recorded them.
    fn flows(
        &self,
        paid_in: AccountId,
        distributed: AccountId,
    ) -> Result<Vec<(u32, i128)>, Refusal> {
        let size = |amount: u128| i128::try_from(amount).unwrap_or(i128::MAX);
        let calls = self.world.book.postings_of(paid_in).map(|p| {
            let p = p?;
            let sign = if p.credit == paid_in { -1 } else { 1 };
            Ok((p.effective, sign * size(p.amount)))
        });
        let paid = self.world.book.postings_of(distributed).map(|p| {
            let p = p?;
            let sign = if p.debit == distributed { 1 } else { -1 };
            Ok((p.effective, sign * size(p.amount)))
        });
        let flows: Result<Vec<(u32, i128)>, laicai_book::store::StoreError> =
            calls.chain(paid).collect();
        let mut flows = flows.map_err(super::unreadable)?;
        flows.sort_by_key(|(on, _)| *on);
        Ok(flows)
    }

    /// Writes `got / paid` under `key` as `1.85`, if anything was paid.
    fn multiple(&mut self, row: &mut Value, key: &str, got: i128, paid: i128) {
        let Some(times) = private::multiple(got, paid) else {
            return;
        };
        let hundredths = div_round(i128::from(times.0), 10_000_000, Rounding::HalfEven);
        let shown = Decimal::new(hundredths, 2);
        self.session.facts.insert(Fact::from(shown));
        row[key] = json!(shown.to_string());
    }

    /// Writes the internal rate of return of `flows`, or why none is named.
    fn rate(&mut self, row: &mut Value, flows: &[(u32, i128)]) {
        let dated: Vec<Flow> = flows
            .iter()
            .map(|&(on, amount)| Flow {
                day: day_number(on),
                amount,
            })
            .collect();
        match private::internal_rate(&dated) {
            Ok(rate) => {
                let (shown, exact) = rate.to_the_nearest(SHOWN);
                self.session.facts.insert(Fact::from(shown));
                row["rate_percent"] = json!(percent(shown));
                row["exact_to_the_last_digit"] = json!(exact);
            }
            Err(why) => {
                row["rate_unmeasured"] = json!(match why {
                    NoRate::OneWay => "money has only gone one way so far",
                    NoRate::Ambiguous => "more than one rate fits these cash flows",
                    NoRate::OutOfRange => "the rate is beyond -99 % or +1,000 % a year",
                });
            }
        }
    }
}
