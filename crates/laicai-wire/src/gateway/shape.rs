//! What shape a payment completes among the client's payments before it.
//!
//! Money that is being laundered goes round, spreads out and is gathered
//! in again. When a proposal would send money out, the client's booked
//! payments are laid out as a graph and [`laicai_lens::shapes`] is asked
//! which of those shapes this one would complete. The reviewer is shown
//! the payments that make it. It is a reason to look, and no more: rent
//! collected from three tenants and passed on to a bank is a gathering.
//!
//! The agent is not told, neither that there is a shape nor that there is
//! none. It talks to the client, and in many places telling a client that
//! their payment looks like laundering is an offence of its own; and that
//! a sealed notice names an account the client has dealt with before is
//! something the notice says.
//!
//! Nothing here is kept: the graph is made from the book for each question,
//! so it is the same after a restart. What was found is logged with the
//! proposal and is not worked out again, whatever is booked later.

use std::collections::BTreeMap;

use laicai_book::{Ledger, Posting, code};
use laicai_core::{CellId, Currency, CustodianId, InstrumentId, Money};
use laicai_gate::{Event, chart};
use laicai_lens::shapes::{Payment, Rules, Shape, Shapes};
use serde_json::{Value, json};

use super::evidence::Paid;
use super::{Gateway, Refusal, amount, date, unreadable};

/// How far back a payment is looked at, in days, from the latest one the
/// client has. The day a proposal says it is for does not come into it:
/// whoever proposes chooses that day, and could choose one out of reach.
const DAYS: u64 = 30;

/// Payments on one day follow each other in the order they were booked. A
/// day has room for this many.
const A_DAY: u64 = 1 << 20;

/// The most movements read from each of the client's cash accounts, the
/// latest booked first.
const READ: usize = 5_000;

/// The most accounts named in a notice that are looked at.
const PAYEES: usize = 16;

const RULES: Rules = Rules {
    within: DAYS * A_DAY,
    spread_within: DAYS * A_DAY,
    longest_loop: 6,
    steps: 20_000,
};

/// Who is at one end of a payment, as the client's books can tell.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    /// The client, at one of their banks.
    Client(CustodianId),
    /// A private holding, by whichever of its accounts.
    Holding(InstrumentId),
    /// An account number, as the statement or the notice has it, without
    /// its blanks and in capitals.
    Account(String),
    /// Whoever the bank's charges and other fees go to.
    Fees,
}

/// A booked payment.
struct Booked {
    day: u32,
    posting: Posting,
    from: End,
    to: End,
    amount: Money,
}

/// The client's payments, in order, and whether that is all of them.
struct Past {
    payments: Vec<Booked>,
    whole: bool,
}

impl Gateway {
    /// The shapes `event` would complete if it were paid from the bank `at`,
    /// for the reviewers. `asked` is what its notice says of where to pay,
    /// if it has one. `None` if it completes none, or sends no money out.
    pub(super) fn completes(
        &self,
        event: &Event,
        at: CustodianId,
        asked: Option<&Paid>,
    ) -> Result<Option<Value>, Refusal> {
        let cell = self.session.grant.cell;
        let (money, to) = match event {
            Event::CapitalCall { fund, amount, .. } => {
                let asked = asked.map(|paid| &paid.pay_to[..]).unwrap_or_default();
                let mut to: Vec<End> = asked
                    .iter()
                    .map(|account| self.end(cell, account))
                    .collect();
                if to.is_empty() {
                    to.push(End::Holding(self.one_holding(*fund)));
                }
                to.sort();
                to.dedup();
                (*amount, to)
            }
            Event::Fee { amount, .. } => (*amount, vec![End::Fees]),
            _ => return Ok(None),
        };
        let past = self.payments(cell)?;
        let mut found = Vec::new();
        let mut whole = past.whole && to.len() <= PAYEES;
        for payee in to.into_iter().take(PAYEES) {
            let (shapes, all) = shapes_of(&past.payments, &End::Client(at), &payee, money);
            whole &= all;
            for shape in shapes {
                // What a holding on file sent back and calls again has come
                // round a loop, and that is what such holdings do.
                if matches!(shape, Shape::Loop(_)) && matches!(payee, End::Holding(_)) {
                    continue;
                }
                let shown = self.shown(cell, &shape, &past.payments);
                if !found.contains(&shown) {
                    found.push(shown);
                }
            }
        }
        if found.is_empty() && whole {
            return Ok(None);
        }
        Ok(Some(json!({ "shapes": found, "all_payments_read": whole })))
    }

    /// The client's payments of the last [`DAYS`] days that have somebody
    /// at the other end: money brought or taken out where the statement
    /// says who by or to, and what private holdings called or sent.
    fn payments(&self, cell: CellId) -> Result<Past, Refusal> {
        let accounts: Vec<_> = self
            .book()
            .accounts_between(chart::of(cell))
            .filter(|a| a.code == code::CASH)
            .filter_map(|a| Some((a.id, a.ledger.as_currency()?)))
            .collect();
        let (mut payments, mut whole) = (Vec::new(), true);
        for (cash, currency) in accounts {
            for (read, posting) in self.world.book.postings_of(cash).enumerate() {
                let posting = posting.map_err(unreadable)?;
                if read == READ {
                    whole = false;
                    break;
                }
                let mine = End::Client(chart::custodian_of(cash));
                let paid = posting.debit == cash;
                let Some(other) = self.other_end(cell, &posting, paid, currency) else {
                    continue;
                };
                // Between two of the client's own accounts both statements
                // have a line, and it is one payment: the payer's counts.
                if !paid && matches!(other, End::Client(_)) {
                    continue;
                }
                let minor = i128::try_from(posting.amount).unwrap_or(i128::MAX);
                let (from, to) = if paid { (mine, other) } else { (other, mine) };
                payments.push(Booked {
                    day: posting.effective,
                    amount: Money::from_minor(minor, currency),
                    posting,
                    from,
                    to,
                });
            }
        }
        payments.sort_by_key(|p| (p.day, p.posting.timestamp, p.posting.transfer));
        Ok(Past { payments, whole })
    }

    /// Who is at the other end of a movement of the client's cash, if the
    /// books say and it is a payment. Dividends and trades are not: their
    /// money comes from and goes to a market.
    fn other_end(
        &self,
        cell: CellId,
        posting: &Posting,
        paid: bool,
        currency: Currency,
    ) -> Option<End> {
        let id = if paid { posting.credit } else { posting.debit };
        let account = self.book().account(id)?;
        if account.ledger != Ledger::currency(currency) {
            return None;
        }
        match account.code {
            code::CAPITAL => {
                let said = self.world.annotations.get(&posting.transfer)?;
                Some(self.end(cell, said.counterparty.as_deref()?))
            }
            code::PAID_IN | code::DISTRIBUTED => {
                Some(End::Holding(self.one_holding(chart::sub_of(id))))
            }
            _ => None,
        }
    }

    /// Whose account this is, as far as the office file says.
    fn end(&self, cell: CellId, account: &str) -> End {
        let own = self.world.accounts.get(account.trim());
        if let Some((_, custodian)) = own.filter(|(whose, _)| *whose == cell) {
            return End::Client(*custodian);
        }
        let plain = plain(account);
        match self.holding_paid_at(&plain) {
            Some(holding) => End::Holding(holding),
            None => End::Account(plain),
        }
    }

    /// The first holding on file that is paid into `account`.
    fn holding_paid_at(&self, account: &str) -> Option<InstrumentId> {
        let mut holdings = self.world.private.iter();
        holdings
            .find(|(_, holding)| holding.pay_to.iter().any(|a| a == account))
            .map(|(id, _)| *id)
    }

    /// `fund`, or the first holding that shares an account with it: money
    /// paid to one account is paid to one party.
    fn one_holding(&self, fund: InstrumentId) -> InstrumentId {
        let accounts = self.world.private.get(&fund).map(|h| &h.pay_to[..]);
        accounts
            .unwrap_or_default()
            .iter()
            .filter_map(|account| self.holding_paid_at(account))
            .min()
            .unwrap_or(fund)
    }

    /// A shape as a reviewer reads it.
    fn shown(&self, cell: CellId, shape: &Shape, past: &[Booked]) -> Value {
        let (name, says, numbers) = match shape {
            Shape::Loop(numbers) => (
                "loop",
                "the money would come back to where it started".to_owned(),
                numbers.clone(),
            ),
            Shape::Spread { legs, .. } => (
                "spread",
                format!(
                    "one source paid {} accounts that each pay the same one",
                    legs.len()
                ),
                legs.iter()
                    .flat_map(|(first, second)| [Some(*first), *second])
                    .flatten()
                    .collect(),
            ),
            Shape::Gathering(numbers) => (
                "gathering",
                "this is covered by several smaller payments that came in just before".to_owned(),
                numbers.iter().rev().copied().collect(),
            ),
        };
        let payments: Vec<Value> = numbers
            .into_iter()
            .filter_map(|n| past.get(usize::try_from(n).ok()?))
            .map(|p| {
                json!({
                    "date": date(p.day), "amount": amount(p.amount),
                    "currency": p.amount.currency().code(),
                    "from": self.named(cell, &p.from, p), "to": self.named(cell, &p.to, p),
                })
            })
            .collect();
        json!({ "shape": name, "says": says, "payments": payments })
    }

    /// One end of a payment, in the statement's own words where it is
    /// nobody the office file knows.
    fn named(&self, cell: CellId, end: &End, payment: &Booked) -> String {
        let world = &self.world;
        match end {
            End::Client(at) => {
                let bank = world.custodians.get(at);
                let client = world.clients.get(&cell).map_or("the client", |c| &c.name);
                bank.map_or_else(|| client.to_owned(), |bank| format!("{client} at {bank}"))
            }
            End::Holding(id) => world
                .private
                .get(id)
                .map_or_else(|| id.to_string(), |holding| holding.name.clone()),
            End::Account(number) => {
                let said = world.annotations.get(&payment.posting.transfer);
                said.and_then(|s| s.counterparty.as_ref())
                    .unwrap_or(number)
                    .clone()
            }
            End::Fees => "fees".to_owned(),
        }
    }
}

/// An account number however it is spaced and cased.
fn plain(account: &str) -> String {
    account
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

/// What a payment of `money` between two ends would complete after `past`,
/// which is in order, and whether all of it could be looked at. The shapes
/// number the payments by their place in `past`.
fn shapes_of(past: &[Booked], from: &End, to: &End, money: Money) -> (Vec<Shape>, bool) {
    let mut ends: BTreeMap<&End, u32> = BTreeMap::new();
    let mut number = |end| {
        let next = u32::try_from(ends.len()).unwrap_or(u32::MAX);
        *ends.entry(end).or_insert(next)
    };
    let payment = |time, from, to, money: Money| Payment {
        time,
        from,
        to,
        currency: Ledger::currency(money.currency()).0,
        amount: money.minor().unsigned_abs(),
    };
    let mut shapes = Shapes::new(RULES);
    let mut time = 0;
    for booked in past {
        // The first of a day stands at its beginning, and none before the
        // one booked earlier.
        time = (time + 1).max(days(booked.day) * A_DAY);
        let (from, to) = (number(&booked.from), number(&booked.to));
        let taken = shapes.pay(payment(time, from, to, booked.amount));
        debug_assert!(taken.is_ok(), "time only goes on");
    }
    let (from, to) = (number(from), number(to));
    match shapes.look(payment(time + 1, from, to, money)) {
        Ok(seen) => {
            let whole =
                seen.loops_to == RULES.longest_loop && seen.spreads_whole && seen.gathered_whole;
            (seen.shapes, whole)
        }
        Err(_) => (Vec::new(), false),
    }
}

/// Days since the first of March of the year 0, for a day as `yyyymmdd`.
fn days(yyyymmdd: u32) -> u64 {
    let (year, month, day) = (
        u64::from(yyyymmdd / 10_000),
        u64::from(yyyymmdd / 100 % 100),
        u64::from(yyyymmdd % 100),
    );
    // Years begin in March, so that a leap day is a year's last.
    let year = if month > 2 {
        year
    } else {
        year.saturating_sub(1)
    };
    let month = if month > 2 { month - 3 } else { month + 9 };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day.max(1) - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_as_the_calendar_has_them() {
        assert_eq!(days(20_250_101) - days(20_241_231), 1);
        assert_eq!(days(20_240_301) - days(20_240_228), 2);
        assert_eq!(days(20_250_301) - days(20_250_228), 1);
        assert_eq!(days(21_000_301) - days(21_000_228), 1);
        assert_eq!(days(20_261_225) - days(20_251_225), 365);
        assert_eq!(days(20_010_101) - days(20_000_101), 366);
    }

    #[test]
    fn an_account_is_the_same_however_it_is_written() {
        assert_eq!(plain(" gb82 west 1234 "), "GB82WEST1234");
    }
}
