//! The house's time, which is the book's.
//!
//! The house reads no clock. It is told the time, and tells the book, whose
//! own count of what it has done then stands at that second. So the time is
//! in the journal, never goes back, and is there again after a restart, and
//! a payment that is only good until a certain second is a reservation the
//! book itself lets go of.

/// How far the book counts in one second. It counts one for every transfer,
/// so a house that does more than this in a second runs ahead of the time
/// it was told, and never behind.
pub const SECOND: u64 = 1 << 24;

const DAY: u64 = 86_400;

/// The second (since 1970, in whatever zone the house keeps) on which a
/// `yyyymmdd` begins. The caller vouches that there is such a day. Nothing
/// before 1970.
#[must_use]
pub fn midnight(date: u32) -> Option<u64> {
    let date = u64::from(date);
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    // Counted from 1 March of the year nought, so the leap day comes last.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year.checked_sub(1)?, month + 9)
    };
    let days = 365 * year + year / 4 - year / 100 + year / 400;
    let days = days + (153 * month + 2) / 5 + day.checked_sub(1)?;
    // 719,468 of those had passed on 1 January 1970.
    days.checked_sub(719_468).map(|days| days * DAY)
}

/// The day (`yyyymmdd`) a second is on.
#[must_use]
pub fn date_of(second: u64) -> u32 {
    let days = second / DAY + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = if month < 10 {
        (year, month + 3)
    } else {
        (year + 1, month - 9)
    };
    let date = (era * 400 + year) * 10_000 + month * 100 + day;
    u32::try_from(date).unwrap_or(u32::MAX)
}

/// `2026-12-23 09:30:00`
#[must_use]
pub fn written(second: u64) -> String {
    let (date, time) = (date_of(second), second % DAY);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        date / 10_000,
        date / 100 % 100,
        date % 100,
        time / 3_600,
        time / 60 % 60,
        time % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_seconds_go_there_and_back() {
        assert_eq!(midnight(19_700_101), Some(0));
        assert_eq!(midnight(20_000_229), Some(951_782_400));
        assert_eq!(midnight(19_691_231), None);
        assert_eq!(written(951_782_400 + 34_201), "2000-02-29 09:30:01");
        // Every day of eight centuries, each one after the last.
        let mut before = 0;
        for day in 0..292_194 {
            let date = date_of(day * DAY + DAY - 1);
            assert!(date > before);
            assert_eq!(midnight(date), Some(day * DAY));
            before = date;
        }
    }
}
