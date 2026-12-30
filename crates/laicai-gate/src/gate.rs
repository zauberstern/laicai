//! The gate. A proposal is refused with every reason, or reserved in the book
//! until a human approves it. Only [`approve`] posts value.
//!
//! Accounting gives the checks: a dividend's legs sum to its gross, capital
//! is not returned beyond its basis, a split conserves value. Models misread
//! corporate actions in ways of their own, a return of capital as a dividend
//! above all, so a proposal can carry a second reading, and any disagreement
//! goes to a person.

use std::collections::BTreeMap;

use laicai_book::{Account, Book, Ledger, Transfer, code};
use laicai_core::money::div_round;
use laicai_core::{
    AccountId, CellId, Currency, CustodianId, InstrumentId, Money, Ppb, Rounding, TransferId, Units,
};
use laicai_flow::Actor;

use crate::chart;
use crate::event::Event;

mod private;
mod reservation;
mod trades;

pub use reservation::{Checked, Denied, Refused, Reserved, approve, release, still_open};
use trades::available;

/// Reference data the gate trusts about a security.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Security {
    /// Currency it pays in.
    pub currency: Currency,
    /// Statutory withholding rate on its dividends, before any treaty relief.
    pub withholding: Ppb,
}

/// Tunables. The defaults are conservative on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Events above this many minor units always see a human.
    pub review_above: i128,
    /// Ticks a reservation waits for approval before lapsing.
    pub reservation_timeout: u64,
    /// The least confidence, in percent, an extractor may report in a
    /// field without the proposal going to a person.
    pub confident_from: u8,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            review_above: 10_000_000,
            reservation_timeout: 7 * 24 * 3600,
            confident_from: 90,
        }
    }
}

/// A booking an agent wants made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    /// The proposer's idempotency key; also seeds the transfer ids.
    pub id: u64,
    /// The cell to book in.
    pub cell: CellId,
    /// The custodian whose cash and holdings the event moves: a bank pays
    /// a dividend on what it keeps, into the account it keeps.
    pub at: CustodianId,
    /// Who proposed it.
    pub by: Actor,
    /// The reading the booking would follow.
    pub reading: Event,
    /// A second reading of the same source, if one was made, and by whom.
    pub second_reading: Option<Second>,
    /// Whether untrusted text (a memo, a scanned notice) shaped the proposal.
    pub steered_by_untrusted: bool,
    /// Fields whoever read the source document would not vouch for.
    pub doubts: Vec<Doubt>,
}

/// A second reading, and whose it is. Two readers rarely make the same
/// mistake; one reader asked twice makes it twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Second {
    /// Who read the source this time.
    pub by: Actor,
    /// What they made of it.
    pub event: Event,
}

/// A field of a reading that its extractor could not stand behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Other fields were tied to a place in the document; this one was not.
    Uncited(&'static str),
    /// The extractor's own confidence in the field, in percent, was below
    /// [`Config::confident_from`].
    Unsure(&'static str, u8),
}

/// Something the gate noticed. Each one either blocks the proposal or sends
/// it to a person; [`Finding::blocks`] says which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// The instrument is not in the reference data.
    UnknownInstrument(InstrumentId),
    /// The event's currency is not the security's.
    WrongCurrency {
        /// What the security pays in.
        expected: Currency,
    },
    /// An amount that must be positive is not.
    NotPositive,
    /// The cell holds none of the instrument, so nothing can be owed on it.
    NoPosition(InstrumentId),
    /// A dividend from a security with statutory withholding shows none.
    WithholdingMissing {
        /// What the statutory rate gives.
        expected: Money,
    },
    /// Withholding is present but differs from the statutory rate; usually a
    /// treaty rate, occasionally a misread.
    WithholdingDiffers {
        /// What the statutory rate gives.
        expected: Money,
    },
    /// More withheld than paid.
    WithholdingExceedsGross,
    /// More capital returned than there is basis to return.
    BasisExceeded {
        /// Basis available after other open reservations.
        available: Money,
    },
    /// A split ratio of zero, or one that changes nothing.
    BadRatio,
    /// The stated cash in lieu is not what the ratio and price give.
    CashInLieuWrong {
        /// What the gate computes.
        expected: Money,
    },
    /// The client has promised nothing to this holding, or not in this
    /// currency.
    NoCommitment(InstrumentId),
    /// A call for more than is left of the promise.
    BeyondCommitment {
        /// What can still be called, after calls already waiting.
        unfunded: Money,
    },
    /// More marked recallable than was paid, or than was ever drawn.
    RecallExceeds {
        /// The most that could be called again.
        most: Money,
    },
    /// A purchase for more than the cash kept at that custodian.
    CashShort {
        /// Cash there, after what open reservations already claim.
        available: Money,
    },
    /// A sale of more units than the custodian keeps.
    BeyondPosition {
        /// Units there, after what open reservations already claim.
        held: Units,
    },
    /// The bank's charges are not less than what the sale fetched.
    CostsExceedProceeds,
    /// Another booking of this security's units or cost is still waiting
    /// for a person. A sale, a purchase and a split are worked out from
    /// the holding as it is, so they are proposed one at a time.
    AnotherWaits(InstrumentId),
    /// The two readings disagree.
    ReadingsDisagree,
    /// Only one reading was made.
    SingleReading,
    /// A second reading agrees, and it is the proposer's own.
    SameReader,
    /// Untrusted text shaped the proposal.
    UntrustedInfluence,
    /// Above the materiality threshold.
    Material,
    /// The extraction behind the proposal has a weak spot.
    Doubtful(Doubt),
}

impl Finding {
    /// Whether this finding refuses the proposal outright.
    pub fn blocks(&self) -> bool {
        !matches!(
            self,
            Finding::WithholdingDiffers { .. }
                | Finding::ReadingsDisagree
                | Finding::SingleReading
                | Finding::SameReader
                | Finding::UntrustedInfluence
                | Finding::Material
                | Finding::Doubtful(_)
        )
    }
}

/// Where a checked proposal goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Routine. Still reserved, still needs a human to post, but can be
    /// approved in bulk.
    Routine,
    /// Needs a person to look at the findings first.
    Review,
}

/// Checks a proposal against the book and the reference data.
pub fn check(
    book: &Book,
    securities: &BTreeMap<InstrumentId, Security>,
    config: &Config,
    proposal: Proposal,
) -> Result<Checked, Refused> {
    let mut work = Work {
        book,
        cell: proposal.cell,
        at: proposal.at,
        // The cell is part of the id: two clients' agents may both call
        // their first proposal number one. [`still_open`] reads it back.
        seed: (u128::from(proposal.cell.0) << 80) | (u128::from(proposal.id) << 16),
        findings: Vec::new(),
        accounts: Vec::new(),
        transfers: Vec::new(),
    };
    let event = &proposal.reading;
    work.book_event(securities, event);
    let Work {
        mut findings,
        accounts,
        mut transfers,
        ..
    } = work;

    match &proposal.second_reading {
        None => findings.push(Finding::SingleReading),
        Some(second) if second.event != *event => findings.push(Finding::ReadingsDisagree),
        Some(second) if second.by == proposal.by => findings.push(Finding::SameReader),
        Some(_) => {}
    }
    if proposal.steered_by_untrusted {
        findings.push(Finding::UntrustedInfluence);
    }
    findings.extend(proposal.doubts.iter().copied().map(Finding::Doubtful));
    if event.amount().minor().unsigned_abs() > config.review_above.unsigned_abs() {
        findings.push(Finding::Material);
    }

    if findings.iter().any(Finding::blocks) {
        return Err(Refused { findings });
    }
    let route = if findings.is_empty() {
        Route::Routine
    } else {
        Route::Review
    };
    let last = transfers.len().saturating_sub(1);
    for (i, t) in transfers.iter_mut().enumerate() {
        t.flags.pending = true;
        t.timeout = config.reservation_timeout;
        t.flags.linked = i < last;
        t.user_data = u128::from(proposal.id);
    }
    Ok(Checked {
        proposal,
        route,
        findings,
        accounts,
        transfers,
    })
}

/// The state of one check: findings so far and the legs being built.
struct Work<'a> {
    book: &'a Book,
    cell: CellId,
    at: CustodianId,
    seed: u128,
    findings: Vec<Finding>,
    accounts: Vec<Account>,
    transfers: Vec<Transfer>,
}

impl Work<'_> {
    /// Adds a leg moving `amount` from `debit` to `credit`; zero legs are
    /// dropped so that, say, a dividend without withholding has one leg.
    fn leg(
        &mut self,
        debit: AccountId,
        credit: AccountId,
        amount: i128,
        ledger: Ledger,
        why: u16,
        effective: u32,
    ) {
        if let Ok(amount) = u128::try_from(amount)
            && amount > 0
        {
            let id = TransferId(self.seed | (self.transfers.len() as u128 + 1));
            self.transfers
                .push(Transfer::new(id, debit, credit, amount, ledger, effective).with_code(why));
        }
    }

    fn security(
        &mut self,
        securities: &BTreeMap<InstrumentId, Security>,
        instrument: InstrumentId,
        currency: Currency,
    ) -> Option<Security> {
        let Some(sec) = securities.get(&instrument).copied() else {
            self.findings.push(Finding::UnknownInstrument(instrument));
            return None;
        };
        if sec.currency != currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return None;
        }
        Some(sec)
    }

    /// Works out the legs of `event`, or the findings that stand in its way.
    fn book_event(&mut self, securities: &BTreeMap<InstrumentId, Security>, event: &Event) {
        match *event {
            Event::Dividend {
                instrument,
                gross,
                withheld,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, gross.currency()) {
                    self.dividend(sec, instrument, gross, withheld, effective);
                }
            }
            Event::ReturnOfCapital {
                instrument,
                amount,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.return_of_capital(sec, instrument, amount, effective);
                }
            }
            Event::Split {
                instrument,
                from,
                to,
                price,
                cash_in_lieu,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, price.currency()) {
                    self.split(sec, instrument, (from, to), price, cash_in_lieu, effective);
                }
            }
            Event::Fee { amount, effective } => self.fee(amount, effective),
            Event::CapitalCall {
                fund,
                amount,
                effective,
            } => self.capital_call(fund, amount, effective),
            Event::Distribution {
                fund,
                amount,
                recallable,
                effective,
            } => self.distribution(fund, amount, recallable, effective),
            Event::Purchase {
                instrument,
                units,
                amount,
                costs,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.purchase(sec, instrument, units, (amount, costs), effective);
                }
            }
            Event::Sale {
                instrument,
                units,
                amount,
                costs,
                effective,
            } => {
                if let Some(sec) = self.security(securities, instrument, amount.currency()) {
                    self.sale(sec, instrument, units, (amount, costs), effective);
                }
            }
        }
    }

    /// Units the custodian keeps for the cell, net of units already
    /// reserved elsewhere.
    fn held(&mut self, instrument: InstrumentId) -> i128 {
        let units = available(
            self.book,
            chart::position_at(self.cell, self.at, instrument),
        );
        if units <= 0 {
            self.findings.push(Finding::NoPosition(instrument));
        }
        units
    }

    fn dividend(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        gross: Money,
        withheld: Money,
        effective: u32,
    ) {
        self.held(instrument);
        if withheld.currency() != sec.currency {
            self.findings.push(Finding::WrongCurrency {
                expected: sec.currency,
            });
            return;
        }
        if gross.minor() <= 0 || withheld.minor() < 0 {
            self.findings.push(Finding::NotPositive);
        } else if withheld.minor() > gross.minor() {
            self.findings.push(Finding::WithholdingExceedsGross);
        } else {
            let expected = gross
                .scale(sec.withholding, Rounding::HalfEven)
                .unwrap_or(gross);
            if withheld.is_zero() && !expected.is_zero() {
                self.findings.push(Finding::WithholdingMissing { expected });
            } else if withheld != expected {
                self.findings.push(Finding::WithholdingDiffers { expected });
            }
        }
        let money = Ledger::currency(sec.currency);
        let income = chart::account(self.cell, money, code::INCOME, instrument.0);
        let tax = chart::account(self.cell, money, code::TAX_WITHHELD, instrument.0);
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        self.leg(
            income,
            cash,
            gross.minor().saturating_sub(withheld.minor()),
            money,
            code::INCOME,
            effective,
        );
        self.leg(
            income,
            tax,
            withheld.minor(),
            money,
            code::TAX_WITHHELD,
            effective,
        );
    }

    fn return_of_capital(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        amount: Money,
        effective: u32,
    ) {
        self.held(instrument);
        let basis = chart::cost_basis(self.cell, sec.currency, instrument);
        let available = Money::from_minor(available(self.book, basis), sec.currency);
        if amount.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        } else if amount.minor() > available.minor() {
            self.findings.push(Finding::BasisExceeded { available });
        }
        let cash = chart::cash_at(self.cell, self.at, sec.currency);
        self.leg(
            basis,
            cash,
            amount.minor(),
            Ledger::currency(sec.currency),
            code::COST_BASIS,
            effective,
        );
    }

    fn split(
        &mut self,
        sec: Security,
        instrument: InstrumentId,
        (from, to): (u32, u32),
        price: Money,
        stated: Money,
        effective: u32,
    ) {
        if self.another_waits(sec.currency, instrument) {
            return;
        }
        let units = self.held(instrument);
        if price.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        }
        let Some((whole, cash)) = (from != to)
            .then(|| split(units, from, to, price))
            .flatten()
        else {
            self.findings.push(Finding::BadRatio);
            return;
        };
        if cash != stated {
            self.findings
                .push(Finding::CashInLieuWrong { expected: cash });
        }
        let shares = Ledger::instrument(instrument);
        let outside = chart::account(self.cell, shares, code::EXTERNAL, 0);
        let mine = chart::position_at(self.cell, self.at, instrument);
        if whole > units {
            self.leg(outside, mine, whole - units, shares, code::SPLIT, effective);
        } else {
            self.leg(mine, outside, units - whole, shares, code::SPLIT, effective);
        }
        let money = Ledger::currency(sec.currency);
        let gains = chart::account(self.cell, money, code::GAINS, 0);
        self.leg(
            gains,
            chart::cash_at(self.cell, self.at, sec.currency),
            cash.minor(),
            money,
            code::GAINS,
            effective,
        );
    }

    fn fee(&mut self, amount: Money, effective: u32) {
        if amount.minor() <= 0 {
            self.findings.push(Finding::NotPositive);
        }
        let money = Ledger::currency(amount.currency());
        let fees = chart::account(self.cell, money, code::FEES, 0);
        self.leg(
            chart::cash_at(self.cell, self.at, amount.currency()),
            fees,
            amount.minor(),
            money,
            code::FEES,
            effective,
        );
    }
}

/// Whole units after the split, and the cash owed for the fraction.
///
/// `units · to / from` is floored to the micro-unit, and the dust below is
/// not paid for. The fraction of a whole unit is sold at `price · from / to`,
/// rounded half-even in one division.
pub fn split(units: i128, from: u32, to: u32, price: Money) -> Option<(i128, Money)> {
    if from == 0 || to == 0 {
        return None;
    }
    let (from, to) = (i128::from(from), i128::from(to));
    let after = units.checked_mul(to)? / from;
    let whole = after - after % Units::ONE.0;
    let fraction = after - whole;
    let cash = div_round(
        fraction.checked_mul(price.minor())?.checked_mul(from)?,
        to * Units::ONE.0,
        Rounding::HalfEven,
    );
    Some((whole, Money::from_minor(cash, price.currency())))
}
