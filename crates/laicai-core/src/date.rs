//! Days, counted.

/// The day `yyyymmdd` as a number, one more for every day of the proleptic
/// Gregorian calendar. Only differences mean anything.
#[must_use]
pub const fn day_number(yyyymmdd: u32) -> u32 {
    let (y, m, d) = (yyyymmdd / 10_000, yyyymmdd / 100 % 100, yyyymmdd % 100);
    // Count years from March, so the leap day is the last day of the year.
    let (y, m) = if m < 3 {
        (y.saturating_sub(1), m + 9)
    } else {
        (y, m - 3)
    };
    y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d
}
