//! `laicai pay`: a payment house, kept in a book.
//!
//! The house file says who is in it and what it deals in. Orders arrive one
//! to a line and each is answered on one line. Everything that happens is in
//! the journal before it is answered, and nothing else is kept: the next run
//! reads what waits, and what everybody has said, back out of the journal.
//! No clock is read. The time is one of the lines, so the same lines into
//! the same house write the same journal, byte for byte.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, ErrorKind, Write};
use std::path::Path;

use laicai_book::{Book, DurableBook, FileStorage, Journal, Ledger, MemStorage, Reply};
use laicai_core::{CellId, Digest, Domain};
use laicai_wire::paying::clock::{SECOND, date_of, midnight, written};
use laicai_wire::paying::day::{Figures, Unplanned, figures, plan};
use laicai_wire::paying::house::{
    Effects, Failed, House, Mark, Name, Needs, Order, Place, Refusal, Standing, Sum, Waiting,
};
use laicai_wire::paying::{amount, amount_text, asset, asset_name, check_statement, statements};
use serde_json::{Map, Value, json};

use crate::market::{Fields, Read, json as read_json};
use crate::past::day;
use crate::{DEMO_NOTARY, flag, notary_key, seed};

/// What a payment's priority is if its order does not say.
const USUAL: u64 = 5;

/// How much money `--plan` tries, in hundredths of the way from the least
/// that everything settles with to the most that is ever of use.
const LEVELS: [u8; 7] = [0, 10, 25, 50, 75, 90, 100];

/// A house file, read.
struct Charter {
    cell: CellId,
    opened: u32,
    assets: BTreeSet<Ledger>,
    names: BTreeMap<u32, String>,
}

/// A house that is open.
struct Desk {
    house: House,
    books: DurableBook<FileStorage>,
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let path = flag(args, "--house").ok_or("which house? give --house <file>")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let charter = Charter::parse(&text).map_err(|e| format!("{path}: {e}"))?;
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
        let before = match (from_file, start) {
            (_, Some(start)) => start - 1,
            (Some(path), None) if Path::new(path).is_file() => {
                done_before(path, desk.books.book())?
            }
            _ => 0,
        };
        let mut owed = None;
        let done = desk.orders(&charter, orders, before, &mut owed, &mut say);
        // Whatever ended it, the last answer was given.
        let marked = desk.house.mark(&mut desk.books, owed.as_slice());
        done.and(marked.map_err(|e| e.to_string()))
            .map_err(|e| format!("{journal}: {e}"))?;
    }
    let (house, book) = (&desk.house, desk.books.book());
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

/// The orders up to and with this one, as one digest.
fn after(before: Digest, line: &str) -> Digest {
    Domain::Orders.hash_parts(&[&before.0, line.trim().as_bytes()])
}

/// As much of a digest as the book has room for.
fn short(orders: Digest) -> u128 {
    let bytes = orders.0.first_chunk().copied().unwrap_or_default();
    u128::from_le_bytes(bytes)
}

/// What the marks in a book say of one order.
#[derive(Clone, Copy, Default)]
struct Known {
    /// It is certain what became of it when it was last begun.
    done: bool,
    /// It may do more if it is given again.
    more: bool,
}

/// What the marks in a book say of each order, and the last of them.
fn known(book: &Book) -> (BTreeMap<u128, Known>, Option<(u128, Mark)>) {
    let mut all: BTreeMap<u128, Known> = BTreeMap::new();
    let mut last: Option<(u128, Mark)> = None;
    let mut add = |(order, mark): (u128, Mark)| {
        let known = all.entry(order).or_default();
        known.done = mark.done;
        known.more |= !mark.once;
    };
    for next in House::marks(book) {
        // What was begun and then done is what it was when it was done.
        if let Some(before) = last.filter(|(order, mark)| mark.done || *order != next.0) {
            add(before);
        }
        last = Some(next);
    }
    if let Some(last) = last {
        add(last);
    }
    (all, last)
}

/// Up to which line the file at `path` is done, by the marks in the book: it
/// has the same lines, from the first, up to that one. Where that cannot be
/// known and matters, it is an error that says what to say.
fn done_before(path: &str, book: &Book) -> Result<usize, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let (marks, last) = known(book);
    // The last line with a mark, whether one up to there may do more, and
    // the last in which a run broke off.
    let (mut done, mut twice, mut broke) = (0, false, None);
    // Where the last run stopped, if it was in these lines, and whether one
    // after that was done earlier and may do more.
    let mut here: Option<(usize, bool)> = None;
    let mut so_far = Digest::ZERO;
    for (at, line) in (1..).zip(BufReader::new(file).lines()) {
        let line = line.map_err(|e| format!("{path}: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        so_far = after(so_far, &line);
        let order = short(so_far);
        let Some(mark) = marks.get(&order) else {
            continue;
        };
        (done, twice) = (at, twice || mark.more);
        broke = if mark.done { broke } else { Some(at) };
        if let Some((_, after)) = &mut here {
            *after |= mark.more;
        } else if let Some((_, mark)) = last.filter(|(last, _)| *last == order) {
            // If it was only begun it is given again: nothing came between.
            here = Some((if mark.done { at } else { at - 1 }, false));
        }
    }
    match here {
        Some((line, false)) => return Ok(line),
        None if !twice => return Ok(0),
        _ => {}
    }
    // It broke off when it was done over, or another file that begins the
    // same came after it, or something else did.
    let since = "and other orders came since";
    let ways = if let Some(at) = broke {
        let next = at + 1;
        format!(
            "a run broke off at line {at}, {since}. See with --show whether that line was done. \
             Say --from {next} if it was and --from {at} if not"
        )
    } else {
        let next = done + 1;
        format!(
            "lines 1 to {done} were done before, {since}. Say --from {next} to go on behind them"
        )
    };
    let stopped = here.map_or_else(String::new, |(line, _)| {
        format!(", --from {} to go on where the last run stopped", line + 1)
    });
    Err(format!(
        "{path}: {ways}{stopped}, or --from 1 to do all of them again"
    ))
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

/// Opens the journal as this house's: a new one gets its accounts, one that
/// has them is read back, and what a crash kept from happening happens.
fn open(charter: &Charter, journal: &str) -> Result<Desk, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{journal}: {e}");
    // Looked at on a copy first: opening the file cuts a torn tail off, and
    // a journal that is not this house's should be left as it is.
    let bytes = match std::fs::read(Path::new(journal)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(failed(&e)),
    };
    let new = charter.house();
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| failed(&e))?;
    let mut trial = Book::new();
    for command in &found.commands {
        trial.execute(command);
    }
    let begun = trial.accounts().next().is_some();
    if trial.accounts().any(|a| !new.has(a)) || (!begun && !found.commands.is_empty()) {
        return Err(failed(
            &"this journal is not this house's. A house's cell is fixed once its journal exists, \
              and nobody and nothing in it can be left out of its file any more",
        ));
    }
    let unsound = |e| failed(&format!("does not hold a sound house: {e}"));
    new.rebuild(&trial).map_err(unsound)?;

    let storage = FileStorage::open(Path::new(journal)).map_err(|e| failed(&e))?;
    let (mut books, torn) = DurableBook::open(storage).map_err(|e| failed(&e))?;
    if torn > 0 {
        eprintln!(
            "laicai: {journal}: dropped {torn} bytes that a crash left half written; what they \
             were of is not done, or not known to be. Give the same orders again"
        );
    }
    for command in new.open(books.book()) {
        let reply = books.submit(&command).map_err(|e| failed(&e))?;
        if reply != Reply::default() {
            return Err(failed(&format!("the house could not be opened: {reply:?}")));
        }
    }
    let mut house = new.rebuild(books.book()).map_err(unsound)?;
    let opened = midnight(charter.opened).unwrap_or(0);
    if books.book().clock() / SECOND < opened {
        let told = house.time(&mut books, opened).map_err(|e| failed(&e))?;
        told.map_err(|e| failed(&e))?;
    }
    let resumed = house.resume(&mut books).map_err(|e| failed(&e))?;
    if !resumed.settled.is_empty() {
        let settled = resumed.settled.len();
        eprintln!("laicai: {journal}: settled {settled} payments the last run did not get to");
    }
    house.check(books.book()).map_err(unsound)?;
    Ok(Desk { house, books })
}

/// One line of orders.
enum Ask {
    Time(u64),
    Bring(Name, Sum),
    Take(Name, Sum),
    Pay(Order),
    Cancel(Name),
    Change(Name, u8),
    Keep(u32, Sum),
    Limit(u32, Ledger, Option<u32>, Option<u64>),
    Suspend(u32),
    Readmit(u32),
    Needs,
    Close,
}

impl Ask {
    /// Whether it is known again by its key when it is given again.
    const fn has_key(&self) -> bool {
        matches!(self, Ask::Bring(..) | Ask::Take(..) | Ask::Pay(_))
    }
}

impl Desk {
    /// Does all orders behind line `before`. Each is marked as begun before
    /// it is done, so that one that may have been done is known, and as done
    /// when somebody has the answer, or that would be lost. The second mark
    /// goes with the next order's first, which saves a flush; until then it
    /// is in `owed`.
    fn orders(
        &mut self,
        charter: &Charter,
        orders: impl io::Read,
        before: usize,
        owed: &mut Option<(u128, Mark)>,
        say: &mut impl FnMut(&Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut so_far = Digest::ZERO;
        for (at, line) in (1..).zip(BufReader::new(orders).lines()) {
            let line = line.map_err(|e| format!("reading orders: {e}"))?;
            if line.trim().is_empty() {
                continue;
            }
            so_far = after(so_far, &line);
            if at <= before {
                say(&json!({ "line": at, "again": true }))?;
                continue;
            }
            // Lines before a bad one have happened and are in the journal,
            // so the file can be mended from there on and run again.
            let failed = |e: String| format!("line {at}: {e}");
            let ask = Ask::parse(&line, charter).map_err(failed)?;
            let broke = |e: Failed| failed(e.to_string());
            // Asking changes nothing and may be done as often as one likes.
            if matches!(ask, Ask::Needs) {
                say(&self.answer(&ask).map_err(broke)?)?;
                continue;
            }
            let order = short(so_far);
            // A time does not come back, whatever becomes of it.
            let time = matches!(ask, Ask::Time(_));
            let begun = Mark {
                done: false,
                once: time,
            };
            let marks: Vec<_> = owed.take().into_iter().chain([(order, begun)]).collect();
            self.house.mark(&mut self.books, &marks).map_err(broke)?;
            let answer = self.answer(&ask).map_err(broke)?;
            say(&answer)?;
            // What has a key happens once, but if it was refused it may
            // still happen.
            let was_refused = answer.get("refused").is_some();
            let done = Mark {
                done: true,
                once: time || (ask.has_key() && !was_refused),
            };
            *owed = Some((order, done));
        }
        Ok(())
    }

    /// Does one line. An error is the house's own, and ends the run.
    fn answer(&mut self, ask: &Ask) -> Result<Value, Failed> {
        let (house, books) = (&mut self.house, &mut self.books);
        let done = |done: Result<Effects, Refusal>, what: Value| match done {
            Ok(effects) => with(what, &effects),
            Err(refusal) => refused(refusal),
        };
        Ok(match ask {
            Ask::Time(second) => {
                let told = house.time(books, *second)?;
                done(told, json!({ "time": written(*second) }))
            }
            Ask::Bring(name, sum) => {
                let brought = house.bring(books, *name, *sum)?;
                done(brought, json!({ "brought": named(*name) }))
            }
            Ask::Take(name, sum) => {
                let taken = house.take(books, *name, *sum)?;
                done(taken, json!({ "taken": named(*name) }))
            }
            Ask::Pay(order) => match house.pay(books, order)? {
                Ok((standing, effects)) => {
                    let what = json!({
                        "payment": named(order.name),
                        "standing": stands(standing),
                    });
                    with(what, &effects)
                }
                Err(refusal) => refused(refusal),
            },
            Ask::Cancel(name) => {
                let cancelled = house.cancel(books, *name)?;
                done(cancelled, json!({ "cancelled": named(*name) }))
            }
            Ask::Change(name, priority) => {
                let changed = house.change(books, *name, *priority)?;
                let what = json!({ "changed": named(*name), "priority": priority });
                done(changed, what)
            }
            Ask::Keep(party, sum) => {
                let kept = house.keep(books, *party, *sum)?;
                done(kept, json!({ "keeps": party }))
            }
            Ask::Limit(party, asset, to, amount) => {
                let limited = house.limit(books, *party, *asset, *to, *amount)?;
                done(limited, json!({ "limits": party }))
            }
            Ask::Suspend(party) => {
                let suspended = house.suspend(books, *party)?;
                done(suspended, json!({ "suspended": party }))
            }
            Ask::Readmit(party) => {
                let readmitted = house.readmit(books, *party)?;
                done(readmitted, json!({ "readmitted": party }))
            }
            Ask::Needs => needed(&house.needs(books.book())),
            Ask::Close => {
                let today = date_of(books.book().clock() / SECOND);
                match house.close(books)? {
                    Ok((needs, effects)) => {
                        let mut what = needed(&needs);
                        what["closed"] = json!(dashed(today));
                        with(what, &effects)
                    }
                    Err(refusal) => refused(refusal),
                }
            }
        })
    }

    /// What everybody has and waits for, and the state of the book it is
    /// read from.
    fn show(&self, charter: &Charter) -> Value {
        let book = self.books.book();
        let mut waiting: BTreeMap<Place, Vec<Value>> = BTreeMap::new();
        let mut all: Vec<&Waiting> = self.house.all_waiting().collect();
        all.sort_unstable_by_key(|w| (w.order.priority, w.since));
        for w in all {
            let (order, asset) = (&w.order, w.order.sum.asset);
            let mut line = json!({
                "key": order.name.key,
                "to": order.to,
                "amount": amount_text(asset, order.sum.amount.into()),
                "priority": order.priority,
            });
            if let Some(against) = order.against {
                line["against"] = summed(against);
            }
            if order.from > 0 {
                line["from"] = json!(written(u64::from(order.from) * 60));
            }
            if let Some(till) = order.till {
                line["till"] = json!(written(till));
            }
            let party = order.name.party;
            waiting
                .entry(Place { party, asset })
                .or_default()
                .push(line);
        }
        let mut parties = Vec::new();
        for (party, name) in &charter.names {
            for asset in self.house.assets() {
                let place = Place {
                    party: *party,
                    asset,
                };
                let has = self.house.balance(book, place).unsigned_abs();
                let mut line = json!({
                    "party": party,
                    "name": name,
                    "asset": asset_name(asset),
                    "has": amount_text(asset, has),
                    "waiting": waiting.remove(&place).unwrap_or_default(),
                });
                let text = |amount: u64| json!(amount_text(asset, amount.into()));
                let told = self.house.told(place);
                if told.kept > 0 {
                    line["keeps"] = text(told.kept);
                }
                if let Some(limit) = told.limit {
                    line["limit"] = text(limit);
                }
                if !told.limits.is_empty() {
                    let to = told.limits.iter();
                    line["limits"] = to.map(|(to, n)| (to.to_string(), text(*n))).collect();
                }
                if self.house.is_suspended(*party) {
                    line["suspended"] = json!(true);
                }
                parties.push(line);
            }
        }
        let mut shown = json!({
            "time": written(book.clock() / SECOND),
            "parties": parties,
            "state": book.digest().to_hex(),
        });
        let closed = self.house.last_closed();
        if closed > 0 {
            shown["closed"] = json!(dashed(closed));
        }
        shown
    }
}

fn dashed(date: u32) -> String {
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    format!("{year:04}-{month:02}-{day:02}")
}

fn named(name: Name) -> Value {
    json!([name.party, name.key])
}

fn summed(sum: Sum) -> Value {
    json!({
        "asset": asset_name(sum.asset),
        "amount": amount_text(sum.asset, sum.amount.into()),
    })
}

fn stands(standing: Standing) -> &'static str {
    match standing {
        Standing::Settled => "settled",
        Standing::Waiting => "waiting",
        Standing::Cancelled => "cancelled",
        Standing::Lapsed => "lapsed",
        Standing::Stopped => "stopped",
    }
}

fn refused(refusal: Refusal) -> Value {
    json!({ "refused": refusal.to_string() })
}

/// An answer with what else came of it, if anything did.
fn with(mut answer: Value, effects: &Effects) -> Value {
    for (what, these) in [("settled", &effects.settled), ("let_go", &effects.let_go)] {
        if !these.is_empty() {
            answer[what] = these.iter().map(|n| named(*n)).collect();
        }
    }
    answer
}

fn needed(needs: &Needs) -> Value {
    let bring = |(place, amount): &(Place, u128)| {
        json!({
            "party": place.party,
            "asset": asset_name(place.asset),
            "amount": amount_text(place.asset, *amount),
        })
    };
    json!({
        "bring": needs.bring.iter().map(bring).collect::<Vec<_>>(),
        "held": needs.held.iter().map(|n| named(*n)).collect::<Vec<_>>(),
    })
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
        match Ask::parse(line, charter).map_err(failed)? {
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

fn small(n: u64, what: &str) -> Read<u32> {
    let number = u32::try_from(n).ok().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{what} run from 1 to {}", u32::MAX))
}

impl Charter {
    fn parse(text: &str) -> Read<Charter> {
        let mut file = Fields::of("the house", read_json(text)?)?;
        if file.number("laicai_house")? != 1 {
            return Err("`laicai_house` must be 1, the only version there is".into());
        }
        let cell = CellId(small(file.number("cell")?, "cells")?);
        let opened = file.text("opened")?;
        let opened = day(&opened)
            .filter(|day| midnight(*day).is_some())
            .ok_or_else(|| format!("`opened` must be a yyyy-mm-dd date, got `{opened}`"))?;
        let (Value::Array(listed), Value::Array(entries)) =
            (file.take("assets")?, file.take("parties")?)
        else {
            return Err("`assets` and `parties` must be lists".into());
        };
        file.done()?;
        let mut assets = BTreeSet::new();
        for entry in listed {
            let name = entry.as_str().unwrap_or_default();
            let asset = asset(name).ok_or_else(|| {
                format!("an asset is a currency or `units:` and a number, not {entry}")
            })?;
            if !assets.insert(asset) {
                return Err(format!("{name} is listed twice"));
            }
        }
        let mut names = BTreeMap::new();
        for entry in entries {
            let mut entry = Fields::of("a party", entry)?;
            let id = small(entry.number("id")?, "ids")?;
            // Who this is, for whoever reads the file. The book knows
            // parties by number.
            let name = entry.text("name")?;
            entry.done()?;
            if names.insert(id, name).is_some() {
                return Err(format!("party {id} is listed twice"));
            }
        }
        if assets.is_empty() || names.is_empty() {
            return Err("a house needs assets and parties".into());
        }
        Ok(Charter {
            cell,
            opened,
            assets,
            names,
        })
    }

    fn house(&self) -> House {
        let parties = self.names.keys().copied().collect();
        House::new(self.cell, parties, self.assets.clone())
    }

    /// The party in field `key`, who has to be one of the house's.
    fn party(&self, fields: &mut Fields<'_>, key: &str) -> Read<u32> {
        let number = fields.number(key)?;
        let known = u32::try_from(number).ok();
        known
            .filter(|id| self.names.contains_key(id))
            .ok_or_else(|| format!("there is no party {number} in this house"))
    }

    fn name(&self, fields: &mut Fields<'_>) -> Read<Name> {
        Ok(Name {
            party: self.party(fields, "party")?,
            key: fields.number("key")?,
        })
    }

    fn asset(&self, fields: &mut Fields<'_>) -> Read<Ledger> {
        let name = fields.text("asset")?;
        asset(&name)
            .filter(|asset| self.assets.contains(asset))
            .ok_or_else(|| format!("the house does not deal in `{name}`"))
    }

    fn sum(&self, fields: &mut Fields<'_>) -> Read<Sum> {
        let asset = self.asset(fields)?;
        let amount = counted(fields, asset)?;
        Ok(Sum { asset, amount })
    }
}

/// An amount written as text, as few as one can write it.
fn counted(fields: &mut Fields<'_>, asset: Ledger) -> Read<u64> {
    let text = fields.text("amount")?;
    let amount = amount(asset, &text).and_then(|a| u64::try_from(a).ok());
    amount.ok_or_else(|| {
        let name = asset_name(asset);
        format!("`amount` must be an amount of {name} as text, such as \"101.25\", got `{text}`")
    })
}

/// `2026-12-23 09:30`, with `:15` after it or not, in seconds since 1970.
fn moment(text: &str) -> Option<u64> {
    let (date, time) = text.split_once([' ', 'T'])?;
    let start = midnight(day(date)?)?;
    let mut parts = time.split(':');
    let mut two = |most: u64| {
        let digits = parts.next()?;
        let two = digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit());
        two.then(|| digits.parse().ok())?.filter(|n| *n < most)
    };
    let (hours, minutes) = (two(24)?, two(60)?);
    let seconds = if time.len() > 5 { two(60)? } else { 0 };
    let read = start + hours * 3_600 + minutes * 60 + seconds;
    parts.next().is_none().then_some(read)
}

fn timed(fields: &mut Fields<'_>, key: &str) -> Read<u64> {
    let text = fields.text(key)?;
    moment(&text)
        .ok_or_else(|| format!("`{key}` must be a time such as \"2026-12-23 09:30\", got `{text}`"))
}

impl Ask {
    fn parse(line: &str, charter: &Charter) -> Read<Ask> {
        const KINDS: &str = "a line is one of `time`, `bring`, `take`, `pay`, `cancel`, `change`, \
                             `keep`, `limit`, `suspend`, `readmit`, `needs` and `close`";
        let line = read_json(line)?;
        let kind = line.as_object().filter(|line| line.len() == 1);
        let kind = kind.and_then(|line| line.keys().next()).ok_or(KINDS)?;
        let kind = kind.clone();
        let mut whole = Fields::of("a line", line)?;
        match kind.as_str() {
            "time" => return Ok(Ask::Time(timed(&mut whole, "time")?)),
            "needs" | "close" => {
                if whole.take(&kind)? != json!(true) {
                    return Err(format!("`{kind}` is `true` and nothing else"));
                }
                let needs = kind == "needs";
                return Ok(if needs { Ask::Needs } else { Ask::Close });
            }
            "bring" | "take" | "pay" | "cancel" | "change" | "keep" | "limit" | "suspend"
            | "readmit" => {}
            _ => return Err(KINDS.into()),
        }
        let mut fields = Fields::of(&kind, whole.take(&kind)?)?;
        let ask = match kind.as_str() {
            "bring" => Ask::Bring(charter.name(&mut fields)?, charter.sum(&mut fields)?),
            "take" => Ask::Take(charter.name(&mut fields)?, charter.sum(&mut fields)?),
            "pay" => Ask::Pay(order(&mut fields, charter)?),
            "cancel" => Ask::Cancel(charter.name(&mut fields)?),
            "change" => Ask::Change(charter.name(&mut fields)?, priority(&mut fields)?),
            "keep" => Ask::Keep(
                charter.party(&mut fields, "party")?,
                charter.sum(&mut fields)?,
            ),
            "limit" => {
                let party = charter.party(&mut fields, "party")?;
                let asset = charter.asset(&mut fields)?;
                let to = if fields.has("to") {
                    Some(charter.party(&mut fields, "to")?)
                } else {
                    None
                };
                // Left out, there is no limit any more.
                let amount = if fields.has("amount") {
                    Some(counted(&mut fields, asset)?)
                } else {
                    None
                };
                Ask::Limit(party, asset, to, amount)
            }
            "suspend" => Ask::Suspend(charter.party(&mut fields, "party")?),
            _ => Ask::Readmit(charter.party(&mut fields, "party")?),
        };
        fields.done()?;
        Ok(ask)
    }
}

fn priority(fields: &mut Fields<'_>) -> Read<u8> {
    let number = fields.number("priority")?;
    u8::try_from(number).map_err(|_| Refusal::Priority(u8::MAX).to_string())
}

fn order(fields: &mut Fields<'_>, charter: &Charter) -> Read<Order> {
    let name = charter.name(fields)?;
    let to = charter.party(fields, "to")?;
    let sum = charter.sum(fields)?;
    let priority = if fields.has("priority") {
        priority(fields)?
    } else {
        u8::try_from(USUAL).unwrap_or(0)
    };
    let against = if fields.has("against") {
        let mut against = Fields::of("`against`", fields.take("against")?)?;
        let sum = charter.sum(&mut against)?;
        against.done()?;
        Some(sum)
    } else {
        None
    };
    let from = if fields.has("from") {
        let from = timed(fields, "from")?;
        let minute = u32::try_from(from / 60).ok().filter(|_| from % 60 == 0);
        minute.ok_or("`from` is a whole minute")?
    } else {
        0
    };
    let till = if fields.has("till") {
        Some(timed(fields, "till")?)
    } else {
        None
    };
    Ok(Order {
        name,
        to,
        sum,
        priority,
        against,
        from,
        till,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_one_of_three_ways() {
        let nine = midnight(20_261_223).unwrap() + 9 * 3_600;
        assert_eq!(moment("2026-12-23 09:00"), Some(nine));
        assert_eq!(moment("2026-12-23T09:00:07"), Some(nine + 7));
        for wrong in [
            "2026-12-23",
            "09:00",
            "2026-02-30 09:00",
            "2026-12-23 24:00",
            "2026-12-23 9:00",
            "2026-12-23 09:00:",
            "2026-12-23 09:00:00:00",
            "2026-12-23 09:60",
            "2026-12-23 +9:00",
        ] {
            assert_eq!(moment(wrong), None, "{wrong}");
        }
    }
}
