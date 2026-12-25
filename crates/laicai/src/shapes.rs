//! `laicai shapes`: which shapes each payment of a file completes among
//! the payments before it.
//!
//! A bank that keeps both ends of its payments sees more of a loop than
//! any one client's statement does. Its file is read a line at a time and
//! each payment is answered before the next is read, so no answer knows
//! anything that came later. Payments that complete something are printed,
//! one JSON object to a line, with the lines of the payments that make the
//! shape. `--figures` prints a row of whole numbers for every payment
//! instead, for whoever trains a model on them.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read as _, Write};
use std::time::Instant;

use laicai_wire::payments::{COLUMNS, LONGEST, Names, Payment, Rules, Seen, Shape, Shapes};
use serde_json::{Map, Value, json};

use crate::{flag, number};

/// The columns `--figures` prints after the line: loops by their number of
/// payments; spreads, the accounts the widest goes through and those of all
/// of them; payers of the gathering; how long ago the payer last paid this
/// payee; then those of [`SIDE`] for each of [`SIDES`]; and whether nothing
/// was cut short.
const FIGURES: &str = "line,loops_2,loops_3,loops_4,loops_5,loops_6,loops_7,loops_8,\
spreads,spread_widest,spread_through,gathered,last_paid_ago";

/// What was paid and received before, by either.
const SIDES: [&str; 4] = [
    "payer_paid",
    "payer_received",
    "payee_paid",
    "payee_received",
];

/// In how many payments and with how many parties; how much together and at
/// most, in this payment's currency; and how long ago first and last, or
/// nothing if never.
const SIDE: [&str; 6] = [
    "",
    "_parties",
    "_total",
    "_largest",
    "_first_ago",
    "_last_ago",
];

/// The most bytes a line has.
const LONGEST_LINE: u64 = 1 << 12;

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let size = |name, default| {
        number(args, name, default)
            .and_then(|n| usize::try_from(n).map_err(|_| format!("{name} is too large")))
    };
    let within = number(args, "--within", 86_400)?;
    let rules = Rules {
        within,
        spread_within: number(args, "--spread-within", within)?,
        longest_loop: size("--longest-loop", 6)?,
        steps: size("--steps", 20_000)?,
    };
    if !(2..=LONGEST).contains(&rules.longest_loop) {
        return Err(format!("--longest-loop is from 2 to {LONGEST}"));
    }
    if rules.spread_within > rules.within {
        return Err("--spread-within is no more than --within".into());
    }
    let mut input: Box<dyn BufRead> = match flag(args, "--payments") {
        Some(path) => Box::new(BufReader::new(
            File::open(path).map_err(|e| format!("{path}: {e}"))?,
        )),
        None => Box::new(io::stdin().lock()),
    };
    let mut lines = (1..).map_while(|at| line(&mut input, at).transpose());
    let first = lines.next().transpose()?.map(|(_, line)| line);
    let first = first.unwrap_or_default();
    if first.trim_start_matches('\u{feff}').trim_end() != COLUMNS {
        return Err(format!("the first line has to be `{COLUMNS}`"));
    }
    let mut names = Names::default();
    let payments = lines
        .filter(|line| line.as_ref().map_or(true, |(_, l)| !l.trim().is_empty()))
        .map(|line| {
            let (at, line) = line?;
            let payment = names.read(&line);
            payment
                .map(|payment| (at, payment))
                .map_err(|e| format!("line {at}: {e}"))
        });
    let shapes = Shapes::new(rules);
    match flag(args, "--timed") {
        Some(_) => timed(shapes, payments, size("--timed", 0)?),
        None if args.iter().any(|a| a == "--figures") => figures(shapes, payments),
        None => print(shapes, payments),
    }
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
        return Err(format!("line {at}: too long for a payment"));
    }
    let line = String::from_utf8(line).map_err(|_| format!("line {at}: not UTF-8"))?;
    Ok(Some((at, line)))
}

type Read = Result<(usize, Payment), String>;

fn answer(shapes: &mut Shapes, at: usize, payment: Payment) -> Result<Seen, String> {
    shapes.pay(payment).map_err(|late| {
        format!(
            "line {at}: its time is before {}, the last line's",
            late.latest
        )
    })
}

/// Prints what each payment completes, and nothing for one that completes
/// nothing and was looked at in full.
fn print(mut shapes: Shapes, payments: impl Iterator<Item = Read>) -> Result<(), String> {
    let mut out = BufWriter::new(io::stdout().lock());
    let longest = shapes.rules().longest_loop;
    // The file's line of each payment, by its number.
    let mut lines = Vec::new();
    for payment in payments {
        let (at, payment) = payment?;
        let seen = answer(&mut shapes, at, payment)?;
        lines.push(at);
        let whole = whole(&seen, longest);
        if seen.shapes.is_empty() && whole {
            continue;
        }
        let line = |n: &u64| usize::try_from(*n).ok().and_then(|n| lines.get(n)).copied();
        let shown: Vec<Value> = seen
            .shapes
            .iter()
            .map(|shape| match shape {
                Shape::Loop(numbers) => json!({
                    "shape": "loop", "lines": numbers.iter().map(line).collect::<Vec<_>>(),
                }),
                Shape::Spread { legs, .. } => json!({
                    "shape": "spread", "through": legs.len(),
                    "lines": legs.iter()
                        .flat_map(|(first, second)| [Some(first), second.as_ref()])
                        .flatten().map(line).collect::<Vec<_>>(),
                }),
                Shape::Gathering(numbers) => json!({
                    "shape": "gathering", "payers": seen.gathered,
                    "lines": numbers.iter().rev().map(line).collect::<Vec<_>>(),
                }),
            })
            .collect();
        let loops: Map<String, Value> = (2..=longest)
            .filter(|n| seen.loops[*n] > 0)
            .map(|n| (n.to_string(), json!(seen.loops[n])))
            .collect();
        let row = json!({
            "line": at, "loops": loops, "spreads": seen.spreads.len(), "shapes": shown,
            "whole": whole,
        });
        writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"))?;
    }
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

/// Whether nothing was cut short by the bound on work.
fn whole(seen: &Seen, longest: usize) -> bool {
    seen.loops_to == longest && seen.spreads_whole && seen.gathered_whole && seen.traffic_whole
}

fn figures(mut shapes: Shapes, payments: impl Iterator<Item = Read>) -> Result<(), String> {
    let mut out = BufWriter::new(io::stdout().lock());
    let failed = |e: io::Error| format!("writing figures: {e}");
    let longest = shapes.rules().longest_loop;
    write!(out, "{FIGURES}").map_err(failed)?;
    for (side, figure) in SIDES
        .iter()
        .flat_map(|side| SIDE.map(|figure| (side, figure)))
    {
        write!(out, ",{side}{figure}").map_err(failed)?;
    }
    writeln!(out, ",whole").map_err(failed)?;
    for payment in payments {
        let (at, payment) = payment?;
        let seen = answer(&mut shapes, at, payment)?;
        write!(out, "{at}").map_err(failed)?;
        for count in &seen.loops[2..] {
            write!(out, ",{count}").map_err(failed)?;
        }
        let spread = [
            seen.spreads.len(),
            seen.spreads.last().copied().unwrap_or(0),
            seen.spreads.iter().sum(),
            seen.gathered,
        ];
        for figure in spread {
            write!(out, ",{figure}").map_err(failed)?;
        }
        let ago = |time: Option<u64>| time.map(|time| (payment.time - time).to_string());
        write!(out, ",{}", ago(seen.last_paid).unwrap_or_default()).map_err(failed)?;
        for t in [seen.payer.0, seen.payer.1, seen.payee.0, seen.payee.1] {
            let (first, last) = (ago(t.times.map(|t| t.0)), ago(t.times.map(|t| t.1)));
            let (first, last) = (first.unwrap_or_default(), last.unwrap_or_default());
            let (payments, parties, total, largest) = (t.payments, t.parties, t.total, t.largest);
            write!(
                out,
                ",{payments},{parties},{total},{largest},{first},{last}"
            )
            .map_err(failed)?;
        }
        writeln!(out, ",{}", u8::from(whole(&seen, longest))).map_err(failed)?;
    }
    out.flush().map_err(failed)
}

/// Prints how many nanoseconds each of the last `n` payments took to
/// answer, and 1 if the answer was whole or 0 if it was cut short, one
/// payment to a line. Reading the file is not in it.
fn timed(mut shapes: Shapes, payments: impl Iterator<Item = Read>, n: usize) -> Result<(), String> {
    let payments = payments.collect::<Result<Vec<_>, _>>()?;
    let begin = payments.len().saturating_sub(n);
    let mut took = Vec::with_capacity(n.min(payments.len()));
    for (i, (at, payment)) in payments.into_iter().enumerate() {
        let start = Instant::now();
        let seen = answer(&mut shapes, at, payment)?;
        let nanos = start.elapsed().as_nanos();
        let whole = whole(&seen, shapes.rules().longest_loop);
        std::hint::black_box(&seen);
        if i >= begin {
            took.push((nanos, u8::from(whole)));
        }
    }
    let mut out = BufWriter::new(io::stdout().lock());
    for (nanos, whole) in took {
        writeln!(out, "{nanos} {whole}").map_err(|e| format!("writing times: {e}"))?;
    }
    out.flush().map_err(|e| format!("writing times: {e}"))
}
