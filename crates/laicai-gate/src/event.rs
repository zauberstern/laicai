//! What an agent can propose: the corporate actions and charges that make up
//! most of a wealth manager's manual booking queue.

use laicai_core::{InstrumentId, Money, Units};

/// One economic event, as read from a custodian statement or notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A cash dividend. `withheld` is tax deducted at source; the custodian
    /// pays `gross − withheld`.
    Dividend {
        /// The paying security.
        instrument: InstrumentId,
        /// Before withholding.
        gross: Money,
        /// Withheld at source.
        withheld: Money,
        /// Pay date, `yyyymmdd`.
        effective: u32,
    },
    /// Capital handed back to holders. Not income: it lowers the cost basis,
    /// and only as far as there is basis to lower.
    ReturnOfCapital {
        /// The paying security.
        instrument: InstrumentId,
        /// Amount paid.
        amount: Money,
        /// Pay date, `yyyymmdd`.
        effective: u32,
    },
    /// `to` new units for every `from` old ones. Whole units are kept;
    /// the fraction is paid out in cash.
    Split {
        /// The security.
        instrument: InstrumentId,
        /// Old units in the ratio.
        from: u32,
        /// New units in the ratio.
        to: u32,
        /// Price of one *old* unit used to settle fractions.
        price: Money,
        /// Cash paid for the fractional remainder, as the notice states it.
        cash_in_lieu: Money,
        /// Ex date, `yyyymmdd`.
        effective: u32,
    },
    /// A fee charged to the account.
    Fee {
        /// Amount charged.
        amount: Money,
        /// Value date, `yyyymmdd`.
        effective: u32,
    },
    /// A private holding draws on what was promised to it.
    CapitalCall {
        /// The holding.
        fund: InstrumentId,
        /// Amount called.
        amount: Money,
        /// Due date, `yyyymmdd`.
        effective: u32,
    },
    /// A private holding sends money back. Some of it may be `recallable`:
    /// the manager keeps the right to call it again, so it counts once
    /// more toward what is still promised.
    Distribution {
        /// The holding.
        fund: InstrumentId,
        /// Amount paid.
        amount: Money,
        /// The part that may be called again.
        recallable: Money,
        /// Pay date, `yyyymmdd`.
        effective: u32,
    },
    /// Units bought for cash at the custodian that keeps them. What the
    /// bank charged for the trade is part of what the units cost.
    Purchase {
        /// The security bought.
        instrument: InstrumentId,
        /// How many units.
        units: Units,
        /// What the units themselves cost, before the bank's charges.
        amount: Money,
        /// The bank's charges for the trade; may be zero.
        costs: Money,
        /// Settlement date, `yyyymmdd`.
        effective: u32,
    },
    /// Units sold for cash. The cost of the units sold leaves with them,
    /// at the average; what the bank charged comes off the proceeds.
    Sale {
        /// The security sold.
        instrument: InstrumentId,
        /// How many units.
        units: Units,
        /// What the units fetched, before the bank's charges.
        amount: Money,
        /// The bank's charges for the trade; may be zero.
        costs: Money,
        /// Settlement date, `yyyymmdd`.
        effective: u32,
    },
}

impl Event {
    /// The security it is about. A fee is about none, and a private holding
    /// is not a security.
    pub fn instrument(&self) -> Option<InstrumentId> {
        match self {
            Event::Dividend { instrument, .. }
            | Event::ReturnOfCapital { instrument, .. }
            | Event::Split { instrument, .. }
            | Event::Purchase { instrument, .. }
            | Event::Sale { instrument, .. } => Some(*instrument),
            Event::Fee { .. } | Event::CapitalCall { .. } | Event::Distribution { .. } => None,
        }
    }

    /// The headline amount, for materiality.
    pub fn amount(&self) -> Money {
        match self {
            Event::Dividend { gross, .. } => *gross,
            Event::ReturnOfCapital { amount, .. }
            | Event::Fee { amount, .. }
            | Event::CapitalCall { amount, .. }
            | Event::Distribution { amount, .. }
            | Event::Purchase { amount, .. }
            | Event::Sale { amount, .. } => *amount,
            Event::Split { cash_in_lieu, .. } => *cash_in_lieu,
        }
    }
}
