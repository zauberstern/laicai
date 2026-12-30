//! `laicai pair`: a bank's statement held against a book.
//!
//! Every line of the one that can be a line of the other is weighed
//! against all the rest at once, not taken in turn, and a pair that could
//! as well have been another says so. What nobody has is printed last: the
//! lines somebody has to look into.

use std::io::{self, BufWriter, Write};

use laicai_core::{Currency, Money};
use laicai_wire::day_number;
use laicai_wire::pairing::{Line, reconcile};
use serde_json::{Value, json};

use crate::past::day;
use crate::{feed, flag, number};

/// The first line of either file. The text comes last and may have commas.
const COLUMNS: &str = "date,currency,amount,text";

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let read = |name: &str| {
        let path = flag(args, name).ok_or_else(|| format!("give {name} <file>"))?;
        lines(path).map_err(|e| format!("{path}: {e}"))
    };
    let (statement, book) = (read("--statement")?, read("--book")?);
    let days = number(args, "--days", 5)?;
    let days = u32::try_from(days).ok().filter(|d| *d <= 366);
    let days = days.ok_or("--days is no more than 366")?;
    let found = reconcile(&statement.1, &book.1, days)
        .map_err(|e| format!("a pairing without its proof: {e:?}"))?;

    let mut out = BufWriter::new(io::stdout().lock());
    let mut say = |row: Value| writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"));
    let of = |lines: &[usize], file: &[usize]| lines.iter().map(|l| file[*l]).collect::<Vec<_>>();
    let mut sure = 0;
    for m in &found.matches {
        sure += usize::from(m.sure);
        say(json!({
            "statement": of(&m.statement, &statement.0), "book": of(&m.book, &book.0),
            "days_apart": m.days, "sure": m.sure,
        }))?;
    }
    for (name, alone, file) in [
        ("statement", &found.statement_alone, &statement),
        ("book", &found.book_alone, &book),
    ] {
        for at in alone {
            let line = &file.1[*at];
            let amount = Money::from_minor(line.amount, line.currency);
            say(json!({
                name: file.0[*at], "alone": true,
                "amount": amount.to_string(), "text": line.text,
            }))?;
        }
    }
    say(json!({
        "matched": found.matches.len(), "sure": sure,
        "alone_in_statement": found.statement_alone.len(),
        "alone_in_book": found.book_alone.len(),
    }))?;
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

/// The lines of a file, and the place of each in it.
fn lines(path: &str) -> Result<(Vec<usize>, Vec<Line>), String> {
    let (mut places, mut lines) = (Vec::new(), Vec::new());
    for row in feed::rows(Some(path), COLUMNS)? {
        let (at, row) = row?;
        places.push(at);
        lines.push(line(&row).map_err(|e| format!("line {at}: {e}"))?);
    }
    Ok((places, lines))
}

fn line(row: &str) -> Result<Line, String> {
    let mut fields = row.trim_end().splitn(4, ',').map(str::trim);
    let mut next = || fields.next().unwrap_or_default();
    let (date, code, amount, text) = (next(), next(), next(), next());
    let date = day(date).ok_or_else(|| format!("`{date}` is not a yyyy-mm-dd date"))?;
    let currency = Currency::from_code(code)
        .ok_or_else(|| format!("`{code}` is not a currency laicai knows"))?;
    let amount = Money::parse(amount, currency)
        .map_err(|_| format!("`{amount}` is not an amount in {currency}, such as -101.25"))?;
    Ok(Line {
        day: day_number(date),
        currency,
        amount: amount.minor(),
        text: text.trim_matches('"').to_owned(),
    })
}
