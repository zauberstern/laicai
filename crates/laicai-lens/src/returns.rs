//! How a portfolio did, measured so that two people get the same number.
//!
//! Two measures, because they answer two questions.
//!
//! *Time-weighted* return asks how the manager did. Money the client paid
//! in or took out is not the manager's doing, so each day's growth is
//! measured on the capital that was there that day and the days are
//! multiplied together. *Modified Dietz* asks how the client's money did
//! over a period, weighting each flow by the share of the period it was
//! invested for. It needs only an opening and a closing valuation.
//!
//! Performance figures are where spreadsheets disagree in the fourth
//! decimal, and each party is sure the other rounded wrongly. Here a
//! linked return is carried as an interval: every link is rounded down for
//! the lower bound and up for the upper, so the true value lies between
//! them. [`Growth::rate`] says whether the interval names one figure at a
//! billionth. It nearly always does. A very narrow one can still lie across
//! the point where one billionth rounds up to the next, and then it says so.

use laicai_core::{Ppb, Rounding, money::div_round};

/// Growth factors are carried at fifteen decimal places.
const SCALE: i128 = 1_000_000_000_000_000;

/// One valuation day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// Days since any fixed date; only differences matter.
    pub day: u32,
    /// What the portfolio was worth at the close, in minor units.
    pub value: i128,
    /// Money the client paid in (positive) or took out (negative) that day.
    pub flow: i128,
}

/// When within the day a flow is taken to have arrived. The two
/// conventions give different returns for the same history, so the choice
/// is an argument and not a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    /// The flow was there all day and shared in the day's result.
    Open,
    /// The flow arrived at the close and did not.
    Close,
}

/// Why a return could not be measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unmeasured {
    /// Fewer than two valuations, or days out of order.
    NoPeriod,
    /// Nothing was invested going into this day, so growth has no base.
    NoCapital {
        /// The day in question.
        day: u32,
    },
    /// The portfolio was worth less than nothing at this close. A linked
    /// return through a negative value means nothing.
    Underwater {
        /// The day in question.
        day: u32,
    },
    /// A figure too large to carry.
    OutOfRange,
}

/// A growth factor known to lie between two bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Growth {
    low: i128,
    high: i128,
}

impl Growth {
    /// No change.
    pub const NONE: Growth = Growth {
        low: SCALE,
        high: SCALE,
    };

    /// The return, in parts per billion, and whether both bounds agree on
    /// it. When they do not, the figure given is the lower bound's.
    #[must_use]
    pub fn rate(&self) -> (Ppb, bool) {
        let ppb = |factor: i128| {
            let r = div_round(factor - SCALE, SCALE / 1_000_000_000, Rounding::HalfEven);
            i64::try_from(r).unwrap_or(if r < 0 { i64::MIN } else { i64::MAX })
        };
        (Ppb(ppb(self.low)), ppb(self.low) == ppb(self.high))
    }

    /// The width of the interval, in units of the fifteenth decimal place.
    #[must_use]
    pub fn slack(&self) -> i128 {
        self.high - self.low
    }

    /// Whether `numerator / denominator` lies within the bounds. For tests
    /// and auditors holding an exact figure from elsewhere.
    #[must_use]
    pub fn contains(&self, numerator: u128, denominator: u128) -> bool {
        let (Ok(low), Ok(high)) = (u128::try_from(self.low), u128::try_from(self.high)) else {
            return false;
        };
        let scale = SCALE.unsigned_abs();
        match (
            low.checked_mul(denominator),
            high.checked_mul(denominator),
            numerator.checked_mul(scale),
        ) {
            (Some(l), Some(h), Some(n)) => l <= n && n <= h,
            _ => false,
        }
    }

    /// This growth followed by `next`.
    fn then(self, num: i128, den: i128) -> Option<Growth> {
        let step = |so_far: i128, mode| {
            let link = div_round(num.checked_mul(SCALE)?, den, mode);
            Some(div_round(so_far.checked_mul(link)?, SCALE, mode))
        };
        Some(Growth {
            low: step(self.low, Rounding::Floor)?,
            high: step(self.high, Rounding::Ceiling)?,
        })
    }
}

/// Time-weighted growth over `days`, which must be in order, one entry per
/// valuation. The first entry is the opening valuation; its flow is
/// ignored, being part of what was valued.
///
/// # Errors
///
/// See [`Unmeasured`].
pub fn time_weighted(days: &[Day], timing: Timing) -> Result<Growth, Unmeasured> {
    if days.len() < 2 {
        return Err(Unmeasured::NoPeriod);
    }
    let mut growth = Growth::NONE;
    for pair in days.windows(2) {
        growth = link(growth, pair[0], pair[1], timing)?;
    }
    Ok(growth)
}

/// Growth `so_far`, carried from the valuation `before` to the next one,
/// `after`. [`time_weighted`] is this, one pair of days after another, so
/// a return that is kept can be carried on from any day and need not be
/// begun again.
///
/// # Errors
///
/// See [`Unmeasured`].
pub fn link(so_far: Growth, before: Day, after: Day, timing: Timing) -> Result<Growth, Unmeasured> {
    if after.day <= before.day {
        return Err(Unmeasured::NoPeriod);
    }
    let (base, result) = match timing {
        Timing::Open => (before.value.checked_add(after.flow), Some(after.value)),
        Timing::Close => (Some(before.value), after.value.checked_sub(after.flow)),
    };
    let (base, result) = base.zip(result).ok_or(Unmeasured::OutOfRange)?;
    if base <= 0 {
        return Err(Unmeasured::NoCapital { day: after.day });
    }
    if result < 0 {
        return Err(Unmeasured::Underwater { day: after.day });
    }
    so_far.then(result, base).ok_or(Unmeasured::OutOfRange)
}

/// Modified Dietz return from `opening` (the valuation at the close of day
/// `from`) to `closing` (at the close of day `to`), given the flows in
/// between as `(day, amount)`. A flow on day `d` is weighted by the share
/// of the period that remained after it, `(to - d) / (to - from)`.
///
/// The whole expression is one fraction of integers, rounded once.
///
/// # Errors
///
/// [`Unmeasured::NoPeriod`] if `to` is not after `from` or a flow lies
/// outside the period; [`Unmeasured::NoCapital`] if the weighted capital
/// is not positive.
pub fn modified_dietz(
    opening: i128,
    closing: i128,
    flows: &[(u32, i128)],
    from: u32,
    to: u32,
) -> Result<Ppb, Unmeasured> {
    if to <= from {
        return Err(Unmeasured::NoPeriod);
    }
    let span = i128::from(to - from);
    let mut net: i128 = 0;
    // The average capital, times the span, so it stays an integer.
    let mut capital = opening.checked_mul(span).ok_or(Unmeasured::OutOfRange)?;
    for (day, amount) in flows {
        if *day <= from || *day > to {
            return Err(Unmeasured::NoPeriod);
        }
        net = net.checked_add(*amount).ok_or(Unmeasured::OutOfRange)?;
        capital = amount
            .checked_mul(i128::from(to - day))
            .and_then(|weighted| capital.checked_add(weighted))
            .ok_or(Unmeasured::OutOfRange)?;
    }
    if capital <= 0 {
        return Err(Unmeasured::NoCapital { day: to });
    }
    let gain = closing
        .checked_sub(opening)
        .and_then(|g| g.checked_sub(net))
        .and_then(|g| g.checked_mul(span))
        .and_then(|g| g.checked_mul(1_000_000_000))
        .ok_or(Unmeasured::OutOfRange)?;
    i64::try_from(div_round(gain, capital, Rounding::HalfEven))
        .map(Ppb)
        .map_err(|_| Unmeasured::OutOfRange)
}

/// A day whose figures changed between two tellings of the same history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revised {
    /// The day.
    pub day: u32,
    /// As first reported, if it was reported at all.
    pub was: Option<Day>,
    /// As now known, if it still exists.
    pub now: Option<Day>,
}

/// What a correction to the books did to a reported return: the days that
/// differ between the history `as_reported` and the history `as_known`
/// now, and the growth under each.
///
/// A restatement that changes a client's performance figure is something
/// they are owed an account of. This is the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restatement {
    /// Days that were added, removed or changed, in order.
    pub revised: Vec<Revised>,
    /// Growth as it was reported.
    pub reported: Result<Growth, Unmeasured>,
    /// Growth as it is now known.
    pub known: Result<Growth, Unmeasured>,
}

/// Compares two tellings of one history. Both must be in day order.
#[must_use]
pub fn restate(as_reported: &[Day], as_known: &[Day], timing: Timing) -> Restatement {
    let mut revised = Vec::new();
    let (mut old, mut new) = (as_reported.iter().peekable(), as_known.iter().peekable());
    loop {
        let entry = match (old.peek(), new.peek()) {
            (None, None) => break,
            (Some(o), Some(n)) if o.day == n.day => {
                let pair = (old.next().copied(), new.next().copied());
                if pair.0 == pair.1 {
                    continue;
                }
                pair
            }
            (Some(o), Some(n)) if o.day < n.day => (old.next().copied(), None),
            (Some(_), None) => (old.next().copied(), None),
            (_, Some(_)) => (None, new.next().copied()),
        };
        if let Some(day) = entry.0.or(entry.1).map(|d| d.day) {
            revised.push(Revised {
                day,
                was: entry.0,
                now: entry.1,
            });
        }
    }
    Restatement {
        revised,
        reported: time_weighted(as_reported, timing),
        known: time_weighted(as_known, timing),
    }
}
