//! Buying and selling.

use laicai_book::{Book, Ledger, code};
use laicai_core::{AccountId, Currency, CustodianId, InstrumentId, Money, Units};

use super::{Finding, Security, Work, rules};
use crate::chart;

impl Work<'_> {
    /// The checks a purchase and a sale share. `false` if the figures are
    /// not ones a booking can be built from.
    fn trade_figures(&mut self, sec: Security, units: Units, amount: Money, costs: Money) -> bool {
        if costs.currency() != sec.currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return false;
        }
        if units.0 <= 0 || amount.minor() <= 0 || costs.minor() < 0 {
            self.findings.push(Finding::NotPositive);
            return false;
        }
        true
    }

    /// Whether a booking of `instrument`'s units, at any custodian, or of
    /// its cost is still waiting. Says so in the findings if one is.
    pub(super) fn another_waits(&mut self, currency: Currency, instrument: InstrumentId) -> bool {
        let shares = Ledger::instrument(instrument);
        let basis = chart::cost_basis(self.cell, currency, instrument);
        let waits = self
            .book
            .accounts_between(chart::of(self.cell))
            .filter(|a| (a.code == code::POSITION && a.ledger == shares) || a.id == basis)
            .any(|a| a.debits_pending > 0 || a.credits_pending > 0);
        if waits {
            self.findings.push(Finding::AnotherWaits(instrument));
        }
        waits
    }

    /// Notes the accounts the cell lacks for holding `instrument` at this
    /// custodian. Cash is never among them: a custodian the client has no
    /// cash at cannot have sold them anything.
    pub(super) fn open(&mut self, currency: Currency, instrument: InstrumentId) {
        let mut wanted = chart::open(self.cell, currency, &[instrument]);
        if self.at != CustodianId::HOUSE {
            wanted.extend(chart::custody(self.cell, self.at, currency, &[instrument]));
        }
        for account in wanted {
            let its_own = account.ledger == Ledger::instrument(instrument)
                || chart::sub_of(account.id) == instrument;
            if its_own
                && account.code != code::CASH
                && self.book.account(account.id).is_none()
                && self.accounts.iter().all(|a| a.id != account.id)
            {
                self.accounts.push(account);
            }
        }
    }

    /// Units in, and cash out into what they cost. The bank's charges are
    /// part of the cost: that is what the units cost the client, and what
    /// a later sale is measured against.
    pub(super) fn purchase(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        units: Units,
        (amount, costs): (Money, Money),
        effective: u32,
    ) {
        if !self.trade_figures(sec, units, amount, costs)
            || self.another_waits(sec.currency, instrument)
        {
            return;
        }
        let Ok(total) = amount.checked_add(costs) else {
            self.findings.push(Finding::NotPositive);
            return;
        };
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        let there = available(self.book, cash).max(0);
        if rules::taken(total.minor(), there).is_err() {
            self.findings.push(Finding::CashShort {
                available: Money::from_minor(there, sec.currency),
            });
        }
        self.open(sec.currency, instrument);
        let shares = Ledger::instrument(instrument);
        self.leg(
            chart::account(self.cell, shares, code::EXTERNAL, 0),
            chart::position_at(self.cell, self.at, instrument),
            units.0,
            shares,
            code::POSITION,
            effective,
        );
        self.leg(
            cash,
            chart::cost_basis(self.cell, sec.currency, instrument),
            total.minor(),
            Ledger::currency(sec.currency),
            code::COST_BASIS,
            effective,
        );
    }

    /// Units out, their share of the cost with them, and the difference to
    /// what they fetched as a gain or a loss.
    ///
    /// Cost is kept per security and not per lot, so what is held counts over
    /// every custodian.
    pub(super) fn sale(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        units: Units,
        (amount, costs): (Money, Money),
        effective: u32,
    ) {
        if !self.trade_figures(sec, units, amount, costs)
            || self.another_waits(sec.currency, instrument)
        {
            return;
        }
        if costs.minor() >= amount.minor() {
            self.findings.push(Finding::CostsExceedProceeds);
            return;
        }
        let here = self.held(instrument);
        if here <= 0 {
            return;
        }
        if units.0 > here {
            self.findings
                .push(Finding::BeyondPosition { held: Units(here) });
            return;
        }
        let shares = Ledger::instrument(instrument);
        let everywhere: i128 = self
            .book
            .accounts_between(chart::of(self.cell))
            .filter(|a| a.code == code::POSITION && a.ledger == shares)
            .map(|a| available(self.book, a.id).max(0))
            .sum();
        let basis = chart::cost_basis(self.cell, sec.currency, instrument);
        let cost = available(self.book, basis).max(0);
        let Some(released) = rules::released(cost, units.0, everywhere) else {
            self.findings.push(Finding::NotPositive);
            return;
        };
        let sale = rules::sale(released, amount.minor() - costs.minor());
        let money = Ledger::currency(sec.currency);
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        let gains = chart::account(self.cell, money, code::GAINS, 0);
        self.leg(
            chart::position_at(self.cell, self.at, instrument),
            chart::account(self.cell, shares, code::EXTERNAL, 0),
            units.0,
            shares,
            code::POSITION,
            effective,
        );
        self.leg(
            basis,
            cash,
            sale.cost_back,
            money,
            code::COST_BASIS,
            effective,
        );
        self.leg(gains, cash, sale.gain, money, code::GAINS, effective);
        self.leg(basis, gains, sale.loss, money, code::GAINS, effective);
    }
}

/// A holding's credit balance less what open reservations already claim.
pub(super) fn available(book: &Book, account: AccountId) -> i128 {
    book.account(account).map_or(0, rules::free)
}
