//! Private holdings: calls and distributions.

use laicai_book::{Ledger, code};
use laicai_core::{Currency, InstrumentId, Money};

use super::rules::{self, Not};
use super::trades::available;
use super::{Finding, Work};
use crate::chart;

impl Work<'_> {
    /// Whether the cell has a commitment to `fund` in `currency`; a
    /// finding if not.
    fn committed(&mut self, fund: InstrumentId, currency: Currency) -> bool {
        let unfunded = chart::account(
            self.cell,
            Ledger::currency(currency),
            code::UNFUNDED,
            fund.0,
        );
        let known = self.book.account(unfunded).is_some();
        if !known {
            self.findings.push(Finding::NoCommitment(fund));
        }
        known
    }

    /// Cash to the holding, and the same amount off what is still
    /// promised. The second leg is not money moving; it is the promise
    /// being used up, kept in the book so that it cannot be used twice.
    pub(super) fn capital_call(&mut self, fund: InstrumentId, amount: Money, effective: u32) {
        let currency = amount.currency();
        if !self.committed(fund, currency) {
            return;
        }
        let money = Ledger::currency(currency);
        let of = |code| chart::account(self.cell, money, code, fund.0);
        let unfunded = Money::from_minor(available(self.book, of(code::UNFUNDED)), currency);
        match rules::taken(amount.minor(), unfunded.minor()) {
            Ok(_) => {}
            Err(Not::Positive) => self.findings.push(Finding::NotPositive),
            Err(Not::Covered) => self.findings.push(Finding::BeyondCommitment { unfunded }),
        }
        let (paid_in, promise, drawn) = (of(code::PAID_IN), of(code::UNFUNDED), of(code::DRAWN));
        let cash = chart::cash_at(self.cell, self.at, currency);
        self.leg(
            cash,
            paid_in,
            amount.minor(),
            money,
            code::PAID_IN,
            effective,
        );
        self.leg(
            promise,
            drawn,
            amount.minor(),
            money,
            code::DRAWN,
            effective,
        );
    }

    /// Cash from the holding; what is recallable goes back onto the
    /// promise.
    pub(super) fn distribution(
        &mut self,
        fund: InstrumentId,
        amount: Money,
        recallable: Money,
        effective: u32,
    ) {
        let currency = amount.currency();
        if !self.committed(fund, currency) {
            return;
        }
        let money = Ledger::currency(currency);
        let of = |code| chart::account(self.cell, money, code, fund.0);
        let drawn = available(self.book, of(code::DRAWN));
        let most = Money::from_minor(amount.minor().min(drawn).max(0), currency);
        if amount.minor() <= 0 || recallable.minor() < 0 {
            self.findings.push(Finding::NotPositive);
        } else if recallable.currency() != currency {
            self.findings
                .push(Finding::WrongCurrency { expected: currency });
        } else if recallable.minor() > most.minor() {
            self.findings.push(Finding::RecallExceeds { most });
        }
        let (distributed, promise, used) =
            (of(code::DISTRIBUTED), of(code::UNFUNDED), of(code::DRAWN));
        let cash = chart::cash_at(self.cell, self.at, currency);
        self.leg(
            distributed,
            cash,
            amount.minor(),
            money,
            code::DISTRIBUTED,
            effective,
        );
        self.leg(
            used,
            promise,
            recallable.minor(),
            money,
            code::UNFUNDED,
            effective,
        );
    }
}
