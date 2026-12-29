//! `laicai replay`: what a strategy's account would have come to on
//! recorded days, kept in a book that can say no.
//!
//! A tape says what the markets did each day and what the strategy wanted
//! at its close. The account is kept in whole numbers, its margin is a
//! reservation, and when the book has no room for that the account is
//! closed. Nothing is sent anywhere: this reads files.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use laicai_book::{FileStorage, Journal};
use laicai_market::lag::Days;
use laicai_market::replay::{Closed, Day, LARGEST, MILLION, Price, Replay, Terms};
use serde_json::json;

use crate::{flag, number};

/// The first line of a tape, which says what it is.
const FIRST: &str = "laicai replay tape 1";

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let tapes: Vec<&String> = (args.iter().zip(args.iter().skip(1)))
        .filter(|(a, _)| *a == "--tape")
        .map(|(_, path)| path)
        .collect();
    if tapes.is_empty() {
        return Err("what is to be replayed? give --tape <file>, once for each".into());
    }
    let shipped = Terms::default();
    let terms = Terms {
        purse: number(args, "--purse", shipped.purse / MILLION)?.saturating_mul(MILLION),
        fee: number(args, "--fee", shipped.fee)?,
        margin: number(args, "--margin", shipped.margin)?,
        worst: args.iter().any(|a| a == "--worst"),
    };
    if !(MILLION..=LARGEST).contains(&terms.purse) {
        return Err("--purse is from 1 to 1000000000 dollars".into());
    }
    if terms.fee > MILLION || terms.margin > MILLION {
        return Err("--fee and --margin are at most 1000000 millionths".into());
    }
    let journal = flag(args, "--journal").map(empty).transpose()?;

    let mut replay = Replay::new(terms);
    let mut days = Vec::new();
    for path in tapes {
        read(path, |day| {
            days.push(replay.day(&day).map_err(|e| e.to_string())?);
            Ok(())
        })
        .map_err(|e| format!("{path}: {e}"))?;
    }
    if days.is_empty() {
        return Err("no day was given".into());
    }
    replay.book().check().map_err(|e| format!("{e:?}"))?;
    if let Some(mut journal) = journal {
        journal
            .append_all(replay.commands())
            .map_err(|e| format!("the journal: {e}"))?;
    }
    print(args, &replay, &days).map_err(|e| e.to_string())
}

/// A journal is written once, whole. One that holds anything is somebody's.
fn empty(path: &str) -> Result<Journal<FileStorage>, String> {
    let storage = FileStorage::open(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let (journal, found) = Journal::open(storage).map_err(|e| format!("{path}: {e}"))?;
    if found.commands.is_empty() && found.torn_bytes == 0 {
        Ok(journal)
    } else {
        Err(format!("{path}: holds a book already; name a new file"))
    }
}

/// What a week made of the account, in billionths of it, for every seven
/// days from the first.
fn weeks(days: &[Closed]) -> Days {
    let mut all: BTreeMap<u32, Vec<i64>> = BTreeMap::new();
    let first = days.first().map_or(0, |d| number_of(d.date));
    for d in days.iter().filter(|d| d.before > 0) {
        let made = i128::from(d.after) - i128::from(d.before);
        let made = made * 1_000_000_000 / i128::from(d.before);
        let made = i64::try_from(made).unwrap_or(i64::MAX);
        let week = (number_of(d.date) - first) / 7;
        all.entry(week).or_default().push(made);
    }
    let mut weeks = Days::default();
    for made in all.into_values() {
        weeks.add(made);
    }
    weeks
}

/// Days since the first of March of the year nought.
fn number_of(yyyymmdd: u32) -> u32 {
    let (y, m, d) = (yyyymmdd / 10_000, yyyymmdd / 100 % 100, yyyymmdd % 100);
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1
}

fn print(args: &[String], replay: &Replay, days: &[Closed]) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    let weeks = weeks(days);
    let ((n, up), (as_good, ways)) = (weeks.days(), weeks.luck());
    let ruined = days.iter().find(|d| d.ruined).map(|d| d.date);
    let (first, last) = (days[0].before, days[days.len() - 1].after);
    if args.iter().any(|a| a == "--json") {
        for d in days {
            let low = d.least.to_string();
            let line = json!({ "day": d.date, "before": d.before, "after": d.after, "least": low, "ruined": d.ruined });
            writeln!(out, "{line}")?;
        }
        return writeln!(
            out,
            "{}",
            json!({ "began": first, "ended": last, "fees": replay.fees().to_string(), "funding": replay.funding().to_string(),
                "traded": replay.traded().to_string(), "unpaid": replay.unpaid().to_string(), "weeks": n, "weeks_up": up, "as_good": as_good, "of_ways": ways, "ruined": ruined })
        );
    }
    let mut years: BTreeMap<u32, (u64, u64)> = BTreeMap::new();
    let (mut top, mut fall) = (0, 0);
    for d in days {
        years.entry(d.date / 10_000).or_insert((d.before, 0)).1 = d.after;
        top = top.max(d.before).max(d.after);
        fall = fall.max(part(top - d.after, top));
    }
    writeln!(
        out,
        "{:<8}{:>20}{:>20}{:>10}",
        "year", "began", "ended", "made"
    )?;
    for (year, (from, to)) in years {
        let made = i128::from(to) - i128::from(from);
        let made = made * 1_000 / i128::from(from.max(1));
        let (from, to) = (dollars(from.into()), dollars(to.into()));
        writeln!(out, "{year:<8}{from:>20}{to:>20}{:>9}%", tenths(made))?;
    }
    let fees = dollars(replay.fees().cast_signed());
    writeln!(out)?;
    writeln!(
        out,
        "fees and slippage {fees}, funding {}",
        dollars(replay.funding())
    )?;
    writeln!(out, "deepest fall, close to close, {}%", tenths(fall))?;
    if let Some(worst) = days
        .iter()
        .filter(|d| d.before > 0)
        .max_by_key(|d| part(lost(d), d.before))
    {
        let deep = tenths(part(lost(worst), worst.before));
        writeln!(out, "worst moment, all at once, -{deep}% on {}", worst.date)?;
    }
    let chance = (as_good * 10_000).div_ceil(ways);
    writeln!(
        out,
        "{up} of {n} weeks up; weeks as good come of luck {}.{:04} of the time",
        chance / 10_000,
        chance % 10_000
    )?;
    writeln!(out)?;
    match ruined {
        Some(day) => {
            writeln!(
                out,
                "ruined: on {day} the margin was not there, and the account was closed"
            )?;
            if replay.unpaid() > 0 {
                let unpaid = dollars(replay.unpaid().cast_signed());
                writeln!(out, "unpaid: {unpaid} more was lost than the account had")?;
            }
            Ok(())
        }
        None => writeln!(out, "survived: the margin was there every day"),
    }
}

/// What was gone at the worst moment of a day.
fn lost(d: &Closed) -> u64 {
    let gone = i128::from(d.before) - d.least;
    u64::try_from(gone.max(0)).unwrap_or(u64::MAX)
}

/// Thousandths of a whole.
fn part(some: u64, whole: u64) -> i128 {
    i128::from(some) * 1_000 / i128::from(whole.max(1))
}

fn tenths(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = n.unsigned_abs();
    format!("{sign}{}.{}", n / 10, n % 10)
}

/// Dollars and cents, from millionths of a dollar.
fn dollars(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = (n.unsigned_abs() + 5_000) / 10_000;
    format!("{sign}{}.{:02} USD", n / 100, n % 100)
}

/// A tape: what it is, and for each day its date, a line for every contract
/// that traded and, if anything is to change at the close, what is wanted.
///
/// ```text
/// laicai replay tape 1
/// day,20230101
/// p,<contract>,<high>,<low>,<close>,<funding>   billionths of a dollar; funding in billionths
/// w,<contract>,<part>                           millionths of the account, below zero is short
/// flat                                          nothing at all is wanted
/// ```
fn read(path: &str, mut each: impl FnMut(Day) -> Result<(), String>) -> Result<(), String> {
    let input: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin().lock())
    } else {
        Box::new(File::open(path).map_err(|e| e.to_string())?)
    };
    let mut lines = BufReader::with_capacity(1 << 20, input).lines();
    let first = lines.next().transpose().map_err(|e| e.to_string())?;
    if first.as_deref() != Some(FIRST) {
        return Err(format!("the first line has to be `{FIRST}`"));
    }
    let mut now: Option<Day> = None;
    for (at, line) in (2_usize..).zip(lines) {
        let line = line.map_err(|e| format!("line {at}: {e}"))?;
        if let Some(date) = line.strip_prefix("day,") {
            let date = (date.parse().ok().filter(|d| is_date(*d)))
                .ok_or_else(|| format!("line {at}: `{date}` is no day"))?;
            let day = Day {
                date,
                ..Day::default()
            };
            if let Some(done) = now.replace(day) {
                let date = done.date;
                each(done).map_err(|e| format!("day {date}: {e}"))?;
            }
        } else {
            (now.as_mut().and_then(|day| add(day, &line)))
                .ok_or_else(|| format!("line {at}: not something a tape has, or there twice"))?;
        }
    }
    if let Some(done) = now {
        let date = done.date;
        each(done).map_err(|e| format!("day {date}: {e}"))?;
    }
    Ok(())
}

fn is_date(d: u32) -> bool {
    let (y, m, day) = (d / 10_000, d / 100 % 100, d % 100);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1900..3000).contains(&y) && (1..=12).contains(&m) && (1..=last).contains(&day)
}

fn add(day: &mut Day, line: &str) -> Option<()> {
    let mut parts = line.split(',');
    let mut next = || parts.next();
    match next()? {
        "p" => {
            let contract = next()?.parse().ok()?;
            let mut price = || next()?.parse::<u64>().ok();
            let (high, low, close) = (price()?, price()?, price()?);
            let funding = next()?.parse().ok()?;
            let price = Price {
                high,
                low,
                close,
                funding,
            };
            if day.prices.insert(contract, price).is_some() {
                return None;
            }
        }
        "w" => {
            let (contract, want) = (next()?.parse().ok()?, next()?.parse().ok()?);
            let wants = day.wants.get_or_insert_default();
            if wants.insert(contract, want).is_some() {
                return None;
            }
        }
        "flat" if day.wants.is_none() => day.wants = Some(BTreeMap::new()),
        _ => return None,
    }
    next().is_none().then_some(())
}
