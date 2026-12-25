//! A file that says what funds hold, as a fund files it once a quarter and
//! files again when it was wrong.
//!
//! ```text
//! date;fund;isin;weight
//! 2026-09-30;DE000EUF1003;DE000RHW0017;0,30
//! 2026-09-30;DE000EUF1003;DE000ALP0012;0,25
//! ```
//!
//! The date is the day the fund held this. A later day takes the place of
//! an earlier one and never the other way round, whichever file comes
//! first; a second file for the same day is a correction of the first.
//!
//! A weight is a share of the fund, as in the office file: 0.30 is thirty
//! percent. The columns are parted as in a file of prices, and between
//! semicolons a weight may have a decimal comma. All the lines for a fund
//! together are what it holds from then on, whatever it held before; a
//! fund the file does not name keeps what it had. What a fund's lines
//! leave out of the whole is reported as unmapped, never guessed.
//!
//! A file is read whole or not at all, and the reason names the line.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::Ppb;

use crate::prices::{NO_ISIN, day, isin_of, lines, parted_by, pointed};

/// The columns, in the order they stand in.
const COLUMNS: [&str; 4] = ["date", "fund", "isin", "weight"];

/// What one fund holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filing {
    /// The first line of the file about it, counted from one.
    pub line: usize,
    /// The day it held this, as `yyyymmdd`.
    pub date: u32,
    /// The fund, by ISIN.
    pub fund: String,
    /// What it holds, by ISIN, and how much of the fund that is.
    pub holds: Vec<(String, Ppb)>,
}

/// Whether `text` begins as such a file does. A bank's file and a file of
/// prices never do.
#[must_use]
pub fn begins(text: &str) -> bool {
    lines(text)
        .next()
        .is_some_and(|(_, first)| parted_by(first, &COLUMNS).is_some())
}

/// Reads what funds hold, by fund, in the order the file first names them.
///
/// # Errors
///
/// What is wrong with it, and on which line. Nothing of such a file is to
/// be used.
pub fn read(text: &str) -> Result<Vec<Filing>, String> {
    let mut lines = lines(text);
    let by = lines
        .next()
        .and_then(|(_, first)| parted_by(first, &COLUMNS))
        .ok_or("a file of what funds hold begins with the line `date;fund;isin;weight`")?;
    let mut filings: Vec<Filing> = Vec::new();
    // Where each fund's filing is, and what it has lines for. A fund may
    // have tens of thousands.
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    let mut held: Vec<(BTreeSet<String>, i64)> = Vec::new();
    for (line, written) in lines {
        let wrong = |what: &str| format!("line {line}: {what}");
        let fields: Vec<&str> = written.split(by).map(str::trim).collect();
        let [date, fund, isin, weight] = fields[..] else {
            return Err(wrong("expected a date, a fund, what it holds and a weight"));
        };
        let date = day(date).ok_or_else(|| wrong("expected a date that exists, yyyy-mm-dd"))?;
        let fund = isin_of(fund).ok_or_else(|| wrong(NO_ISIN))?;
        let isin = isin_of(isin).ok_or_else(|| wrong(NO_ISIN))?;
        let weight = Ppb::parse(&pointed(weight, by))
            .ok()
            .filter(|w| (Ppb::ZERO..=Ppb::ONE).contains(w))
            .ok_or_else(|| {
                wrong("a weight is a share of the fund from 0 to 1, with at most nine decimals")
            })?;
        let at = *places.entry(fund.clone()).or_insert(filings.len());
        if at == filings.len() {
            filings.push(Filing {
                line,
                date,
                fund,
                holds: Vec::new(),
            });
            held.push((BTreeSet::new(), 0));
        }
        let (filing, (securities, total)) = (&mut filings[at], &mut held[at]);
        if filing.date != date {
            return Err(wrong("the fund has a line for another day"));
        }
        if !securities.insert(isin.clone()) {
            return Err(wrong("the fund has another line for the same security"));
        }
        filing.holds.push((isin, weight));
        *total += weight.0;
        if *total > Ppb::ONE.0 {
            return Err(wrong("the fund's weights come to more than all of it"));
        }
    }
    if filings.is_empty() {
        return Err("the file says of no fund what it holds".into());
    }
    Ok(filings)
}

#[cfg(test)]
mod tests {
    use super::{begins, read};
    use laicai_core::Ppb;

    const FILE: &str = "date;fund;isin;weight\n\
        2026-09-30;DE000EUF1003;DE000RHW0017;0,30\n\
        2026-08-31;IE00WQETF011;DE000EUF1003;1\n\
        2026-09-30;de000euf1003;DE000ALP0012;0.7\n";

    #[test]
    fn a_funds_lines_are_put_together_wherever_they_stand() {
        let filings = read(FILE).expect("reads");
        assert_eq!(filings.len(), 2);
        assert_eq!((filings[0].line, &*filings[0].fund), (2, "DE000EUF1003"));
        assert_eq!(
            filings.iter().map(|f| f.date).collect::<Vec<_>>(),
            [20_260_930, 20_260_831]
        );
        let held = [
            ("DE000RHW0017".to_owned(), Ppb::percent(30)),
            ("DE000ALP0012".to_owned(), Ppb::percent(70)),
        ];
        assert_eq!(filings[0].holds, held);
        assert_eq!((filings[1].line, filings[1].holds.len()), (3, 1));
        let commas = FILE.replace("0,30", "0.30").replace(';', ",");
        assert_eq!(read(&commas).expect("reads"), filings);
    }

    #[test]
    fn it_is_told_from_a_file_of_prices_by_its_first_line() {
        assert!(begins(FILE));
        assert!(!begins("date;isin;currency;price\n"));
        assert!(!begins("fund;isin;weight\n"));
        assert!(!crate::prices::begins(FILE));
    }

    #[test]
    fn one_bad_line_and_nothing_of_the_file_is_read() {
        let with = |line: &str| read(&format!("{FILE}2026-09-30;{line}\n")).unwrap_err();
        for (line, why) in [
            ("DE000EUF1003;DE000HNS0019", "expected a date, a fund"),
            ("DE000EUF1003;HANSE;0.1", "an ISIN has twelve"),
            ("EUROPA;DE000HNS0019;0.1", "an ISIN has twelve"),
            ("IE00WQETF012;DE000HNS0019;-0.1", "a weight is a share"),
            ("IE00WQETF012;DE000HNS0019;30%", "a weight is a share"),
            ("IE00WQETF012;DE000HNS0019;1.1", "a weight is a share"),
            ("DE000EUF1003;DE000RHW0017;0", "the fund has another line"),
            (
                "IE00WQETF011;DE000HNS0019;0",
                "the fund has a line for another day",
            ),
            (
                "DE000EUF1003;DE000HNS0019;0.000000001",
                "the fund's weights come to more",
            ),
        ] {
            let said = with(line);
            assert!(
                said.starts_with(&format!("line 5: {why}")),
                "{line}: {said}"
            );
        }
        assert!(read("date;fund;isin;weight\n").is_err());
        assert!(read(&FILE.replace("2026-09-30", "2026-09-31")).is_err());
        assert!(read("date;isin;currency;price\n").is_err());
    }
}
