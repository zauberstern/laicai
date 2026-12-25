//! A file of prices, as an office gets one from whoever it buys them
//! from, or types one.
//!
//! There is no one format every vendor sends, so this reads the plainest:
//! a first line that names the four columns, and a line for each price.
//!
//! ```text
//! date;isin;currency;price
//! 2026-01-05;DE000RHW0017;EUR;121.40
//! 2026-01-05;US00ATLAS005;USD;214,10
//! ```
//!
//! The columns are parted by semicolons or by commas, whichever the first
//! line uses. Between semicolons a price may have a decimal comma, as a
//! German spreadsheet writes it; between commas it has a point. Nothing
//! groups thousands.
//!
//! A file is read whole or not at all. One line that cannot be read, one
//! date that never was, one security with two prices for a day: nothing
//! of the file is taken, and the reason names the line. Half a day's
//! prices would value half a portfolio at today's and half at
//! yesterday's, and nobody would see it in the total.
//!
//! What a file cannot say is finer than its currency's smallest unit: a
//! fund price with four decimals is refused and not rounded. See
//! `docs/design/0003-what-comes-next.md`.

use std::collections::BTreeMap;

use laicai_core::{Currency, Money};

/// The columns, in the order they stand in.
const COLUMNS: [&str; 4] = ["date", "isin", "currency", "price"];

/// One line of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Which line of the file, counted from one.
    pub line: usize,
    /// The day the price is for, as `yyyymmdd`.
    pub date: u32,
    /// The security.
    pub isin: String,
    /// What one unit cost at the close.
    pub price: Money,
}

/// How the first line parts `columns`, if it names them and nothing else.
pub(crate) fn parted_by(first: &str, columns: &[&str]) -> Option<char> {
    [';', ','].into_iter().find(|by| {
        let mut names = first
            .split(*by)
            .map(|name| name.trim().to_ascii_lowercase());
        columns
            .iter()
            .all(|column| names.next().as_deref() == Some(column))
            && names.next().is_none()
    })
}

/// The lines of a file that say something, counted from one.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .map(|(at, line)| (at + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty())
}

/// Whether `text` begins as a file of prices does. A bank's file never
/// does, so the two are told apart before either is read.
#[must_use]
pub fn begins(text: &str) -> bool {
    lines(text)
        .next()
        .is_some_and(|(_, first)| parted_by(first, &COLUMNS).is_some())
}

/// A calendar date written `yyyy-mm-dd`, as `yyyymmdd`.
pub(crate) fn day(written: &str) -> Option<u32> {
    let mut parts = written.split('-');
    let mut number = |len: usize| {
        let part = parts.next()?;
        (part.len() == len && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())?
    };
    let (y, m, d) = (number(4)?, number(2)?, number(2)?);
    if parts.next().is_some() {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let longest = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (y >= 1900 && (1..=longest).contains(&d)).then_some(y * 10_000 + m * 100 + d)
}

pub(crate) const NO_ISIN: &str = "an ISIN has twelve letters and digits";

/// An ISIN as the office file writes it.
pub(crate) fn isin_of(written: &str) -> Option<String> {
    let looks = written.len() == 12 && written.bytes().all(|b| b.is_ascii_alphanumeric());
    looks.then(|| written.to_ascii_uppercase())
}

/// A number with a decimal point. Between semicolons a comma can only be
/// the decimal mark.
pub(crate) fn pointed(number: &str, parted_by: char) -> String {
    if parted_by == ';' && !number.contains('.') {
        number.replacen(',', ".", 1)
    } else {
        number.to_owned()
    }
}

/// Reads a file of prices.
///
/// # Errors
///
/// What is wrong with it, and on which line. Nothing of such a file is
/// to be used.
pub fn read(text: &str) -> Result<Vec<Row>, String> {
    let mut lines = lines(text);
    let by = lines
        .next()
        .and_then(|(_, first)| parted_by(first, &COLUMNS))
        .ok_or("a file of prices begins with the line `date;isin;currency;price`")?;
    let mut rows = Vec::new();
    let mut seen: BTreeMap<(String, u32), (usize, Money)> = BTreeMap::new();
    for (line, written) in lines {
        let wrong = |what: &str| format!("line {line}: {what}");
        let fields: Vec<&str> = written.split(by).map(str::trim).collect();
        let [date, isin, currency, price] = fields[..] else {
            return Err(wrong("expected a date, an ISIN, a currency and a price"));
        };
        let date = day(date).ok_or_else(|| wrong("expected a date that exists, yyyy-mm-dd"))?;
        let isin = isin_of(isin).ok_or_else(|| wrong(NO_ISIN))?;
        let currency = Currency::from_code(&currency.to_ascii_uppercase())
            .ok_or_else(|| wrong("not a currency this knows"))?;
        let price = pointed(price, by);
        let price = Money::parse(&price, currency).map_err(|e| {
            wrong(&format!(
                "the price cannot be kept ({e}); it is written like 121.40, no finer than the currency's smallest unit"
            ))
        })?;
        if price.is_negative() {
            return Err(wrong("a price is not negative"));
        }
        match seen.insert((isin.clone(), date), (line, price)) {
            Some((before, other)) if other != price => {
                return Err(wrong(&format!(
                    "line {before} has another price for the same security and day"
                )));
            }
            Some(_) => {}
            None => rows.push(Row {
                line,
                date,
                isin,
                price,
            }),
        }
    }
    if rows.is_empty() {
        return Err("the file has no prices in it".into());
    }
    Ok(rows)
}

#[cfg(test)]
#[allow(
    clippy::inconsistent_digit_grouping,
    reason = "days read best as year_month_day and amounts as euros_cents"
)]
mod tests {
    use super::{begins, read};
    use laicai_core::{Currency, Money};

    const FILE: &str = "date;isin;currency;price\n\
        2026-01-05;DE000RHW0017;EUR;121.40\n\
        2026-01-05;us00atlas005;usd;214,10\n";

    #[test]
    fn a_file_is_read_line_by_line() {
        let rows = read(FILE).expect("reads");
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].line, rows[0].date), (2, 2026_01_05));
        assert_eq!(rows[0].price, Money::from_minor(121_40, Currency::EUR));
        // A decimal comma between semicolons, and small letters.
        assert_eq!(rows[1].isin, "US00ATLAS005");
        assert_eq!(rows[1].price, Money::from_minor(214_10, Currency::USD));
    }

    #[test]
    fn commas_part_the_columns_if_the_first_line_says_so() {
        let text =
            "\u{feff}Date, ISIN, Currency, Price\r\n2026-01-05,DE000RHW0017,EUR,121.4\r\n\r\n";
        let rows = read(text).expect("reads");
        assert_eq!(rows[0].price, Money::from_minor(121_40, Currency::EUR));
        // And then a comma in a price is a fifth column.
        let split = "date,isin,currency,price\n2026-01-05,DE000RHW0017,EUR,121,40\n";
        assert_eq!(
            read(split).unwrap_err(),
            "line 2: expected a date, an ISIN, a currency and a price"
        );
    }

    #[test]
    fn only_a_file_that_begins_as_one_is_one() {
        assert!(begins(FILE));
        assert!(begins("\n\n date , isin , currency , price \n"));
        for other in [
            "",
            "{1:F01NORDDEHHAXXX0000000000}{4:\n:16R:GENL\n-}",
            "isin;date;currency;price\n",
            "date;isin;currency;price;source\n",
            "Dividende Rheinwerk AG, date;isin;currency;price",
        ] {
            assert!(!begins(other), "{other:?}");
            assert!(read(other).is_err(), "{other:?}");
        }
    }

    #[test]
    fn one_bad_line_and_nothing_of_the_file_is_read() {
        let with = |line: &str| read(&format!("{FILE}{line}\n")).unwrap_err();
        assert_eq!(
            with("2026-02-30;DE000RHW0017;EUR;121.40"),
            "line 4: expected a date that exists, yyyy-mm-dd"
        );
        assert_eq!(
            with("05.01.2026;DE000RHW0017;EUR;121.40"),
            "line 4: expected a date that exists, yyyy-mm-dd"
        );
        assert_eq!(
            with("2026-01-06;RHEINWERK;EUR;121.40"),
            "line 4: an ISIN has twelve letters and digits"
        );
        assert_eq!(
            with("2026-01-06;DE000RHW0017;XXQ;121.40"),
            "line 4: not a currency this knows"
        );
        assert_eq!(
            with("2026-01-06;DE000RHW0017;EUR;-1.00"),
            "line 4: a price is not negative"
        );
        assert!(
            with("2026-01-06;DE000RHW0017;EUR;1.234,50")
                .starts_with("line 4: the price cannot be kept")
        );
        assert!(
            with("2026-01-06;DE000RHW0017;EUR;").starts_with("line 4: the price cannot be kept")
        );
        assert_eq!(
            with("2026-01-06;DE000RHW0017;EUR"),
            "line 4: expected a date, an ISIN, a currency and a price"
        );
        assert_eq!(
            read("date;isin;currency;price\n").unwrap_err(),
            "the file has no prices in it"
        );
    }

    #[test]
    fn a_price_finer_than_a_cent_is_refused_and_not_rounded() {
        let fine = read(&format!("{FILE}2026-01-06;DE000EUF1003;EUR;101.2345\n")).unwrap_err();
        assert!(
            fine.starts_with("line 4: the price cannot be kept"),
            "{fine}"
        );
        // Noughts after the cent are no finer.
        assert!(read(&format!("{FILE}2026-01-06;DE000EUF1003;EUR;101.2300\n")).is_ok());
    }

    #[test]
    fn two_prices_for_one_security_and_day_are_one_too_many() {
        assert_eq!(
            read(&format!("{FILE}2026-01-05;DE000RHW0017;EUR;121.50\n")).unwrap_err(),
            "line 4: line 2 has another price for the same security and day"
        );
        // The same line twice says nothing twice.
        let twice = read(&format!("{FILE}2026-01-05;DE000RHW0017;EUR;121.40\n")).expect("reads");
        assert_eq!(twice.len(), 2);
    }
}
