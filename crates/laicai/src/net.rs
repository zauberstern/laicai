//! `laicai net`: debts that run in loops, cancelled with nobody paying.
//!
//! The circle file says who the parties are. What they owe each other is in
//! a journal, and who proposed and who approved a clearing is in a signed
//! archive beside it, with a statement for every party. A clearing is
//! proposed on one capability and approved on another, a person's, and is
//! booked as one chain: all of it or none.
//!
//! An approval is in the archive before the clearing is in the journal. A
//! run that dies in between leaves an approval the journal does not have,
//! and the next run books it before it does anything else.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::Path;

use laicai_book::{Book, Command, DurableBook, FileStorage, Journal, MemStorage, Reply};
use laicai_core::{CellId, Currency};
use laicai_flow::{Actor, Tool, capability};
use laicai_seal::archive;
use laicai_wire::Standing;
use laicai_wire::netting::{Members, Netting, Pile, Ruling};
use serde_json::{Value, json};

use crate::market::{Fields, Read, json as read_json};
use crate::past::day;
use crate::{DEMO_NOTARY, LogFile, flag, issuer_public, now, policy, revoked_list, seed};

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let path = flag(args, "--circle").ok_or("which circle? give --circle <file>")?;
    let books_path = flag(args, "--journal").ok_or("which journal? give --journal <path>")?;
    let log_path = flag(args, "--archive").ok_or("which archive? give --archive <path>")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let members = members(&text).map_err(|e| format!("{path}: {e}"))?;
    let asks = Asks::parse(args, &members)?;
    let who = asks.who(args, members.cell())?;
    let rules = policy(args)?;
    let pile = asks
        .debts
        .map(|file| debts(file, &members).map_err(|e| format!("{file}: {e}")))
        .transpose()?;

    let notary = seed(args, "LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let mut netting = Netting::new(members, &notary);
    let mut log = open_log(&mut netting, log_path)?;
    let mut books = open_books(&netting, books_path)?;
    let failed = |e: String| format!("{books_path}: {e}");

    let mut out = BufWriter::new(io::stdout().lock());
    let mut say = |line: Value| {
        writeln!(out, "{line}")
            .and_then(|()| out.flush())
            .map_err(|e| format!("writing answers: {e}"))
    };
    if let Some(pile) = &pile {
        let (batches, new) = netting.owe(books.book(), pile, now()).map_err(failed)?;
        for batch in &batches {
            submit(&mut books, batch).map_err(failed)?;
        }
        say(json!({ "new_debts": new }))?;
    }
    if let (Some(cash), Some(by)) = (&asks.propose, &who) {
        let (number, bytes) = netting.propose(&rules, books.book(), by, cash, now())?;
        log.write(&bytes)?;
        say(netting.summary(number)?)?;
    }
    if let Some((number, party)) = asks.look {
        say(netting.summary(number)?)?;
        for statement in netting.statements(number, party)? {
            say(statement)?;
        }
    }
    if let (Some((number, ruling)), Some(by)) = (asks.decide, &who) {
        let decided = netting.decide(&rules, books.book(), number, ruling, by, now())?;
        // The record first. If the journal does not get it any more, the
        // next run sees to that.
        log.write(&decided.archive)?;
        if let Some(clearing) = decided.outcome? {
            submit(&mut books, &clearing).map_err(failed)?;
        }
        say(netting.summary(number)?)?;
    }
    if asks.show {
        say(netting.show(books.book()).map_err(failed)?)?;
    }
    Ok(())
}

/// What the command line asks for.
struct Asks<'a> {
    debts: Option<&'a str>,
    /// Propose, with this cash.
    propose: Option<BTreeMap<u32, u64>>,
    look: Option<(usize, Option<u32>)>,
    decide: Option<(usize, Ruling)>,
    show: bool,
}

impl<'a> Asks<'a> {
    fn parse(args: &'a [String], members: &Members) -> Read<Asks<'a>> {
        let given = |name: &str| args.iter().any(|a| a == name);
        let count = |name: &str| {
            let wrong = || format!("{name} wants the number of a proposal, from 1");
            let read = |text: &str| text.parse().ok().filter(|n| *n > 0).ok_or_else(wrong);
            match flag(args, name) {
                Some(text) => read(text).map(Some),
                None if given(name) => Err(wrong()),
                None => Ok(None),
            }
        };
        let decide = match (count("--approve")?, count("--decline")?) {
            (Some(_), Some(_)) => return Err("approve or decline, one at a time".into()),
            (Some(number), None) => {
                let date = flag(args, "--date").and_then(day);
                let date = date.ok_or("--approve wants --date <yyyy-mm-dd>, when it counts")?;
                Some((number, Ruling::Approve(date)))
            }
            (None, Some(number)) => Some((number, Ruling::Decline)),
            (None, None) => None,
        };
        let propose = given("--propose");
        if propose && decide.is_some() {
            return Err("whoever proposes a clearing does not decide on it: run them apart".into());
        }
        let cash = match flag(args, "--cash") {
            Some(_) if !propose => return Err("--cash goes with --propose".into()),
            Some(list) => cash(list, members)?,
            None if given("--cash") => return Err("--cash wants <party>=<amount>".into()),
            None => BTreeMap::new(),
        };
        let party = flag(args, "--party")
            .map(|p| party(p, members))
            .transpose()?;
        Ok(Asks {
            debts: flag(args, "--debts"),
            propose: propose.then_some(cash),
            look: count("--look")?.map(|number| (number, party)),
            decide,
            show: given("--show"),
        })
    }

    /// Who is asking, by the capability they give. Whatever is written in
    /// the archive is written in the name of somebody.
    fn who(&self, args: &[String], cell: CellId) -> Read<Option<Actor>> {
        if self.propose.is_none() && self.decide.is_none() {
            return Ok(None);
        }
        let token = flag(args, "--token").ok_or("in whose name? give --token <capability>")?;
        let grant = capability::verify(token, &issuer_public(args)?, now())
            .map_err(|e| format!("--token: {e:?}"))?;
        if let Some(mut list) = revoked_list(args)?
            && list.standing(&grant) != Standing::Good
        {
            return Err("--token: this capability has been taken back".into());
        }
        if grant.cell != cell {
            return Err(format!("--token: it is for cell {}", grant.cell.0));
        }
        if grant.reviews() {
            let (id, cells) = (grant.agent, vec![cell]);
            return Ok(Some(Actor::Human { id, cells }));
        }
        if self.propose.is_some() && !grant.allows(Tool::ProposeBooking) {
            return Err("--token: it does not open `propose_booking`".into());
        }
        let id = grant.agent;
        Ok(Some(Actor::Agent { id, cell }))
    }
}

/// The archive, open to be written on.
struct Archive<'a> {
    file: File,
    path: &'a str,
    /// How long it is, as far as this run knows.
    len: u64,
}

impl Archive<'_> {
    /// When this returns, `bytes` are on the disk.
    fn write(&mut self, bytes: &[u8]) -> Read<()> {
        let failed = |e| format!("{}: {e}", self.path);
        if self.file.metadata().map_err(failed)?.len() != self.len {
            return Err(format!("{}: another run is writing it", self.path));
        }
        self.len += bytes.len() as u64;
        let written = self.file.write_all(bytes);
        written.and_then(|()| self.file.sync_data()).map_err(failed)
    }
}

/// Opens the archive, checks all of it, and gives `netting` its record.
fn open_log<'a>(netting: &mut Netting, path: &'a str) -> Read<Archive<'a>> {
    let found = LogFile::open(path)?;
    let refused = |e| format!("{path}: not a log this notary can continue: {e:?}");
    let keep = archive::recover(&found.bytes, &netting.notary()).map_err(refused)?;
    let entries = netting.resume(&found.bytes[..keep]);
    let entries = entries.map_err(|e| format!("{path}: {e}"))?;
    let file = found.carry_on(keep, entries)?;
    let len = keep as u64;
    Ok(Archive { file, path, len })
}

/// Opens the journal as this circle's, books what was approved and did not
/// get there, and lets in the parties it does not have. Nothing is written
/// to a journal that is not this circle's or does not go with its archive.
fn open_books(netting: &Netting, path: &str) -> Read<DurableBook<FileStorage>> {
    let failed = |e: &dyn std::fmt::Display| format!("{path}: {e}");
    // Looked at on a copy first: opening the file cuts a torn tail off.
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(failed(&e)),
    };
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| failed(&e))?;
    let mut trial = Book::new();
    for command in &found.commands {
        trial.execute(command);
    }
    netting.owns(&trial).map_err(|e| failed(&e))?;
    let unfinished = netting.unfinished(&trial, now()).map_err(|e| failed(&e))?;

    let storage = FileStorage::open(Path::new(path)).map_err(|e| failed(&e))?;
    let (mut books, torn) = DurableBook::open(storage).map_err(|e| failed(&e))?;
    if torn > 0 {
        eprintln!("laicai: {path}: dropped a torn tail of {torn} bytes");
    }
    if let Some(clearing) = &unfinished {
        submit(&mut books, clearing).map_err(|e| failed(&e))?;
        eprintln!("laicai: {path}: booked a clearing approved before the last run ended");
    }
    if let Some(admit) = netting.admit(books.book(), now()) {
        submit(&mut books, &admit).map_err(|e| failed(&e))?;
    }
    Ok(books)
}

/// Writes a command that is known to be one the book accepts.
fn submit(books: &mut DurableBook<FileStorage>, command: &Command) -> Read<()> {
    let reply = books.submit(command).map_err(|e| e.to_string())?;
    if reply == Reply::default() {
        Ok(())
    } else {
        let first = reply.transfer_errors.first();
        Err(format!("the book refused what it should not: {first:?}"))
    }
}

fn members(text: &str) -> Read<Members> {
    let mut file = Fields::of("the circle", read_json(text)?)?;
    if file.number("laicai_circle")? != 1 {
        return Err("`laicai_circle` must be 1, the only version there is".into());
    }
    let code = file.text("currency")?;
    let currency = Currency::from_code(&code)
        .ok_or_else(|| format!("`{code}` is not a currency laicai knows"))?;
    let small = |n: u64| u32::try_from(n).ok().filter(|n| *n > 0);
    let range = || format!("`cell` and ids run from 1 to {}", u32::MAX);
    let cell = small(file.number("cell")?).ok_or_else(range)?;
    let Value::Array(listed) = file.take("parties")? else {
        return Err("`parties` must be a list".into());
    };
    file.done()?;
    let mut names = BTreeMap::new();
    for entry in listed {
        let mut entry = Fields::of("a party", entry)?;
        let id = small(entry.number("id")?).ok_or_else(range)?;
        let name = entry.text("name")?;
        entry.done()?;
        if names.insert(id, name).is_some() {
            return Err(format!("party {id} is listed twice"));
        }
    }
    if names.is_empty() {
        return Err("a circle needs parties".into());
    }
    Ok(Members::new(CellId(cell), currency, names))
}

fn party(text: &str, members: &Members) -> Read<u32> {
    let number = text.trim().parse().ok();
    members.party(number.ok_or_else(|| format!("`{text}` is not the number of a party"))?)
}

/// `3=250.00,5=10.00`
fn cash(list: &str, members: &Members) -> Read<BTreeMap<u32, u64>> {
    let mut cash = BTreeMap::new();
    for offer in list.split(',') {
        let (who, amount) = offer
            .split_once('=')
            .ok_or_else(|| format!("--cash wants <party>=<amount>, got `{offer}`"))?;
        let who = party(who, members)?;
        let mut amount = Fields::of("--cash", json!({ "amount": amount.trim() }))?;
        let amount = amount.money("amount", members.currency())?;
        let amount = u64::try_from(amount).map_err(|_| "--cash: too much")?;
        if cash.insert(who, amount).is_some() {
            return Err(format!("--cash names party {who} twice"));
        }
    }
    Ok(cash)
}

/// Reads a file of debts, one JSON object to a line.
fn debts(path: &str, members: &Members) -> Read<Pile> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut pile = Pile::default();
    let mut add = |line: &str| {
        let mut line = Fields::of("a debt", read_json(line)?)?;
        let number = line.number("debt")?;
        let ends = (line.number("from")?, line.number("to")?);
        let amount = line.money("amount", members.currency())?;
        let since = line.text("since")?;
        let since = day(&since)
            .ok_or_else(|| format!("`since` must be a yyyy-mm-dd date, got `{since}`"))?;
        line.done()?;
        pile.add(members, number, ends, amount, since)
    };
    for (at, line) in text.lines().enumerate() {
        if !line.trim().is_empty() {
            add(line).map_err(|e| format!("line {}: {e}", at + 1))?;
        }
    }
    Ok(pile)
}
