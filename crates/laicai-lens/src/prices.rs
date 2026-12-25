//! What each security cost at the close of each day a price was given.
//!
//! A portfolio's worth on a past day is its units that day at the prices
//! of that day. Only one price per security is not enough for that: the
//! office gives one for some days and none for others, and now and then
//! it takes one back and gives another. So a price is kept with its day,
//! and a day with none is valued at the last one before it, never at one
//! that came after: what a security cost on Friday says nothing certain
//! about Thursday, and a figure made with it could not have been known
//! on Thursday.
//!
//! The table is a sorted map and nothing more. It does not know what a
//! currency is; a security has one, and whoever fills this in sees to it
//! that every price of a security is in it.

use std::collections::BTreeMap;

use laicai_core::InstrumentId;

/// What giving a price did to the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    /// The security had no price for that day.
    New,
    /// It had this very price.
    Same,
    /// It had another, which this one replaces.
    Corrected {
        /// The price it replaces, in minor units.
        was: i128,
    },
}

/// Prices in minor units of each security's own currency, by security and
/// day (`yyyymmdd`).
#[derive(Clone, Debug, Default)]
pub struct Prices {
    by_day: BTreeMap<(InstrumentId, u32), i128>,
    /// Every security and day whose price was set or replaced, in the
    /// order it happened. Whoever keeps figures made from these prices
    /// remembers how far down this list they have read.
    changed: Vec<(InstrumentId, u32)>,
}

/// Two tables are the same when they hold the same prices, however each
/// came by them.
impl PartialEq for Prices {
    fn eq(&self, other: &Prices) -> bool {
        self.by_day == other.by_day
    }
}

impl Eq for Prices {}

impl Prices {
    /// A table with no price in it.
    #[must_use]
    pub fn new() -> Prices {
        Prices::default()
    }

    /// Notes that `instrument` cost `price` at the close of `day`.
    pub fn give(&mut self, instrument: InstrumentId, day: u32, price: i128) -> Given {
        let given = match self.by_day.insert((instrument, day), price) {
            None => Given::New,
            Some(was) if was == price => Given::Same,
            Some(was) => Given::Corrected { was },
        };
        if given != Given::Same {
            self.changed.push((instrument, day));
        }
        given
    }

    /// The securities and days whose price was set or replaced since
    /// `mark`, a number [`Prices::mark`] gave earlier; all of them from
    /// zero.
    #[must_use]
    pub fn changed_since(&self, mark: usize) -> &[(InstrumentId, u32)] {
        self.changed.get(mark..).unwrap_or_default()
    }

    /// Where the list of changes ends now.
    #[must_use]
    pub fn mark(&self) -> usize {
        self.changed.len()
    }

    /// The price given for exactly `day`, if one was.
    #[must_use]
    pub fn on(&self, instrument: InstrumentId, day: u32) -> Option<i128> {
        self.by_day.get(&(instrument, day)).copied()
    }

    /// The last price given for `day` or a day before it, with its day.
    #[must_use]
    pub fn on_or_before(&self, instrument: InstrumentId, day: u32) -> Option<(u32, i128)> {
        self.by_day
            .range((instrument, 0)..=(instrument, day))
            .next_back()
            .map(|((_, day), price)| (*day, *price))
    }

    /// The latest price given, with its day.
    #[must_use]
    pub fn latest(&self, instrument: InstrumentId) -> Option<(u32, i128)> {
        self.on_or_before(instrument, u32::MAX)
    }

    /// The days from `from` to `to`, both included, that `instrument` has
    /// a price for, oldest first.
    pub fn days(&self, instrument: InstrumentId, from: u32, to: u32) -> impl Iterator<Item = u32> {
        let within = (from <= to).then(|| self.by_day.range((instrument, from)..=(instrument, to)));
        within.into_iter().flatten().map(|((_, day), _)| *day)
    }

    /// How many prices are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_day.len()
    }

    /// Whether none is.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_day.is_empty()
    }
}

#[cfg(test)]
#[allow(
    clippy::inconsistent_digit_grouping,
    reason = "days read best as year_month_day and amounts as euros_cents"
)]
mod tests {
    use super::{Given, Prices};
    use laicai_core::InstrumentId;

    const A: InstrumentId = InstrumentId(1);
    const B: InstrumentId = InstrumentId(2);

    fn table() -> Prices {
        let mut prices = Prices::new();
        assert_eq!(prices.give(A, 2025_01_02, 120_00), Given::New);
        assert_eq!(prices.give(A, 2025_03_31, 117_00), Given::New);
        assert_eq!(prices.give(B, 2025_02_14, 45_50), Given::New);
        prices
    }

    #[test]
    fn a_day_without_a_price_takes_the_last_one_before_it() {
        let prices = table();
        assert_eq!(
            prices.on_or_before(A, 2025_02_10),
            Some((2025_01_02, 120_00))
        );
        assert_eq!(
            prices.on_or_before(A, 2025_03_31),
            Some((2025_03_31, 117_00))
        );
        assert_eq!(
            prices.on_or_before(A, 2026_01_01),
            Some((2025_03_31, 117_00))
        );
        assert_eq!(prices.on(A, 2025_02_10), None);
    }

    #[test]
    fn a_later_price_never_stands_in_for_an_earlier_day() {
        let prices = table();
        assert_eq!(prices.on_or_before(A, 2025_01_01), None);
        assert_eq!(prices.on_or_before(B, 2025_02_13), None);
    }

    #[test]
    fn one_securitys_prices_are_not_anothers() {
        let prices = table();
        // B's only price is between A's two, and neither sees it.
        assert_eq!(
            prices.on_or_before(A, 2025_02_20),
            Some((2025_01_02, 120_00))
        );
        assert_eq!(prices.latest(B), Some((2025_02_14, 45_50)));
        assert_eq!(prices.latest(InstrumentId(3)), None);
        assert_eq!(
            prices.days(A, 0, u32::MAX).collect::<Vec<_>>(),
            [2025_01_02, 2025_03_31]
        );
        assert_eq!(prices.days(A, 2025_01_03, 2025_03_30).count(), 0);
        assert_eq!(prices.days(A, 2025_03_31, 2025_01_02).count(), 0);
    }

    #[test]
    fn a_price_given_again_says_whether_it_changed() {
        let mut prices = table();
        assert_eq!(prices.give(A, 2025_03_31, 117_00), Given::Same);
        assert_eq!(
            prices.give(A, 2025_03_31, 118_00),
            Given::Corrected { was: 117_00 }
        );
        assert_eq!(prices.on(A, 2025_03_31), Some(118_00));
        assert_eq!(prices.len(), 3);
    }
}
