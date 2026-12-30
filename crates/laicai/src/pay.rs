//! `laicai pay`: a payment house, kept in a book.
//!
//! The house file says who is in it and what it deals in. Orders arrive one
//! to a line and each is answered on one line. Everything that happens is in
//! the journal before it is answered, and nothing else is kept: the next run
//! reads what waits, and what everybody has said, back out of the journal.
//! No clock is read. The time is one of the lines, so the same lines into
//! the same house write the same journal, byte for byte.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, ErrorKind, Write};
use std::path::Path;

use laicai_book::{FileStorage, Ledger};
use laicai_wire::fields::{day, json as read_json};
use laicai_wire::paying::clock::{SECOND, date_of, midnight};
use laicai_wire::paying::day::{Figures, Unplanned, figures, plan};
use laicai_wire::paying::desk::{Desk, dashed, done_before, fits};
use laicai_wire::paying::orders::{Ask, Charter, HOUSE, Line, public_key};
use laicai_wire::paying::{amount_text, asset_name, check_statement, statements};
use serde_json::{Map, Value, json};

use crate::{DEMO_NOTARY, DEMO_ORDERS, flag, notary_key, seed};

/// How much money `--plan` tries, in hundredths of the way from the least
/// that everything settles with to the most that is ever of use.
const LEVELS: [u8; 7] = [0, 10, 25, 50, 75, 90, 100];

fn charter(args: &[String]) -> Result<Charter, String> {
    let path = flag(args, "--house").ok_or("which house? give --house <file>")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Charter::parse(&text).map_err(|e| format!("{path}: {e}"))
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let charter = charter(args)?;
    if let Some(orders) = flag(args, "--plan") {
        return planned(&charter, orders);
    }
    let given = |name: &str| args.iter().any(|a| a == name);
    let on = flag(args, "--on")
        .map(|text| day(text).ok_or_else(|| format!("--on wants a yyyy-mm-dd date, got `{text}`")))
        .transpose()?;
    // Asked for before anything is done, so that a key that is not there
    // does not stop a run in the middle.
    let secret = flag(args, "--statements")
        .map(|path| seed(args, "LAICAI_NOTARY_SEED", DEMO_NOTARY).map(|secret| (path, secret)))
        .transpose()?;
    let start = flag(args, "--from")
        .map(|text| match text.parse::<usize>() {
            Ok(line) if line > 0 => Ok(line),
            _ => Err(format!("--from wants the number of a line, got `{text}`")),
        })
        .transpose()?;
    let journal = flag(args, "--journal").ok_or("which journal? give --journal <path>")?;
    let mut desk = open(&charter, journal)?;

    let mut out = BufWriter::new(io::stdout().lock());
    let mut say = |line: &Value| {
        writeln!(out, "{line}")
            .and_then(|()| out.flush())
            .map_err(|e| format!("writing answers: {e}"))
    };
    // With something to look at and no orders, there is nothing to wait for.
    let looks = given("--show") || given("--figures") || secret.is_some();
    let from_file = flag(args, "--orders");
    let orders: Option<Box<dyn io::Read>> = match from_file {
        Some(path) => Some(Box::new(
            File::open(path).map_err(|e| format!("{path}: {e}"))?,
        )),
        None if looks => None,
        None => Some(Box::new(io::stdin().lock())),
    };
    if let Some(orders) = orders {
        // Only a file can be looked at before it is done. What comes through
        // a pipe is gone once it is read.
        let file = from_file.filter(|path| Path::new(path).is_file());
        let read = |path: &str| File::open(path).map(BufReader::new);
        let before = match (file, start) {
            (_, Some(start)) => start - 1,
            (Some(path), None) => read(path)
                .map_err(|e| e.to_string())
                .and_then(|file| done_before(&charter, file, desk.book()))
                .map_err(|e| format!("{path}: {e}"))?,
            _ => 0,
        };
        if let Some(path) = file {
            read(path)
                .map_err(|e| e.to_string())
                .and_then(|file| desk.finish(&charter, file, before, &mut say))
                .map_err(|e| format!("{path}: {e}"))?;
        }
        let done = desk.orders(&charter, BufReader::new(orders), before, &mut say);
        let marked = desk.rest();
        done.and(marked.map_err(|e| e.to_string()))
            .map_err(|e| format!("{journal}: {e}"))?;
    }
    let (house, book) = (desk.house(), desk.book());
    if given("--figures") {
        let on = on.unwrap_or_else(|| date_of(book.clock() / SECOND));
        for (asset, figures) in figures(book, house, on) {
            let mut line = said(asset, &figures);
            line["day"] = json!(dashed(on));
            say(&line)?;
        }
    }
    if given("--show") {
        say(&desk.show(&charter))?;
    }
    if let Some((path, secret)) = secret {
        let all = statements(house, charter.cell, book, &secret)?;
        let mut text = String::new();
        for statement in &all {
            text.push_str(&statement.to_string());
            text.push('\n');
        }
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
        say(&json!({ "statements": all.len() }))?;
    }
    Ok(())
}

/// `laicai verify-balance`: a party's own check of its statement.
pub(crate) fn verify(args: &[String]) -> Result<(), String> {
    let path = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or("which statement? give the file it is in")?;
    let notary = notary_key(args)?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut out = io::stdout().lock();
    let mut found = 0;
    for (at, line) in (1..).zip(text.lines()) {
        if line.trim().is_empty() {
            continue;
        }
        let failed = |e: String| format!("{path}: line {at}: {e}");
        let statement = read_json(line).map_err(failed)?;
        let said = check_statement(&statement, &notary).map_err(failed)?;
        writeln!(out, "{said}").map_err(|e| format!("writing answers: {e}"))?;
        found += 1;
    }
    if found == 0 {
        return Err(format!("{path}: there is no statement in it"));
    }
    Ok(())
}

/// Opens the journal at `path` as this house's.
fn open(charter: &Charter, path: &str) -> Result<Desk<FileStorage>, String> {
    let failed = |e: String| format!("{path}: {e}");
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(failed(e.to_string())),
    };
    fits(charter, bytes).map_err(failed)?;
    let storage = FileStorage::open(Path::new(path)).map_err(|e| failed(e.to_string()))?;
    let mut beside = |note: String| eprintln!("laicai: {path}: {note}");
    Desk::open(charter, storage, &mut beside).map_err(failed)
}

/// The number a signer goes by: a party's own, or `house`.
fn by(args: &[String]) -> Result<u32, String> {
    let by = flag(args, "--by").ok_or("who signs? give --by <party's number>, or --by house")?;
    let party = by.parse().ok().filter(|party| *party != HOUSE);
    let by = if by == "house" { Some(HOUSE) } else { party };
    by.ok_or_else(|| "--by wants a party's number, or `house`".into())
}

/// A signer's secret. In a demo everybody has one that everybody knows.
fn order_seed(args: &[String], by: u32) -> Result<[u8; 32], String> {
    let mut demo = DEMO_ORDERS;
    demo[..4].copy_from_slice(&by.to_le_bytes());
    seed(args, "LAICAI_ORDER_SEED", demo)
}

/// `laicai order-key`: the public half of the key that signs orders.
pub(crate) fn order_key(args: &[String]) -> Result<(), String> {
    let demo = args.iter().any(|a| a == "--demo-keys");
    let by = if demo { by(args)? } else { HOUSE };
    println!("{}", public_key(&order_seed(args, by)?));
    Ok(())
}

/// `laicai sign-orders`: orders in, one to a line, and the same signed out.
pub(crate) fn sign(args: &[String]) -> Result<(), String> {
    let charter = charter(args)?;
    let by = by(args)?;
    let number = flag(args, "--number").ok_or(
        "which number does the first have? give --number <n>, above all that were given before; \
         `laicai pay --show` has the last one that was heard",
    )?;
    let number: u64 = number
        .parse()
        .map_err(|_| format!("--number wants a number, got `{number}`"))?;
    let secret = order_seed(args, by)?;
    let (path, orders): (_, Box<dyn io::Read>) = match flag(args, "--orders") {
        Some(path) => {
            let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
            (path, Box::new(file))
        }
        None => ("orders", Box::new(io::stdin().lock())),
    };
    // All or nothing: half a file signed is a file somebody sends twice.
    let mut signed = String::new();
    let mut next = Some(number);
    for (at, line) in (1..).zip(BufReader::new(orders).lines()) {
        let failed = |e: String| format!("{path}: line {at}: {e}");
        let line = line.map_err(|e| failed(e.to_string()))?;
        if line.trim().is_empty() {
            continue;
        }
        let number = next.ok_or_else(|| failed("there is no higher number".into()))?;
        let line = charter.sign(by, number, &line, &secret).map_err(failed)?;
        signed.push_str(&line);
        signed.push('\n');
        next = number.checked_add(1);
    }
    let mut out = io::stdout().lock();
    out.write_all(signed.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| format!("writing orders: {e}"))
}

fn said(asset: Ledger, of: &Figures) -> Value {
    let text = |amount| amount_text(asset, amount);
    let hours = of.by_hour.iter();
    let hours: Map<String, Value> = hours
        .map(|(hour, value)| (format!("{hour:02}"), json!(text(*value))))
        .collect();
    json!({
        "asset": asset_name(asset),
        "settled": of.settled,
        "value": text(of.value),
        "at_once": of.at_once,
        "moved": text(of.moved),
        "money": {
            "least": text(of.money.least),
            "used": text(of.used),
            "most": text(of.money.most),
        },
        "waited_seconds": { "average": of.waited, "longest": of.longest },
        "settled_by_hour": hours,
        "waiting": of.waiting,
        "waiting_value": text(of.waiting_value),
    })
}

/// Runs a file of orders through a house in memory, with less money and with
/// more, and says how each goes.
fn planned(charter: &Charter, path: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut second = midnight(charter.opened).unwrap_or(0);
    let mut payments = Vec::new();
    let mut lines = Vec::new();
    let mut passed_over = 0;
    for (at, line) in (1..).zip(text.lines()) {
        if line.trim().is_empty() {
            continue;
        }
        let failed = |e: String| format!("{path}: line {at}: {e}");
        let ask = match charter.read(line).map_err(failed)? {
            Line::Order(ask, _) => ask,
            Line::Refused(why) => return Err(failed(why)),
        };
        match ask {
            Ask::Time(told) if told < second => {
                return Err(failed("the time does not go back".into()));
            }
            Ask::Time(told) => second = told,
            Ask::Pay(order) => {
                payments.push((second, order));
                lines.push(at);
            }
            // How much is brought is what the plan is to find out, and it is
            // of the payments alone.
            _ => passed_over += 1,
        }
    }
    if passed_over > 0 {
        eprintln!("laicai: {path}: passed over {passed_over} lines that are no payment");
    }
    let at_line = |at: usize, why: &dyn std::fmt::Display| {
        let line = lines.get(at).copied().unwrap_or(0);
        format!("{path}: line {line}: {why}")
    };
    let levels = plan(&payments, &charter.assets, &LEVELS).map_err(|e| match e {
        Unplanned::Refused(at, why) => at_line(at, &why),
        Unplanned::Half(at) => at_line(at, &"the other half of this trade is not in the file"),
        Unplanned::Day(at) => at_line(at, &"a plan is of one day, and this is due on another"),
        Unplanned::Failed(e) => e.to_string(),
    })?;
    let mut out = io::stdout().lock();
    for level in levels {
        for (asset, figures) in &level.figures {
            let mut line = said(*asset, figures);
            let brought = level.brought.get(asset).copied().unwrap_or(0);
            line["percent"] = json!(level.percent);
            line["brought"] = json!(amount_text(*asset, brought));
            writeln!(out, "{line}").map_err(|e| format!("writing answers: {e}"))?;
        }
    }
    Ok(())
}
