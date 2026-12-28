//! `laicai report` and `laicai reproduce`: what the books said before.
//!
//! Both read the journal and change nothing.

use std::fmt::Write as _;
use std::io::{self, BufWriter, Write as _};

use laicai_book::{Command, Journal, MemStorage, PagedBook};
use laicai_core::{CellId, CustodianId, Money, Units};
use laicai_flow::Tool;
use laicai_seal::archive;
use laicai_wire::past::{self, Again, Archived, Line, Question};
use laicai_wire::{Keys, World};
use serde_json::{Value, json};

use crate::{DEMO_PSEUDONYMS, archive_and_notary, flag, number, office, seed};

/// Prints a client's cash and holdings at the end of a day, as the book
/// knew them at some moment, and marks what has been restated since.
///
/// A journal can only be read from its beginning, and a client's last
/// booking may be its last. So every client is told from one reading of it,
/// where a run for each would begin again each time.
pub(crate) fn report(args: &[String]) -> Result<(), String> {
    let one = cell(args)?;
    if one.is_some() == args.iter().any(|a| a == "--every-client") {
        return Err("whose? give either --cell <id> or --every-client".into());
    }
    let on = flag(args, "--on")
        .map(|text| day(text).ok_or_else(|| format!("--on wants a yyyy-mm-dd date, got `{text}`")))
        .transpose()?;
    let known_at = flag(args, "--known-at").map(moment).transpose()?;
    let (world, commands) = books(args)?;
    if let Some(cell) = one
        && !world.clients.contains_key(&cell)
    {
        return Err(format!("this office has no client {}", cell.0));
    }
    let mut book = PagedBook::default();
    for command in &commands {
        book.execute(command).map_err(|e| e.to_string())?;
    }
    book.memory().check().map_err(|broken| {
        format!("the journal replays to a book that does not hold: {broken:?}")
    })?;

    let cells: Vec<CellId> = match one {
        Some(cell) => vec![cell],
        None => world.clients.keys().copied().collect(),
    };
    let failed = |e: io::Error| format!("writing the report: {e}");
    let mut to = BufWriter::new(io::stdout().lock());
    for cell in cells {
        let told = tell(&world, &book, cell, on, known_at)?;
        to.write_all(told.as_bytes()).map_err(failed)?;
    }
    to.flush().map_err(failed)
}

/// What `book` has for `cell` at the end of `on`, as known at `known_at`.
fn tell(
    world: &World,
    book: &PagedBook,
    cell: CellId,
    on: Option<u32>,
    known_at: Option<u64>,
) -> Result<String, String> {
    let lines = past::statement(
        book,
        cell,
        on.unwrap_or(u32::MAX),
        known_at.unwrap_or(u64::MAX),
    )
    .map_err(|e| e.to_string())?;
    let mut out = format!(
        "client {}, {}, {}\n",
        cell.0,
        on.map_or("every day on the books".to_owned(), |d| format!(
            "at the end of {:04}-{:02}-{:02}",
            d / 10_000,
            d / 100 % 100,
            d % 100
        )),
        match known_at {
            None => "as known now".to_owned(),
            Some(t) if t <= book.memory().clock() =>
                format!("as known when the book's clock read {t}"),
            Some(t) => format!(
                "as known now: the book's clock reads {} and has not reached {t}, so this may still change",
                book.memory().clock()
            ),
        },
    );
    // Without a day, whatever was booked since counts, and a new booking
    // restates nothing.
    let since = if on.is_some() {
        "restated since"
    } else {
        "now"
    };
    for line in &lines {
        let (what, then, now) = describe(world, line);
        let _ = write!(out, "  {what:<44} {then:>20}");
        if line.then != line.now {
            let _ = write!(out, "   {since}: {now}");
        }
        let _ = write!(out, "   account {}", line.account.0);
        out.push('\n');
    }
    if lines.is_empty() {
        out.push_str("  nothing\n");
    }
    Ok(out)
}

/// Puts an archived question to the books as they stood, and says whether
/// they give the archived answer.
pub(crate) fn reproduce(args: &[String]) -> Result<(), String> {
    let (path, notary) = archive_and_notary(args)?;
    let wanted =
        flag(args, "--entry").ok_or("--entry says which answer; a receipt calls it `index`")?;
    let wanted: u64 = wanted
        .parse()
        .map_err(|_| format!("--entry wants a number, got `{wanted}`"))?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let audit = archive::audit(&bytes, &notary).map_err(|e| format!("{path}: {e}"))?;
    let Archived {
        key,
        payload,
        before,
        signed_at,
        at,
    } = past::archived(&bytes, wanted)
        .ok_or_else(|| format!("{path}: holds {} entries, numbered from 0", audit.entries))?;
    let answer: Value =
        serde_json::from_slice(payload).map_err(|e| format!("entry {wanted}: {e}"))?;
    if let Some(event) = answer.get("event").and_then(Value::as_str) {
        return Err(format!(
            "entry {wanted} records an event ({event}), not an answer; there is nothing to ask again"
        ));
    }

    let (mut world, commands) = books(args)?;
    // The office file has the prices the office began with. Those that
    // came as files since are in the log, up to this answer.
    past::files_before(&bytes, wanted, &mut world)?;
    let logged = before.and_then(Question::logged).filter(|q| q.is(&key));
    let question = logged.map_or_else(|| question(args, &world, &key), |q| Ok(Some(q)))?;
    let question = question.ok_or_else(|| {
        format!(
            "entry {wanted} answers a question these options do not spell out. This part of the \
             log keeps only a hash of it: give --cell, --tool and --arguments and it will \
             confirm them"
        )
    })?;
    // Only a list of transactions shows pseudonyms, and only the operator
    // holds the key they are made with.
    let pseudonyms = if question.tool == Tool::Transactions {
        seed(args, "LAICAI_PSEUDONYM_SEED", DEMO_PSEUDONYMS)?
    } else {
        [0; 32]
    };
    let keys = Keys {
        // Signs only a log that is thrown away.
        notary: [0; 32],
        pseudonyms,
    };
    let asked = format!("`{}` for client {}", question.tool.name(), question.cell.0);
    let again = past::reproduce(world, &commands, &question, at, &answer, &keys);
    match again.map_err(|e| e.to_string())? {
        Again::Same {
            commands,
            except,
            late,
        } => {
            println!("entry {wanted}, {asked}, signed at {signed_at}");
            println!("reproduced: the books after {commands} commands give the same answer");
            if !except.is_empty() {
                let except = except.join("` and `");
                println!("(but for `{except}`: about the run and not about the books)");
            }
            if late {
                println!(
                    "but by then the book's clock had passed {at}: either the machine's clock had \
                     been set back, or this answer is not from when its signature says"
                );
            }
            Ok(())
        }
        Again::Different { instead } => {
            let instead = match instead {
                Ok(data) => data.to_string(),
                Err(refusal) => format!("a refusal: {}", refusal.0),
            };
            Err(format!(
                "entry {wanted}, {asked}, does NOT reproduce.\n  archived: {answer}\n  the books: {instead}\n\
                 Rates, names and the prices the office began with come from the office file and \
                 not from the journal: check first that it is the one that was being served"
            ))
        }
        Again::TooEarly => Err(format!(
            "the journal ends before {at}, a time the log had reached when entry {wanted} was \
             signed; it is not the whole journal, or not this archive's"
        )),
        Again::NotFromTheBooks => Err(format!(
            "`{}` answers from what its session had been told, not from the books alone, so the \
             journal cannot repeat it; its entry in the archive is the record",
            question.tool.name()
        )),
    }
}

/// The office and the whole journal, which must be of that office.
fn books(args: &[String]) -> Result<(World, Vec<Command>), String> {
    let path = flag(args, "--journal").ok_or("--journal is required")?;
    let (mut world, setup, whose) = office(args)?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    // On a copy in memory, so that a torn tail is reported by whoever
    // owns the file and not cut off here.
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| format!("{path}: {e}"))?;
    // The office may have grown since, but not have become another one.
    world
        .resume(&setup, &found.commands, 0)
        .map_err(|e| format!("{path}: this journal is not of {whose}: {e}"))?;
    Ok((world, found.commands))
}

/// The question `key` stands for: the one spelled out, or the first
/// that asks some tool about some client with no arguments.
fn question(
    args: &[String],
    world: &World,
    key: &laicai_core::Digest,
) -> Result<Option<Question>, String> {
    let arguments = match flag(args, "--arguments") {
        None => json!({}),
        Some(text) => serde_json::from_str(text).map_err(|e| format!("--arguments: {e}"))?,
    };
    let cells: Vec<CellId> = match cell(args)? {
        Some(cell) => vec![cell],
        None => world.clients.keys().copied().collect(),
    };
    let tools = match flag(args, "--tool") {
        Some(name) => vec![Tool::from_name(name).ok_or_else(|| format!("no tool named `{name}`"))?],
        None => Tool::ALL.to_vec(),
    };
    Ok(cells
        .into_iter()
        .flat_map(|cell| tools.iter().map(move |tool| (cell, *tool)))
        .map(|(cell, tool)| Question {
            cell,
            tool,
            arguments: arguments.clone(),
        })
        .find(|question| question.is(key)))
}

fn cell(args: &[String]) -> Result<Option<CellId>, String> {
    flag(args, "--cell")
        .map(|_| {
            u32::try_from(number(args, "--cell", 0)?)
                .map(CellId)
                .map_err(|_| "--cell is too large".to_owned())
        })
        .transpose()
}

/// What a line counts, and its two balances written out.
fn describe(world: &World, line: &Line) -> (String, String, String) {
    let keeper = if line.custodian == CustodianId::HOUSE {
        String::new()
    } else {
        let name = world.custodians.get(&line.custodian);
        format!(" at {}", name.map_or("an unknown bank", String::as_str))
    };
    if let Some(currency) = line.ledger.as_currency() {
        let money = |minor| Money::from_minor(minor, currency).to_string();
        return (format!("cash{keeper}"), money(line.then), money(line.now));
    }
    let name = line
        .ledger
        .as_instrument()
        .and_then(|id| world.instruments.get(&id))
        .map_or("an instrument not on file", |i| i.name.as_str());
    let units = |n| Units(n).to_string();
    (format!("{name}{keeper}"), units(line.then), units(line.now))
}

/// A date that exists, `yyyy-mm-dd`, as `yyyymmdd`.
pub(crate) fn day(text: &str) -> Option<u32> {
    match laicai_seal::claims::dates(text).as_slice() {
        [(span, date)] if *span == (0..text.len()) && text.contains('-') => Some(*date),
        _ => None,
    }
}

/// A reading of the book's clock, which a server keeps in Unix seconds:
/// a number of them, such as an answer's `as_of`, or a date, meaning the
/// midnight in UTC that ends it.
fn moment(text: &str) -> Result<u64, String> {
    if let Ok(seconds) = text.parse() {
        return Ok(seconds);
    }
    day(text)
        .and_then(end_of_day)
        .ok_or_else(|| format!("--known-at wants seconds or a yyyy-mm-dd date, got `{text}`"))
}

/// The Unix second at which a date is over, by counting days since 1 March of the
/// year zero, so that the leap day comes last. Nothing before 1970.
fn end_of_day(date: u32) -> Option<u64> {
    let (year, month, day) = (
        u64::from(date / 10_000),
        u64::from(date / 100 % 100),
        u64::from(date % 100),
    );
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year.checked_sub(1)?, month + 9)
    };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    // 719,468 of those days had passed on 1 January 1970.
    Some((days.checked_sub(719_468)? + 1) * 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_ends_at_midnight_in_utc() {
        for (date, end) in [
            (19_700_101, 86_400),
            (20_000_229, 951_868_800),
            (20_000_301, 951_955_200),
            (20_260_331, 1_775_001_600),
        ] {
            assert_eq!(end_of_day(date), Some(end), "{date}");
        }
        assert_eq!(end_of_day(19_691_231), None);
    }

    #[test]
    fn a_moment_is_seconds_or_a_date_that_exists() {
        assert_eq!(moment("12"), Ok(12));
        assert_eq!(moment("1970-01-01"), Ok(86_400));
        assert!(moment("2026-02-30").is_err());
        assert!(moment("yesterday").is_err());
    }
}
