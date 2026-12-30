//! Files read a line at a time, and every line that cannot be read named.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read as _};

use laicai_wire::payments::{COLUMNS, Names, Payment};

/// The most bytes a line has.
const LONGEST_LINE: u64 = 1 << 12;

/// The lines of a file after the first, which has to be `columns`, each
/// with its place in the file. Lines with nothing on them are passed over.
/// Without a path it is the standard input that is read.
pub(crate) fn rows(
    path: Option<&str>,
    columns: &'static str,
) -> Result<impl Iterator<Item = Result<(usize, String), String>> + use<>, String> {
    let mut input: Box<dyn BufRead> = match path {
        Some(path) => Box::new(BufReader::new(
            File::open(path).map_err(|e| format!("{path}: {e}"))?,
        )),
        None => Box::new(io::stdin().lock()),
    };
    let mut lines = (1..).map_while(move |at| line(&mut input, at).transpose());
    let first = lines.next().transpose()?.map(|(_, line)| line);
    let first = first.unwrap_or_default();
    if first.trim_start_matches('\u{feff}').trim_end() != columns {
        return Err(format!("the first line has to be `{columns}`"));
    }
    Ok(lines.filter(|line| line.as_ref().map_or(true, |(_, l)| !l.trim().is_empty())))
}

/// The payments of a file, each with its line, and `names` filled as they
/// come.
pub(crate) fn payments<'a>(
    path: Option<&str>,
    names: &'a mut Names,
) -> Result<impl Iterator<Item = Result<(usize, Payment), String>> + use<'a>, String> {
    Ok(rows(path, COLUMNS)?.map(|line| {
        let (at, line) = line?;
        let payment = names.read(&line);
        payment
            .map(|payment| (at, payment))
            .map_err(|e| format!("line {at}: {e}"))
    }))
}

/// All payments of a file at once, in the sequence of time.
pub(crate) fn all_payments(
    path: Option<&str>,
    names: &mut Names,
) -> Result<Vec<(usize, Payment)>, String> {
    let all = payments(path, names)?.collect::<Result<Vec<_>, _>>()?;
    if let Some(two) = all.windows(2).find(|two| two[1].1.time < two[0].1.time) {
        let (at, before) = (two[1].0, two[0].1.time);
        return Err(format!(
            "line {at}: its time is before {before}, the last line's"
        ));
    }
    Ok(all)
}

/// The line `at` of `input`, or nothing at its end.
fn line(input: &mut dyn BufRead, at: usize) -> Result<Option<(usize, String)>, String> {
    let mut line = Vec::new();
    let mut some = input.take(LONGEST_LINE);
    some.read_until(b'\n', &mut line)
        .map_err(|e| format!("line {at}: {e}"))?;
    if line.is_empty() {
        return Ok(None);
    }
    if !line.ends_with(b"\n") && some.limit() == 0 {
        return Err(format!("line {at}: longer than any line here is"));
    }
    let line = String::from_utf8(line).map_err(|_| format!("line {at}: not UTF-8"))?;
    Ok(Some((at, line)))
}
