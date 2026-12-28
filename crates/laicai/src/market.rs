//! `laicai market`: a continuous market, kept in a book for each instrument.
//!
//! The venue file says who trades and what they bring. Orders arrive one
//! to a line and each is answered on one line. Everything that happens is
//! in the journal before it is answered, and orders that are answered
//! together go there together, for one flush of the disk. Nothing else is
//! kept: the next run reads the waiting orders back out of the journal.
//! Time here is the book's own count of what it has done, not a clock's, so
//! the same orders into the same venue write the same commands to its
//! journal.
//!
//! Given several venues it runs them all, each instrument with its own
//! traders' money and its own journal, and shares the work between threads
//! ([`floor`]). How many there are shows in nothing but the time it takes.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::path::Path;

use laicai_book::{Book, DurableBook, FileStorage, Journal, MemStorage, Reply};
use laicai_core::{CellId, Currency, InstrumentId, Money};
use laicai_market::{
    Accepted, Ahead, Kind, Market, Opening, Order, Place, Refusal, Side, Stop, Trader, Venue, floor,
};
use serde::de::{Deserialize, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};

use crate::flag;
use crate::past::day;

/// A venue file, read.
struct Floor {
    market: Market,
    opened: u32,
    traders: Vec<Opening>,
}

/// A venue that is open: what its file said, its books and its orders.
struct Desk<'a> {
    floor: Floor,
    journal: &'a str,
    books: DurableBook<FileStorage>,
    market: Venue,
    date: u32,
    /// Why the journal failed, if it has. What came after is not tried.
    stopped: Option<String>,
    /// How many of the latest answers are not on the disk yet.
    unsure: usize,
}

/// The desk an ask is for, by its place, and the ask.
type Asked = (usize, Ask);

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let venues = every(args, "--venue");
    let journals = every(args, "--journal");
    if venues.is_empty() {
        return Err("which venue? give --venue <file>".into());
    }
    if journals.is_empty() {
        return Err("which journal? give --journal <path>".into());
    }
    if venues.len() != journals.len() {
        return Err(format!(
            "{} venues and {} journals: each venue has a journal of its own, in the same sequence",
            venues.len(),
            journals.len()
        ));
    }
    let writers = match flag(args, "--writers") {
        Some(text) => (text.parse::<usize>().ok().filter(|n| *n > 0))
            .ok_or_else(|| format!("--writers wants a whole number from 1, got `{text}`"))?,
        None => std::thread::available_parallelism().map_or(1, usize::from),
    };
    let date = flag(args, "--date")
        .map(|text| {
            day(text).ok_or_else(|| format!("--date wants a yyyy-mm-dd date, got `{text}`"))
        })
        .transpose()?;

    // Every file is read before any journal is touched.
    let mut floors: Vec<(Floor, u32)> = Vec::with_capacity(venues.len());
    for venue in &venues {
        let text = std::fs::read_to_string(venue).map_err(|e| format!("{venue}: {e}"))?;
        let floor = Floor::parse(&text).map_err(|e| format!("{venue}: {e}"))?;
        let date = date.unwrap_or(floor.opened);
        if date < floor.opened {
            return Err(format!(
                "{venue}: --date {} is before the venue opened",
                flag(args, "--date").unwrap_or_default()
            ));
        }
        let instrument = floor.market.instrument;
        if floors
            .iter()
            .any(|(f, _)| f.market.instrument == instrument)
        {
            return Err(format!(
                "{venue}: instrument {} has a venue already, and an order could not say which",
                instrument.0
            ));
        }
        try_opening(&floor).map_err(|e| format!("{venue}: {e}"))?;
        floors.push((floor, date));
    }
    let mut desks = Vec::with_capacity(floors.len());
    for ((floor, date), journal) in floors.into_iter().zip(journals) {
        let (books, market) = open(&floor, journal)?;
        desks.push(Desk {
            floor,
            journal,
            books,
            market,
            date,
            stopped: None,
            unsure: 0,
        });
    }

    let orders: Box<dyn io::Read> = match flag(args, "--orders") {
        Some(path) => Box::new(File::open(path).map_err(|e| format!("{path}: {e}"))?),
        None => Box::new(io::stdin().lock()),
    };
    let mut orders = BufReader::with_capacity(1 << 17, orders);
    let mut out = io::stdout().lock();
    let mut at = 0;
    loop {
        let (asks, end) = waiting(&mut orders, AT_ONCE, &mut at, &desks);
        let (lines, asks): (Vec<usize>, Vec<Asked>) = asks.into_iter().unzip();
        let of = |(desk, _): &Asked| *desk;
        let answers = floor::round_then(&mut desks, &asks, writers, of, answer, settle);
        // When a journal fails the run ends, but not before every line of
        // the round has its line: other desks did what theirs asked.
        let mut failed = None;
        for (line, answer) in lines.into_iter().zip(answers) {
            let answer = answer.unwrap_or_else(|e| {
                failed.get_or_insert_with(|| format!("line {line}: {e}"));
                json!({ "unanswered": e })
            });
            writeln!(out, "{answer}").map_err(|e| format!("writing answers: {e}"))?;
        }
        out.flush().map_err(|e| format!("writing answers: {e}"))?;
        if let Some(failed) = failed {
            return Err(failed);
        }
        if let Some(end) = end {
            // Lines before a bad one have happened and are in the journal.
            // Their keys are taken, so the file can be mended and run again.
            end?;
            break;
        }
    }
    if args.iter().any(|a| a == "--book") {
        for desk in &desks {
            let shown = show(&desk.floor, &desk.market, desk.books.book());
            writeln!(out, "{shown}").map_err(|e| format!("writing answers: {e}"))?;
        }
    }
    Ok(())
}

/// The value after each time a flag is given.
fn every<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
    let given = args.windows(2).filter(|pair| pair[0] == name);
    given.map(|pair| pair[1].as_str()).collect()
}

/// The most orders taken in one round. All are on the disk before any is
/// answered, so a round is kept shorter here than in memory
/// ([`floor::ROUND`]): the first of them waits for the last.
const AT_ONCE: usize = 1 << 10;

/// The most commands a book is let run ahead of its journal. An order that
/// meets a thousand others is one command of four thousand transfers, and a
/// round of those should not wait in memory whole.
const AHEAD: usize = 1 << 8;

/// The asks that are there to be read, each with its line: at least one,
/// waited for, and then as many whole lines as have already come, up to
/// `most`. With them, if the orders are over, how they ended.
#[expect(clippy::type_complexity, reason = "it is taken apart where it is used")]
fn waiting(
    orders: &mut BufReader<Box<dyn io::Read + '_>>,
    most: usize,
    at: &mut usize,
    desks: &[Desk<'_>],
) -> (Vec<(usize, Asked)>, Option<Result<(), String>>) {
    let mut asks = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        match orders.read_line(&mut line) {
            Ok(0) => return (asks, Some(Ok(()))),
            Ok(_) => {}
            Err(e) => return (asks, Some(Err(format!("reading orders: {e}")))),
        }
        *at += 1;
        if !line.trim().is_empty() {
            match Ask::parse(&line, desks) {
                Ok(ask) => asks.push((*at, ask)),
                Err(e) => return (asks, Some(Err(format!("line {at}: {e}")))),
            }
        }
        // Whoever sent these may be waiting for an answer before they send
        // more, so nothing here waits for more.
        if asks.len() >= most || !orders.buffer().contains(&b'\n') {
            return (asks, None);
        }
    }
}

/// Does one ask at its desk, in its book and not yet on the disk: nobody is
/// told before the desk has [`settle`]d. An error is the journal's, and
/// stops the desk.
fn answer(desk: &mut Desk<'_>, (_, ask): &Asked) -> Result<Value, String> {
    if desk.stopped.is_none() && desk.books.ahead() >= AHEAD {
        flush(desk);
    }
    if desk.stopped.is_some() {
        return Err(format!("{}: stopped at an earlier order", desk.journal));
    }
    let books = &mut Ahead(&mut desk.books);
    let (market, date) = (&mut desk.market, desk.date);
    let Ok(answer) = match ask {
        Ask::Place(place) => market
            .place(books, 0, date, place)
            .map(|answer| placed(answer, desk.floor.market.currency)),
        Ask::Cancel { trader, order } => market
            .cancel(books, 0, date, *trader, *order)
            .map(cancelled),
    };
    desk.unsure += 1;
    Ok(answer)
}

/// Puts on the disk what the desk has done since it last did.
fn flush(desk: &mut Desk<'_>) {
    match desk.books.catch_up() {
        Ok(()) => desk.unsure = 0,
        Err(e) => desk.stopped = Some(format!("{}: {e}", desk.journal)),
    }
}

/// Ends a desk's part of a round: what it did is on the disk, or its
/// answers are taken back. One that changed nothing is taken back with the
/// rest, since it may rest on one that did.
fn settle(desk: &mut Desk<'_>, said: &mut [Result<Value, String>]) {
    if desk.stopped.is_none() {
        flush(desk);
    }
    if let Some(why) = &desk.stopped {
        let given = said.iter_mut().rev().filter(|answer| answer.is_ok());
        for answer in given.take(desk.unsure) {
            *answer = Err(why.clone());
        }
        desk.unsure = 0;
    }
}

/// Opens the venue in a book of its own, before anything is written. The
/// journal takes a command before the book judges it, and a refused opening
/// in a journal would look, to the next run, like a venue that was opened.
fn try_opening(floor: &Floor) -> Result<(), String> {
    let refused = |why: &str| format!("this venue cannot be opened: {why}");
    // With a journal, which takes no command longer than one frame.
    let (mut trial, _) =
        DurableBook::open(MemStorage::default()).map_err(|e| refused(&e.to_string()))?;
    for command in floor.market.open(0, floor.opened, &floor.traders) {
        let reply = trial
            .submit(&command)
            .map_err(|e| refused(&format!("it has too many traders: {e}")))?;
        if reply != Reply::default() {
            return Err(refused("its traders bring more than the books can count"));
        }
    }
    Ok(())
}

/// Opens the journal as this venue's: a new one gets the venue's accounts
/// and what its traders bring, and one that has them already is replayed
/// and its waiting orders read back.
fn open(floor: &Floor, journal: &str) -> Result<(DurableBook<FileStorage>, Venue), String> {
    let failed = |e: &dyn std::fmt::Display| format!("{journal}: {e}");
    let path = Path::new(journal);
    // Looked at on a copy first: opening the file cuts a torn tail off,
    // and a journal that is some other venue's should be left as it is.
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(failed(&e)),
    };
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| failed(&e))?;
    let opening = floor.market.open(0, floor.opened, &floor.traders);
    let begun = found.commands.len().min(opening.len());
    if found.commands[..begun] != opening[..begun] {
        return Err(failed(
            &"this journal was not opened with this venue file. A venue's cell, currency, \
              instrument, opening date and traders are fixed once its journal exists",
        ));
    }

    let storage = FileStorage::open(path).map_err(|e| failed(&e))?;
    let (mut books, torn) = DurableBook::open(storage).map_err(|e| failed(&e))?;
    if torn > 0 {
        eprintln!(
            "{journal}: dropped a torn tail of {torn} bytes; it was never answered, \
             and its orders can be sent again under the same keys"
        );
    }
    // A journal that stopped between the two opening commands is finished
    // here, like one that never started.
    for command in &opening[begun..] {
        let reply = books.submit(command).map_err(|e| failed(&e))?;
        if reply != Reply::default() {
            return Err(failed(&format!("the venue could not be opened: {reply:?}")));
        }
    }
    let unsound = |broken| failed(&format!("does not hold a sound market: {broken:?}"));
    let market = Venue::rebuild(floor.market, books.book()).map_err(unsound)?;
    market.check(books.book()).map_err(unsound)?;
    Ok((books, market))
}

pub(crate) type Read<T> = Result<T, String>;

/// JSON in which no object names a field twice. A parser that keeps the
/// last of two is a parser that lets a file say one thing to its reader
/// and another to the market.
pub(crate) fn json(text: &str) -> Read<Value> {
    let not_json = |e: serde_json::Error| format!("not JSON: {e}");
    serde_json::from_str::<NoRepeats>(text).map_err(not_json)?;
    serde_json::from_str(text).map_err(not_json)
}

/// Reads any JSON, keeps none of it, and fails on a repeated field.
struct NoRepeats;

impl<'de> Deserialize<'de> for NoRepeats {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<NoRepeats, D::Error> {
        from.deserialize_any(NoRepeats)
    }
}

impl<'de> Visitor<'de> for NoRepeats {
    type Value = NoRepeats;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E>(self, _: bool) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_u64<E>(self, _: u64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_i64<E>(self, _: i64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    // Passed over here so that it is refused where it stands, by the
    // field that wanted a whole number or an amount as text.
    fn visit_f64<E>(self, _: f64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_str<E>(self, _: &str) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_unit<E>(self) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<NoRepeats, A::Error> {
        while seq.next_element::<NoRepeats>()?.is_some() {}
        Ok(NoRepeats)
    }

    // A number arrives here too, as a map of one field.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<NoRepeats, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            map.next_value::<NoRepeats>()?;
            if let Some(twice) = seen.replace(key) {
                return Err(A::Error::custom(format!("`{twice}` is there twice")));
            }
        }
        Ok(NoRepeats)
    }
}

/// One JSON object being taken apart. Every field must be asked for:
/// what is left over at the end is a mistake in the file.
pub(crate) struct Fields<'a> {
    what: &'a str,
    left: Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub(crate) fn of(what: &'a str, value: Value) -> Read<Fields<'a>> {
        match value {
            Value::Object(left) => Ok(Fields { what, left }),
            _ => Err(format!("{what} must be an object")),
        }
    }

    pub(crate) fn take(&mut self, key: &str) -> Read<Value> {
        self.left
            .shift_remove(key)
            .ok_or_else(|| format!("{} has no `{key}`", self.what))
    }

    pub(crate) fn number(&mut self, key: &str) -> Read<u64> {
        let what = self.what;
        let wrong = || format!("`{key}` of {what} must be a whole number, not negative");
        self.take(key)?.as_u64().ok_or_else(wrong)
    }

    pub(crate) fn text(&mut self, key: &str) -> Read<String> {
        match self.take(key)? {
            Value::String(text) => Ok(text),
            _ => Err(format!("`{key}` of {} must be text", self.what)),
        }
    }

    /// An amount of money written as text, `"101.25"`, in minor units.
    pub(crate) fn money(&mut self, key: &str, currency: Currency) -> Read<u128> {
        let text = self.text(key)?;
        let wrong = || {
            format!(
                "`{key}` of {} must be an amount in {currency} as text, such as \"101.25\", \
                 got `{text}`",
                self.what
            )
        };
        let money = Money::parse(&text, currency).map_err(|_| wrong())?;
        u128::try_from(money.minor()).map_err(|_| wrong())
    }

    pub(crate) fn done(self) -> Read<()> {
        match self.left.keys().next() {
            None => Ok(()),
            Some(key) => Err(format!(
                "{} has a field `{key}` that means nothing here",
                self.what
            )),
        }
    }
}

impl Floor {
    fn parse(text: &str) -> Read<Floor> {
        let mut file = Fields::of("the venue", json(text)?)?;
        if file.number("laicai_venue")? != 1 {
            return Err("`laicai_venue` must be 1, the only version there is".into());
        }
        let code = file.text("currency")?;
        let currency = Currency::from_code(&code)
            .ok_or_else(|| format!("`{code}` is not a currency laicai knows"))?;
        let cell = file.number("cell")?;
        let instrument = file.number("instrument")?;
        let opened = file.text("opened")?;
        let opened = day(&opened)
            .ok_or_else(|| format!("`opened` must be a yyyy-mm-dd date, got `{opened}`"))?;
        let Value::Array(listed) = file.take("traders")? else {
            return Err("`traders` must be a list".into());
        };
        file.done()?;
        let small = |n: u64| u32::try_from(n).ok().filter(|n| *n > 0);
        let (Some(cell), Some(instrument)) = (small(cell), small(instrument)) else {
            return Err(format!(
                "`cell` and `instrument` run from 1 to {}",
                u32::MAX
            ));
        };

        let mut traders: Vec<Opening> = Vec::with_capacity(listed.len());
        for entry in listed {
            let mut entry = Fields::of("a trader", entry)?;
            let id = entry.number("id")?;
            // Who this is, for whoever reads the file. The book knows
            // traders by number.
            entry.text("name")?;
            let cash = entry.money("cash", currency)?;
            let units = u128::from(entry.number("units")?);
            entry.done()?;
            if id == 0 || id > u64::MAX >> 1 {
                return Err(format!("trader {id}: ids run from 1 to {}", u64::MAX >> 1));
            }
            if traders.iter().any(|t| t.trader.0 == id) {
                return Err(format!("trader {id} is listed twice"));
            }
            let trader = Trader(id);
            traders.push(Opening {
                trader,
                cash,
                units,
            });
        }
        if traders.is_empty() {
            return Err("a venue needs traders".into());
        }
        // The deposits are what date the venue in its journal.
        if traders.iter().all(|t| t.cash == 0 && t.units == 0) {
            return Err("nobody brings anything to this venue, so it has nothing to trade".into());
        }
        let market = Market {
            cell: CellId(cell),
            currency,
            instrument: InstrumentId(instrument),
        };
        Ok(Floor {
            market,
            opened,
            traders,
        })
    }
}

/// One line of orders.
enum Ask {
    Place(Place),
    Cancel { trader: Trader, order: u64 },
}

impl Ask {
    /// Reads a line, and says which desk it is for. With one venue open it
    /// is for that one, and need not say so.
    fn parse(line: &str, desks: &[Desk<'_>]) -> Read<Asked> {
        let mut line = Fields::of("a line", json(line)?)?;
        let desk = if desks.len() == 1 && !line.left.contains_key("instrument") {
            0
        } else {
            let wanted = line.number("instrument")?;
            desks
                .iter()
                .position(|d| u64::from(d.floor.market.instrument.0) == wanted)
                .ok_or_else(|| format!("no venue here trades instrument {wanted}"))?
        };
        let currency = desks[desk].floor.market.currency;
        let ask = if line.left.contains_key("place") {
            let mut order = Fields::of("an order", line.take("place")?)?;
            let trader = Trader(order.number("trader")?);
            let key = order.number("key")?;
            let side = match order.text("side")?.as_str() {
                "buy" => Side::Buy,
                "sell" => Side::Sell,
                other => return Err(format!("`side` is `buy` or `sell`, not `{other}`")),
            };
            let price = order.money("price", currency)?;
            let price = u64::try_from(price).map_err(|_| "`price` is too large")?;
            let quantity = order.number("quantity")?;
            let kind = if order.left.contains_key("kind") {
                match order.text("kind")?.as_str() {
                    "limit" => Kind::Limit,
                    "immediate-or-cancel" => Kind::ImmediateOrCancel,
                    "post-only" => Kind::PostOnly,
                    other => {
                        return Err(format!(
                            "`kind` is `limit`, `immediate-or-cancel` or `post-only`, \
                             not `{other}`"
                        ));
                    }
                }
            } else {
                Kind::Limit
            };
            order.done()?;
            Ask::Place(Place {
                trader,
                key,
                side,
                price,
                quantity,
                kind,
            })
        } else if line.left.contains_key("cancel") {
            let mut cancel = Fields::of("a cancellation", line.take("cancel")?)?;
            let trader = Trader(cancel.number("trader")?);
            let order = cancel.number("order")?;
            cancel.done()?;
            Ask::Cancel { trader, order }
        } else {
            return Err("a line is {\"place\": ...} or {\"cancel\": ...}".into());
        };
        line.done()?;
        Ok((desk, ask))
    }
}

/// A price or an amount of cash as it is written in files: `101.25`.
fn written(minor: u128, currency: Currency) -> String {
    let minor = i128::try_from(minor).unwrap_or(i128::MAX);
    let text = Money::from_minor(minor, currency).to_string();
    text.split(' ').next().unwrap_or_default().to_owned()
}

fn refused(refusal: Refusal) -> Value {
    let mut answer = json!({ "refused": refusal.to_string() });
    if let Refusal::KeyTaken { number } = refusal {
        answer["order"] = json!(number);
    }
    answer
}

fn placed(answer: Result<Accepted, Refusal>, currency: Currency) -> Value {
    let done = match answer {
        Ok(done) => done,
        Err(refusal) => return refused(refusal),
    };
    let trade = |t: &laicai_market::Trade| {
        json!({
            "with": t.maker,
            "price": written(u128::from(t.price), currency),
            "quantity": t.quantity,
        })
    };
    let mut answer = json!({
        "order": done.number,
        "trades": done.trades.iter().map(trade).collect::<Vec<_>>(),
        "resting": done.resting,
        "dropped": done.dropped,
    });
    match done.stop {
        Some(Stop::OwnOrder) => answer["stopped"] = json!("it met the trader's own order"),
        Some(Stop::TooManyFills) => answer["stopped"] = json!("it met as many orders as one may"),
        None => {}
    }
    answer
}

fn cancelled(answer: Result<Order, Refusal>) -> Value {
    match answer {
        Ok(order) => json!({ "cancelled": order.number, "quantity": order.quantity }),
        Err(refusal) => refused(refusal),
    }
}

/// The waiting orders, best first, what every trader has, and the state
/// of the book they are read from.
fn show(floor: &Floor, market: &Venue, book: &Book) -> Value {
    let currency = floor.market.currency;
    let waiting = |side| {
        let order = |o: &Order| {
            json!({
                "order": o.number,
                "trader": o.party,
                "price": written(u128::from(o.price), currency),
                "quantity": o.quantity,
            })
        };
        market.orders().waiting(side).map(order).collect::<Vec<_>>()
    };
    let trader = |t: &Opening| {
        let of = |side| {
            let account = book.account(floor.market.account(side, t.trader));
            account.map_or((0, 0), |a| {
                (
                    a.credits_posted.saturating_sub(a.debits_posted),
                    a.debits_pending,
                )
            })
        };
        let ((cash, cash_held), (units, units_held)) = (of(Side::Buy), of(Side::Sell));
        json!({
            "id": t.trader.0,
            "cash": written(cash, currency),
            "cash_held": written(cash_held, currency),
            "units": units.to_string(),
            "units_held": units_held.to_string(),
        })
    };
    json!({
        "bids": waiting(Side::Buy),
        "asks": waiting(Side::Sell),
        "traders": floor.traders.iter().map(trader).collect::<Vec<_>>(),
        "state": book.digest().to_hex(),
    })
}
