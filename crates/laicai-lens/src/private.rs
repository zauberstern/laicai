//! What a private holding has returned, with the doubt written down.
//!
//! A buyout fund has no price. It has money called, money sent back, and
//! a manager's opinion of what is left. The figure everyone quotes for
//! such a thing is the internal rate of return: the one yearly rate at
//! which the money paid in would have grown into the money got out.
//!
//! No formula gives that rate. Every implementation searches for it, and
//! a spreadsheet's search stops when it is tired, with a figure and no
//! word on how good it is. This one searches in integers and returns two
//! rates the true one provably lies between. When the cash flows admit
//! more than one rate, which they can, it says so and names none.
//!
//! The arithmetic is fixed point with sixty-four binary places. Every
//! product is rounded down for a lower bound and up for an upper one, so
//! rounding widens the answer and never moves it.

use laicai_core::{Ppb, Rounding, money::div_round};

/// One, in fixed point.
const ONE: u128 = 1 << 64;

/// The search is over a daily factor no greater than one: the factor a
/// day's loss shrinks money by, down to a yearly loss of about 99 %, or
/// the factor a day's wait discounts money by, down to a yearly gain of
/// about 1,000 %. Outside them a rate is a curiosity. Keeping the factor
/// at or below one keeps every power of it at or below one, so twenty
/// years of days cannot overflow.
const DEEPEST_LOSS: u128 = 18_215_465_342_071_839_544;
const DEEPEST_DISCOUNT: u128 = 18_325_953_989_167_433_525;

/// Amounts are scaled up to about this many bits before the search, so
/// that rounding to a whole unit costs nothing that can be seen.
const WORKING_BITS: u32 = 100;

/// Days the rate is quoted over.
const YEAR: u32 = 365;

/// Money moving between the investor and the holding on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flow {
    /// Days since any fixed date; only differences matter.
    pub day: u32,
    /// Minor units: negative when the investor paid in, positive when the
    /// investor was paid. What the holding is still worth goes in as a
    /// last positive flow on the day it was valued.
    pub amount: i128,
}

/// Why no rate is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRate {
    /// Money only ever went one way, so there is nothing to compare.
    OneWay,
    /// More than one rate fits these flows, and choosing among them would
    /// be an opinion.
    Ambiguous,
    /// The rate is worse than about -99 % or better than about +1,000 % a
    /// year, or the amounts are too large to carry.
    OutOfRange,
}

/// A yearly rate known to lie between two bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    /// The rate is at least this.
    pub low: Ppb,
    /// And at most this.
    pub high: Ppb,
}

impl Rate {
    /// The rate rounded to a multiple of `step`, and whether both bounds
    /// round to it. When they do not, the figure is the lower bound's.
    #[must_use]
    pub fn to_the_nearest(&self, step: Ppb) -> (Ppb, bool) {
        let round = |p: Ppb| {
            let steps = div_round(i128::from(p.0), i128::from(step.0), Rounding::HalfEven);
            i64::try_from(steps * i128::from(step.0)).unwrap_or(p.0)
        };
        (Ppb(round(self.low)), round(self.low) == round(self.high))
    }
}

/// `a · b` in fixed point, rounded down or up. `None` if it does not fit.
fn mul(a: u128, b: u128, up: bool) -> Option<u128> {
    const LOW: u128 = (1 << 64) - 1;
    let (a1, a0, b1, b0) = (a >> 64, a & LOW, b >> 64, b & LOW);
    let low = a0 * b0;
    let high = a1.checked_mul(b1)?.checked_mul(ONE)?;
    high.checked_add(a1 * b0)?
        .checked_add(a0 * b1)?
        .checked_add(low >> 64)?
        .checked_add(u128::from(up && low & LOW != 0))
}

/// `g` to the power `n`, rounded down or up throughout.
fn pow(g: u128, mut n: u32, up: bool) -> Option<u128> {
    let (mut result, mut square) = (ONE, g);
    while n > 0 {
        if n & 1 == 1 {
            result = mul(result, square, up)?;
        }
        n >>= 1;
        if n > 0 {
            square = mul(square, square, up)?;
        }
    }
    Some(result)
}

/// `sum of amount · x^days` over `terms`, as a lower and an upper bound.
/// With `x` a day's shrinkage and `days` counted to the last flow, this
/// is what the flows grew to; with `x` a day's discount and `days`
/// counted from the first, what they were worth at the start. Either
/// way its sign is the question: at the rate sought it is nothing.
fn weighed(terms: &[(u32, i128)], x: u128) -> Option<(i128, i128)> {
    let (mut low, mut high) = (0_i128, 0_i128);
    for &(days, amount) in terms {
        let size = amount.unsigned_abs();
        let part = |up| i128::try_from(mul(size, pow(x, days, up)?, up)?).ok();
        let (least, most) = (part(false)?, part(true)?);
        if amount >= 0 {
            low = low.checked_add(least)?;
            high = high.checked_add(most)?;
        } else {
            low = low.checked_sub(most)?;
            high = high.checked_sub(least)?;
        }
    }
    Some((low, high))
}

/// How many times a sequence changes sign, zeros skipped.
fn sign_changes(values: impl Iterator<Item = i128>) -> usize {
    let mut signs = values.filter(|v| *v != 0).map(i128::signum);
    let Some(mut last) = signs.next() else {
        return 0;
    };
    let mut changes = 0;
    for sign in signs {
        if sign != last {
            changes += 1;
            last = sign;
        }
    }
    changes
}

/// The internal rate of return of `flows`, which must be in day order.
///
/// A rate is named only when it is the only one. If the flows change
/// direction once (paid in, then paid out) there is exactly one, by
/// Descartes' rule of signs. If they change more often, as when a fund
/// calls again after distributing, there is still exactly one rate above
/// zero whenever the running total crosses zero once and ends positive
/// (Norstrøm, 1972), and that one is returned. Anything else is
/// [`NoRate::Ambiguous`].
///
/// # Errors
///
/// See [`NoRate`].
pub fn internal_rate(flows: &[Flow]) -> Result<Rate, NoRate> {
    if flows.windows(2).any(|pair| pair[0].day > pair[1].day) {
        return Err(NoRate::OutOfRange);
    }
    let mut total = 0_i128;
    let mut running = Vec::with_capacity(flows.len());
    for flow in flows {
        total = total.checked_add(flow.amount).ok_or(NoRate::OutOfRange)?;
        running.push(total);
    }
    match sign_changes(flows.iter().map(|f| f.amount)) {
        0 => return Err(NoRate::OneWay),
        1 => {}
        _ if total > 0 && sign_changes(running.into_iter()) == 1 => {}
        _ => return Err(NoRate::Ambiguous),
    }
    if total == 0 {
        // Exactly what was paid came back: the one rate is nothing.
        return Ok(Rate {
            low: Ppb(0),
            high: Ppb(0),
        });
    }
    let (first, last) = (flows[0].day, flows[flows.len() - 1].day);
    let largest = flows.iter().map(|f| f.amount.unsigned_abs()).max();
    let room = largest.map_or(0, u128::leading_zeros);
    let lift = (room + WORKING_BITS).saturating_sub(128);
    if room + WORKING_BITS < 128 || flows.len() > 1 << 20 {
        return Err(NoRate::OutOfRange);
    }
    // With one change of direction the total's sign says which side of
    // zero the rate is on: a gain is found by discounting to the first
    // day, a loss by shrinking to the last.
    let paid_first = flows
        .iter()
        .find(|f| f.amount != 0)
        .is_some_and(|f| f.amount < 0);
    let gain = if paid_first { total > 0 } else { total < 0 };
    let terms: Vec<(u32, i128)> = flows
        .iter()
        .map(|f| {
            (
                if gain { f.day - first } else { last - f.day },
                f.amount << lift,
            )
        })
        .collect();
    let far = if gain { DEEPEST_DISCOUNT } else { DEEPEST_LOSS };

    // A sign that survives the rounding is the true sign.
    let sign = |x: u128| match weighed(&terms, x) {
        Some((low, _)) if low > 0 => Some(1),
        Some((_, high)) if high < 0 => Some(-1),
        _ => None,
    };
    let at_one = total.signum();
    if sign(far) != Some(-at_one) {
        return Err(NoRate::OutOfRange);
    }
    // The factor nearest the root that is still certainly on each side of
    // it. The root is between them.
    let edge = |side: i128, mut inside: u128, mut outside: u128| {
        while inside.abs_diff(outside) > 1 {
            let mid = inside.midpoint(outside);
            if sign(mid) == Some(side) {
                inside = mid;
            } else {
                outside = mid;
            }
        }
        inside
    };
    let smaller = edge(-at_one, far, ONE);
    let larger = edge(at_one, ONE, far);
    // A year at the factor, as growth: the factor itself for a loss, one
    // over it for a gain, where the larger discount is the lower rate.
    let yearly = |x: u128, up: bool| {
        let year = if gain {
            let discount = pow(x, YEAR, !up)?;
            (u128::MAX / discount).checked_add(u128::from(up))?
        } else {
            pow(x, YEAR, up)?
        };
        let growth = i128::try_from(year).ok()? - (1_i128 << 64);
        let scaled = growth.checked_mul(i128::from(Ppb::ONE.0))?;
        let mode = if up {
            Rounding::Ceiling
        } else {
            Rounding::Floor
        };
        i64::try_from(div_round(scaled, 1_i128 << 64, mode)).ok()
    };
    let (slow, fast) = if gain {
        (larger, smaller)
    } else {
        (smaller, larger)
    };
    match (yearly(slow, false), yearly(fast, true)) {
        (Some(low), Some(high)) => Ok(Rate {
            low: Ppb(low),
            high: Ppb(high),
        }),
        _ => Err(NoRate::OutOfRange),
    }
}

/// `got` as a multiple of `paid`, where one is [`Ppb::ONE`]: the "1.8x"
/// of a fund report. `None` when nothing was paid or the multiple is
/// beyond carrying.
#[must_use]
pub fn multiple(got: i128, paid: i128) -> Option<Ppb> {
    if paid <= 0 || got < 0 {
        return None;
    }
    let scaled = got.checked_mul(i128::from(Ppb::ONE.0))?;
    i64::try_from(div_round(scaled, paid, Rounding::HalfEven))
        .ok()
        .map(Ppb)
}

#[cfg(test)]
#[allow(
    clippy::inconsistent_digit_grouping,
    reason = "amounts read best as euros_cents"
)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn flows(of: &[(u32, i128)]) -> Vec<Flow> {
        of.iter()
            .map(|&(day, amount)| Flow { day, amount })
            .collect()
    }

    #[test]
    fn a_year_at_ten_percent_is_ten_percent() {
        let rate = internal_rate(&flows(&[(0, -1_000_00), (365, 1_100_00)])).unwrap();
        assert!(rate.low.0 <= 100_000_000 && 100_000_000 <= rate.high.0);
        assert!(rate.high.0 - rate.low.0 <= 2, "{rate:?}");
        assert_eq!(rate.to_the_nearest(Ppb(100_000)), (Ppb(100_000_000), true));
    }

    #[test]
    fn doubling_in_two_years_is_the_square_root_of_two() {
        let rate = internal_rate(&flows(&[(0, -500_000_00), (730, 1_000_000_00)])).unwrap();
        // 1.41421356237...
        assert!(rate.low.0 <= 414_213_562 && 414_213_563 <= rate.high.0 + 1);
        assert!(rate.high.0 - rate.low.0 <= 2, "{rate:?}");
    }

    #[test]
    fn a_loss_is_a_rate_below_zero() {
        let rate = internal_rate(&flows(&[(0, -1_000_00), (365, 900_00)])).unwrap();
        assert_eq!(rate.to_the_nearest(Ppb(100_000)), (Ppb(-100_000_000), true));
    }

    #[test]
    fn a_day_on_which_nothing_moved_changes_nothing() {
        let plain = flows(&[(365, -100_00), (730, 150_00)]);
        let padded = flows(&[(0, 0), (365, -100_00), (500, 0), (730, 150_00)]);
        assert_eq!(internal_rate(&padded), internal_rate(&plain));
        assert_eq!(
            internal_rate(&plain).unwrap().to_the_nearest(Ppb(100_000)),
            (Ppb(500_000_000), true)
        );
    }

    #[test]
    fn money_that_only_went_one_way_has_no_rate() {
        assert_eq!(
            internal_rate(&flows(&[(0, -1_000), (90, -2_000)])),
            Err(NoRate::OneWay)
        );
        assert_eq!(internal_rate(&[]), Err(NoRate::OneWay));
    }

    #[test]
    fn two_rates_that_both_fit_are_not_chosen_between() {
        // The textbook pump: -1.6, +10, -10 a year apart has rates of 25 %
        // and 400 %.
        let pump = flows(&[(0, -1_600), (365, 10_000), (730, -10_000)]);
        assert_eq!(internal_rate(&pump), Err(NoRate::Ambiguous));
    }

    #[test]
    fn a_fund_that_calls_again_after_distributing_still_has_one_rate() {
        let fund = flows(&[
            (0, -400_000_00),
            (200, -300_000_00),
            (700, 250_000_00),
            (900, -100_000_00),
            (1500, 500_000_00),
            (2200, 600_000_00),
        ]);
        let rate = internal_rate(&fund).unwrap();
        assert!(rate.low.0 > 0 && rate.high.0 - rate.low.0 <= 4, "{rate:?}");
        // Discounted a touch slower than the low bound the fund is worth
        // something at the start; a touch faster than the high, less than
        // nothing.
        let first = fund[0].day;
        let terms: Vec<(u32, i128)> = fund.iter().map(|f| (f.day - first, f.amount)).collect();
        let discount = |ppb: i64| {
            // The daily discount whose year is this rate, by bisection.
            let year = u128::MAX / (ONE + ONE / 1_000_000_000 * u128::try_from(ppb).unwrap());
            let (mut lo, mut hi) = (DEEPEST_DISCOUNT, ONE);
            while hi - lo > 1 {
                let mid = lo.midpoint(hi);
                if pow(mid, YEAR, false).unwrap() <= year {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let slower = weighed(&terms, discount(rate.low.0 - 1_000)).unwrap();
        let faster = weighed(&terms, discount(rate.high.0 + 1_000)).unwrap();
        assert!(slower.0 > 0 && faster.1 < 0, "{slower:?} {faster:?}");
    }

    #[test]
    fn a_rate_beyond_the_range_is_refused_and_not_clamped() {
        let absurd = flows(&[(0, -1), (1, 1_000_000)]);
        assert_eq!(internal_rate(&absurd), Err(NoRate::OutOfRange));
        let unordered = flows(&[(5, -1_000), (1, 2_000)]);
        assert_eq!(internal_rate(&unordered), Err(NoRate::OutOfRange));
    }

    #[test]
    fn multiples_are_what_was_got_over_what_was_paid() {
        assert_eq!(multiple(185, 100), Some(Ppb(1_850_000_000)));
        assert_eq!(multiple(0, 100), Some(Ppb(0)));
        assert_eq!(multiple(100, 0), None);
    }

    proptest! {
        /// Grow each payment at a known daily factor and pay the lot back
        /// on the last day. The rate found must bracket that factor's
        /// yearly rate, tightly, whatever the amounts and dates.
        #[test]
        fn the_bounds_hold_the_rate_the_flows_were_built_from(
            millionths in -2_000_i64..2_000,
            paid in prop::collection::vec((0_u32..3_000, 100_000_000_i128..10_000_000_000_000), 1..12),
            held in 30_u32..2_000,
        ) {
            let g = ONE.checked_add_signed(i128::from(millionths) * (1_i128 << 64) / 1_000_000).unwrap();
            let last = paid.iter().map(|(day, _)| *day).max().unwrap() + held;
            let mut built: Vec<Flow> = paid
                .iter()
                .map(|&(day, amount)| Flow { day, amount: -amount })
                .collect();
            built.sort_by_key(|f| f.day);
            let mut least = 0_u128;
            for flow in &built {
                let size = flow.amount.unsigned_abs();
                least += mul(size, pow(g, last - flow.day, false).unwrap(), false).unwrap();
            }
            // Paying back anything between the two bounds is consistent
            // with the factor; pay the lower.
            prop_assume!(least > 0);
            built.push(Flow { day: last, amount: i128::try_from(least).unwrap() });
            let rate = internal_rate(&built).unwrap();
            let year = |up| i128::try_from(pow(g, YEAR, up).unwrap()).unwrap() - (1_i128 << 64);
            let ppb = |factor: i128, mode| div_round(factor * 1_000_000_000, 1_i128 << 64, mode);
            // The payment was rounded down by less than one unit per flow,
            // on a hundred million or more held a month or more: a few
            // parts per million of a year's rate at the very worst.
            let slack = 5_000;
            prop_assert!(i128::from(rate.low.0) <= ppb(year(true), Rounding::Ceiling));
            prop_assert!(i128::from(rate.high.0) >= ppb(year(false), Rounding::Floor) - slack);
            prop_assert!(rate.low <= rate.high && rate.high.0 - rate.low.0 <= 4, "{:?}", rate);
        }
    }
}
