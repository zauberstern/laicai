//! A payment house at work: lines of orders in, an answer for each, and a
//! journal that knows how far it came.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use laicai_book::{Book, DurableBook, Journal, MemStorage, Reply, Storage};
use laicai_core::{Digest, Domain};
use serde_json::{Value, json};

use super::clock::{SECOND, date_of, midnight, written};
use super::house::{
    Effects, Failed, Heard, House, Mark, Name, Needs, Place, Refusal, Standing, Sum, Waiting,
};
use super::orders::{Ask, Charter, FURTHEST, HOUSE, Line, signer};
use super::{amount_text, asset_name};

/// A house that is open.
pub struct Desk<S: Storage> {
    house: House,
    books: DurableBook<S>,
    /// What there is still to write down about the last order: that it is
    /// done. It goes with the next order's first mark, which saves a flush.
    owed: Option<(u128, Mark)>,
    /// The signed orders that are done.
    answered: BTreeSet<Heard>,
    /// The order a run had broken off in, with its answer, until its line
    /// comes.
    finished: Option<(Heard, Value)>,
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

/// Up to which line a file of orders is done, by the marks in the book: it
/// has the same lines, from the first, up to that one. Where that cannot be
/// known and matters, it is an error that says what to say.
///
/// Where orders are signed it is always the first line. Each is known by its
/// number there, and one that was refused for its signature left no mark: it
/// may be good by now.
///
/// # Errors
///
/// As it says, or the file cannot be read.
pub fn done_before(charter: &Charter, orders: impl BufRead, book: &Book) -> Result<usize, String> {
    if charter.is_signed() {
        return Ok(0);
    }
    let (marks, last) = known(book);
    // The last line with a mark, whether one up to there may do more, and
    // the last in which a run broke off.
    let (mut done, mut twice, mut broke) = (0, false, None);
    // Where the last run stopped, if it was in these lines, and whether one
    // after that was done earlier and may do more.
    let mut here: Option<(usize, bool)> = None;
    let mut so_far = Digest::ZERO;
    for (at, line) in (1..).zip(orders.lines()) {
        let line = line.map_err(|e| e.to_string())?;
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
        "{ways}{stopped}, or --from 1 to do all of them again"
    ))
}

/// Whether `journal` is this house's, or empty, and sound. Nothing is
/// written: opening a file cuts a torn tail off, and a journal that is not
/// this house's should be left as it is.
///
/// # Errors
///
/// Says what is wrong with it.
pub fn fits(charter: &Charter, journal: Vec<u8>) -> Result<(), String> {
    let storage = MemStorage { bytes: journal };
    let (_, found) = Journal::open(storage).map_err(|e| e.to_string())?;
    let new = charter.house();
    let mut trial = Book::new();
    for command in &found.commands {
        trial.execute(command);
    }
    let begun = trial.accounts().next().is_some();
    if trial.accounts().any(|a| !new.has(a)) || (!begun && !found.commands.is_empty()) {
        return Err(
            "this journal is not this house's. A house's cell is fixed once its journal exists, \
             and nobody and nothing in it can be left out of its file any more"
                .into(),
        );
    }
    new.rebuild(&trial).map(drop).map_err(unsound)
}

fn unsound(broken: impl std::fmt::Display) -> String {
    format!("does not hold a sound house: {broken}")
}

impl<S: Storage> Desk<S> {
    /// Opens a journal that [`fits`] as this house's: a new one gets its
    /// accounts, one that has them is read back, and what a crash kept from
    /// happening happens. What its keeper should know of that is told to
    /// `beside`.
    ///
    /// # Errors
    ///
    /// Says why it cannot be opened.
    pub fn open(
        charter: &Charter,
        journal: S,
        beside: &mut impl FnMut(String),
    ) -> Result<Desk<S>, String> {
        let failed = |e: &dyn std::fmt::Display| e.to_string();
        let new = charter.house();
        let (mut books, torn) = DurableBook::open(journal).map_err(|e| failed(&e))?;
        if torn > 0 {
            beside(format!(
                "dropped {torn} bytes that a crash left half written; what they were of is not \
                 done, or not known to be. Give the same orders again"
            ));
        }
        for command in new.open(books.book()) {
            let reply = books.submit(&command).map_err(|e| failed(&e))?;
            if reply != Reply::default() {
                return Err(format!("the house could not be opened: {reply:?}"));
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
            beside(format!(
                "settled {settled} payments the last run did not get to"
            ));
        }
        if let Some(last) = house.unfinished() {
            let (number, who) = (last.number, signer(last.by));
            beside(format!(
                "a run broke off in order {number} of {who}. Give it again before any other, or \
                 see with --show whether it was done"
            ));
        }
        house.check(books.book()).map_err(unsound)?;
        Ok(Desk {
            answered: House::answered(books.book()),
            finished: None,
            house,
            books,
            owed: None,
        })
    }

    /// The house.
    pub const fn house(&self) -> &House {
        &self.house
    }

    /// Its book.
    pub fn book(&self) -> &Book {
        self.books.book()
    }

    /// Where its journal is, for the simulator to damage.
    pub fn storage(&mut self) -> &mut S {
        self.books.journal_mut().storage_mut()
    }

    /// Writes down that the last order is done. Whatever ended a run, its
    /// last answer was given.
    ///
    /// # Errors
    ///
    /// The house has failed and must not go on.
    pub fn rest(&mut self) -> Result<(), Failed> {
        let owed = self.owed.take();
        self.house.mark(&mut self.books, owed.as_slice(), None)
    }

    /// If the last run broke off in a signed order and it is in this file,
    /// does it before anything else. A line further up that was refused then
    /// may be good now, and once that is done, this one could not be done any
    /// more. [`Desk::orders`] gives the answer when it comes to the line.
    ///
    /// # Errors
    ///
    /// Says at which line it stopped, and why.
    pub fn finish(&mut self, charter: &Charter, orders: impl BufRead) -> Result<(), String> {
        let Some(broken) = self.house.unfinished() else {
            return Ok(());
        };
        let mut so_far = Digest::ZERO;
        for (at, line) in (1..).zip(orders.lines()) {
            let line = line.map_err(|e| format!("reading orders: {e}"))?;
            if line.trim().is_empty() {
                continue;
            }
            so_far = after(so_far, &line);
            // What is wrong with other lines is said when it is their turn.
            let Ok(Line::Order(ask, Some(heard))) = charter.read(&line) else {
                continue;
            };
            if heard == broken {
                let (answer, done) = self
                    .does(&ask, Some(heard), short(so_far))
                    .map_err(|e| format!("line {at}: {e}"))?;
                self.owed = Some(done);
                self.finished = Some((heard, answer));
                return Ok(());
            }
        }
        Ok(())
    }

    /// Marks an order as begun and does it. The mark that it is done is for
    /// when somebody has the answer.
    fn does(
        &mut self,
        ask: &Ask,
        heard: Option<Heard>,
        order: u128,
    ) -> Result<(Value, (u128, Mark)), Failed> {
        // A time does not come back, whatever becomes of it, and neither
        // does a signer's number.
        let once = heard.is_some() || matches!(ask, Ask::Time(_));
        let begun = Mark { done: false, once };
        let marks: Vec<_> = self.owed.take().into_iter().collect();
        let marks = [marks, vec![(order, begun)]].concat();
        self.house.mark(&mut self.books, &marks, heard)?;
        let answer = self.answer(ask)?;
        // It is done, whether or not anybody gets the answer.
        self.answered.extend(heard);
        // What has a key happens once, but if it was refused it may still
        // happen.
        let was_refused = answer.get("refused").is_some();
        let done = Mark {
            done: true,
            once: once || (ask.has_key() && !was_refused),
        };
        Ok((answer, (order, done)))
    }

    /// Does all orders behind line `before`. Each is marked as begun before
    /// it is done, so that one that may have been done is known, and as done
    /// when somebody has the answer, or that would be lost. The second mark
    /// goes with the next order's first, or with [`Desk::rest`].
    ///
    /// # Errors
    ///
    /// Says at which line it stopped, and why. All before it is done.
    pub fn orders(
        &mut self,
        charter: &Charter,
        orders: impl BufRead,
        before: usize,
        say: &mut impl FnMut(&Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut so_far = Digest::ZERO;
        for (at, line) in (1..).zip(orders.lines()) {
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
            let (ask, heard) = match charter.read(&line).map_err(failed)? {
                Line::Order(ask, heard) => (ask, heard),
                Line::Refused(why) => {
                    say(&json!({ "refused": why }))?;
                    continue;
                }
            };
            let broke = |e: Failed| failed(e.to_string());
            // Asking changes nothing and may be done as often as one likes,
            // whatever its number.
            if matches!(ask, Ask::Needs) {
                say(&self.answer(&ask).map_err(broke)?)?;
                continue;
            }
            if let Some((_, answer)) = self.finished.take_if(|(of, _)| heard == Some(*of)) {
                say(&answer)?;
                continue;
            }
            if heard.is_some_and(|heard| self.answered.contains(&heard)) {
                say(&json!({ "line": at, "again": true }))?;
                continue;
            }
            if let Some(why) = heard.and_then(|heard| self.out_of_turn(heard)) {
                say(&why)?;
                continue;
            }
            let (answer, done) = self.does(&ask, heard, short(so_far)).map_err(broke)?;
            say(&answer)?;
            self.owed = Some(done);
        }
        Ok(())
    }

    /// Why an order with this number is not done, if it is not.
    fn out_of_turn(&self, heard: Heard) -> Option<Value> {
        let (number, who) = (heard.number, signer(heard.by));
        let last = self.house.last_heard(heard.by);
        // One that a run broke off in may be done once more.
        if self.house.unfinished() == Some(heard) {
            return None;
        }
        let why = if number <= last {
            format!(
                "number {number} of {who} is not above {last}, the last that was heard, and \
                 nothing is done twice"
            )
        } else if number - last > FURTHEST {
            format!(
                "number {number} of {who} is more than {FURTHEST} above {last}, the last that was \
                 heard"
            )
        } else {
            return None;
        };
        Some(json!({ "refused": why, "heard": last }))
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
    #[must_use]
    pub fn show(&self, charter: &Charter) -> Value {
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
        let heard = |by: &u32| (*by, self.house.last_heard(*by));
        let heard = [HOUSE].iter().chain(charter.names.keys()).map(heard);
        for (by, number) in heard.filter(|(_, number)| *number > 0) {
            let by = if by == HOUSE {
                "house".into()
            } else {
                by.to_string()
            };
            shown["heard"][by] = json!(number);
        }
        shown
    }
}

/// A date as `yyyy-mm-dd`.
#[must_use]
pub fn dashed(date: u32) -> String {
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
