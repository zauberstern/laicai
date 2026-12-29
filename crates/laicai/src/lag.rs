//! `laicai lag`: whether a slow market can be caught, asked of recorded
//! days.
//!
//! Each tape is a day of two feeds as one machine heard them. For every
//! move of the faster market an order is sent into the slower one, matched
//! as many milliseconds later as it is said to take, and kept in a book of
//! its own. Nothing is sent anywhere: this reads files.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};

use laicai_market::lag::{Days, Heard, Outcome, Quote, Rules, Sent, Tape, run as send};
use serde_json::json;

use crate::{flag, number};

/// The first line of a tape, which says what it is.
const FIRST: &str = "laicai lag tape 1";
/// How long a quote has to answer a move, to count as an answer.
const ANSWER_WITHIN: u64 = 2_000;
/// The control: the same trades, a minute after there was a reason.
const LATER: u64 = 60_000;

/// A number of days' orders, all matched after the same time.
#[derive(Default)]
struct Row {
    middle: Days,
    end: Days,
    sent: u64,
    bought: u64,
    back: u64,
    made: i128,
}

impl Row {
    fn add(&mut self, day: &Outcome) {
        let of = |f: fn(&Sent) -> Option<i64>| day.sent.iter().filter_map(f);
        self.middle.add(of(|s| s.middle));
        self.end.add(of(|s| s.end));
        self.sent += count(day.sent.len());
        self.bought += count(day.sent.iter().filter(|s| s.got.is_some()).count());
        self.back += count(day.sent.iter().filter(|s| s.back).count());
        self.made += day.made;
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let tapes = every(args, "--tape");
    if tapes.is_empty() {
        return Err("which day? give --tape <file>, once for each".into());
    }
    let shipped = Rules::default();
    let rules = Rules {
        move_bp: number(args, "--move", shipped.move_bp)?,
        round: number(args, "--round", shipped.round / 1_000)?.saturating_mul(1_000),
        most: number(args, "--most", shipped.most / 100)?.saturating_mul(100),
        fee: number(args, "--taker-fee", shipped.fee)?,
        reverts: number(args, "--reverts", shipped.reverts)?,
        ..shipped
    };
    if !(1..=86_400_000).contains(&rules.round) {
        return Err("--round is from 1 to 86400 seconds".into());
    }
    if !(100..=100_000_000).contains(&rules.most) {
        return Err("--most is from 1 to 1000000 shares".into());
    }
    if rules.fee > 1_000_000 || rules.reverts > 1_000_000 || !(1..=10_000).contains(&rules.move_bp)
    {
        return Err("--taker-fee and --reverts are at most 1000000, --move from 1 to 10000".into());
    }
    let after: Vec<u64> = flag(args, "--after")
        .unwrap_or("0,60,110,160,260,347")
        .split(',')
        .map(|ms| {
            (ms.parse().ok().filter(|ms| *ms < rules.round))
                .ok_or_else(|| format!("--after wants milliseconds within a round, got `{ms}`"))
        })
        .collect::<Result<_, _>>()?;

    let mut answers = Vec::new();
    let mut rows: Vec<[Row; 2]> = after.iter().map(|_| Default::default()).collect();
    let mut owed = vec![[0_u64; 2]; after.len()];
    let mut days = std::collections::BTreeSet::new();
    for path in &tapes {
        let (day, tape) = read(path).map_err(|e| format!("{path}: {e}"))?;
        // Luck is counted in days, so a day counts once.
        if !days.insert(day) {
            return Err(format!("{path}: day {day} was already given"));
        }
        answers.extend(tape.answers(&rules, ANSWER_WITHIN));
        for ((row, owed), after) in rows.iter_mut().zip(&mut owed).zip(&after) {
            for ((row, owed), shift) in row.iter_mut().zip(owed).zip([0, LATER]) {
                let out = send(&tape, &rules, *after, shift, day, owed);
                row.add(&out.map_err(|e| format!("{path}: {e}"))?);
            }
        }
    }
    print(args, &after, &rows, answers).map_err(|e| e.to_string())
}

fn print(
    args: &[String],
    after: &[u64],
    rows: &[[Row; 2]],
    answers: Vec<Option<u64>>,
) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    let moves = answers.len();
    let mut answered: Vec<u64> = answers.into_iter().flatten().collect();
    answered.sort_unstable();
    let at = |part: usize| answered.get(answered.len() * part / 4).copied();
    if args.iter().any(|a| a == "--json") {
        let quarters = [at(1), at(2), at(3)];
        let answered = answered.len();
        writeln!(
            out,
            "{}",
            json!({ "moves": moves, "answered": answered, "quarters_ms": quarters })
        )?;
        for (row, after) in rows.iter().zip(after) {
            for (row, control) in row.iter().zip([false, true]) {
                let days = |d: &Days| {
                    let ((sum, of), (days, up), (as_good, ways)) = (d.total(), d.days(), d.luck());
                    json!({ "hundred_millionths": sum.to_string(), "orders": of, "days": days, "days_up": up, "as_good": as_good, "of_ways": ways })
                };
                writeln!(
                    out,
                    "{}",
                    json!({
                        "after_ms": after, "control": control, "sent": row.sent, "bought": row.bought, "came_back": row.back,
                        "middle": days(&row.middle), "end": days(&row.end), "made_hundred_thousandths": row.made.to_string(),
                    })
                )?;
            }
        }
        return Ok(());
    }
    writeln!(
        out,
        "{moves} moves of the faster market, {} answered within {ANSWER_WITHIN} ms",
        answered.len()
    )?;
    if let (Some(a), Some(b), Some(c)) = (at(1), at(2), at(3)) {
        writeln!(
            out,
            "half of the answers came within {b} ms, a quarter within {a} and three within {c}"
        )?;
    }
    writeln!(out, "\ncents a share for each order sent, after the fee\n")?;
    writeln!(
        out,
        "matched after    sent  bought   by the middle    luck    to the end    luck   days up       in the book"
    )?;
    for (row, after) in rows.iter().zip(after) {
        for (row, control) in row.iter().zip([false, true]) {
            let name = if control {
                "a minute late".into()
            } else {
                format!("{after} ms")
            };
            let (middle, end) = (&row.middle, &row.end);
            writeln!(
                out,
                "{name:>13} {:>7} {:>7} {:>15} {:>7} {:>13} {:>7} {:>9} {:>17}",
                row.sent,
                row.bought,
                cents(middle.total()),
                share(middle.luck()),
                cents(end.total()),
                share(end.luck()),
                format!("{} of {}", middle.days().1, middle.days().0),
                dollars(row.made),
            )?;
        }
    }
    // Each delay asked about is another chance to be lucky, and is charged
    // for: the bar is a hundredth, shared among them.
    let chances = count(rows.len());
    let caught = |[real, control]: &[Row; 2]| {
        let sure = |d: &Days, of| {
            let (as_good, ways) = d.luck();
            d.total().0 > 0 && as_good * of < ways
        };
        let gained = sure(&real.middle, 100 * chances) && sure(&real.end, 20) && real.made > 0;
        gained && !sure(&control.middle, 20) && !sure(&control.end, 20)
    };
    let held: Vec<String> = (rows.iter().zip(after))
        .filter(|(row, _)| caught(row))
        .map(|(_, after)| format!("{after} ms"))
        .collect();
    writeln!(out)?;
    if held.is_empty() {
        writeln!(
            out,
            "not caught: at none of these is a gain shown that luck does not explain"
        )
    } else {
        writeln!(
            out,
            "caught on these days, if matched after {}",
            held.join(", ")
        )
    }
}

/// Hundredths of a cent, from a sum of hundred-millionths of a dollar.
fn cents((sum, of): (i128, u64)) -> String {
    if of == 0 {
        return "-".into();
    }
    let of = i128::from(of) * 10_000;
    let half = if sum < 0 { -of / 2 } else { of / 2 };
    signed((sum + half) / of)
}

/// Dollars and cents, from hundred-thousandths of a dollar.
fn dollars(made: i128) -> String {
    let half = if made < 0 { -500 } else { 500 };
    signed((made + half) / 1_000) + " USD"
}

fn signed(hundredths: i128) -> String {
    let sign = if hundredths < 0 { "-" } else { "" };
    let n = hundredths.unsigned_abs();
    format!("{sign}{}.{:02}", n / 100, n % 100)
}

/// So many of so many, as a decimal of four places, never shown as nothing.
fn share((some, of): (u64, u64)) -> String {
    let n = (some * 10_000).div_ceil(of.max(1));
    format!("{}.{:04}", n / 10_000, n % 10_000)
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn every<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
    let after = args.iter().zip(args.iter().skip(1));
    after
        .filter(|(a, _)| *a == name)
        .map(|(_, value)| value.as_str())
        .collect()
}

/// A tape: what it is, its date, and a line for each thing heard.
///
/// ```text
/// laicai lag tape 1
/// day,20261222
/// b,<arrived>,<bid>,<ask>                       the faster market
/// q,<arrived>,<was>,<bid>,<ask>,<bids>,<asks>   the slower one
/// e,<round>,<0 or 1>                            how a round ended
/// ```
fn read(path: &str) -> Result<(u32, Tape), String> {
    let input: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin().lock())
    } else {
        Box::new(File::open(path).map_err(|e| e.to_string())?)
    };
    let mut input = BufReader::with_capacity(1 << 20, input);
    let mut line = Vec::new();
    let mut at = 0_usize;
    let mut next = |line: &mut Vec<u8>, at: &mut usize| -> Result<bool, String> {
        line.clear();
        *at += 1;
        let read = (&mut input).take(200).read_until(b'\n', line);
        let n = read.map_err(|e| format!("line {at}: {e}"))?;
        if n > 0 && line.pop_if(|b| *b == b'\n').is_none() {
            return Err(format!("line {at}: cut short, or too long"));
        }
        Ok(n > 0)
    };
    if !next(&mut line, &mut at)? || line != FIRST.as_bytes() {
        return Err(format!("the first line has to be `{FIRST}`"));
    }
    next(&mut line, &mut at)?;
    let day = (line.strip_prefix(b"day,").and_then(numbers))
        .and_then(|[day]: [u64; 1]| u32::try_from(day).ok())
        .ok_or("line 2 has to be the day: `day,20261222`")?;
    let mut events = Vec::new();
    while next(&mut line, &mut at)? {
        let event = event(&line).ok_or_else(|| format!("line {at}: not something a tape has"))?;
        events.push(event);
    }
    Tape::new(events)
        .map(|tape| (day, tape))
        .map_err(|e| e.to_string())
}

fn event(line: &[u8]) -> Option<Heard> {
    let (kind, rest) = (line.first()?, line.get(2..)?);
    if line.get(1) != Some(&b',') {
        return None;
    }
    Some(match kind {
        b'b' => {
            let [at, bid, ask] = numbers(rest)?;
            Heard::Lead { at, bid, ask }
        }
        b'q' => {
            let [at, was, bid, ask, bids, asks] = numbers(rest)?;
            let (bid, ask) = (u16::try_from(bid).ok()?, u16::try_from(ask).ok()?);
            Heard::Quote {
                at,
                quote: Quote {
                    was,
                    bid,
                    ask,
                    bids,
                    asks,
                },
            }
        }
        b'e' => {
            let [round, up] = numbers(rest)?;
            Heard::End {
                round,
                up: [false, true].get(usize::try_from(up).ok()?).copied()?,
            }
        }
        _ => return None,
    })
}

/// Exactly `N` whole numbers with commas between, of at most 18 digits.
fn numbers<const N: usize>(text: &[u8]) -> Option<[u64; N]> {
    let mut all = [0; N];
    let mut parts = text.split(|b| *b == b',');
    for n in &mut all {
        let part = parts.next().filter(|p| (1..=18).contains(&p.len()))?;
        for b in part {
            let digit = b.checked_sub(b'0').filter(|d| *d < 10)?;
            *n = *n * 10 + u64::from(digit);
        }
    }
    parts.next().is_none().then_some(all)
}
