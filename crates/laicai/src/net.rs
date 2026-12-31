//! `laicai net`: debts that run in loops, cancelled with nobody paying.
//!
//! What the parties owe each other is in a journal, and who proposed and
//! approved a clearing in a signed archive beside it. An agent's capability
//! proposes, a person's approves. The approval is in the archive before the
//! clearing is in the journal, so a run that died in between is finished by
//! the next.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, ErrorKind, Read as _, Seek, SeekFrom, Write};
use std::path::Path;

use laicai_book::{Book, Command, FileStorage, Journal, MemStorage, Reply};
use laicai_core::{CellId, Currency};
use laicai_flow::{Actor, Tool, capability};
use laicai_seal::archive;
use laicai_wire::Standing;
use laicai_wire::fields::{Fields, Read, day, json as read_json};
use laicai_wire::netting::{Choice, Members, Netting, Pile, Ruling};
use serde_json::{Value, json};

use crate::args::{Args, DEMO_NOTARY, now, read_text};
use crate::disk::LogFile;
use crate::revoked::List;
use crate::serve::{policy, revoked_list};
use crate::token::issuer_public;

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let path = args
        .flag("--circle")
        .ok_or("which circle? give --circle <file>")?;
    let books_path = args
        .flag("--journal")
        .ok_or("which journal? give --journal <path>")?;
    let log_path = args
        .flag("--archive")
        .ok_or("which archive? give --archive <path>")?;
    let text = read_text(path)?;
    let members = members(&text).map_err(|e| format!("{path}: {e}"))?;
    let asks = Asks::parse(args, &members)?;
    let mut revoked = revoked_list(args)?;
    let who = asks.who(args, revoked.as_mut(), members.cell())?;
    let rules = policy(args)?;
    let pile = asks
        .debts
        .map(|file| debts(file, &members).map_err(|e| format!("{file}: {e}")))
        .transpose()?;

    let notary = args.seed("LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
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
        let (batches, new) = netting.owe(&books.book, pile, now()).map_err(failed)?;
        books.submit(&batches).map_err(failed)?;
        say(json!({ "new_debts": new }))?;
    }
    if let (Some(choice), Some(by)) = (&asks.propose, &who) {
        let (number, bytes) = netting.propose(&rules, &books.book, by, choice, now())?;
        log.write(&bytes)?;
        say(netting.summary(number)?)?;
    }
    if let (Some(party), Some(by)) = (asks.close_out, &who) {
        let (number, bytes) = netting.close_out(&rules, &books.book, by, party, now())?;
        log.write(&bytes)?;
        say(netting.summary(number)?)?;
    }
    if let Some((number, party)) = asks.look {
        // A line for one party is one that can be handed to it, so nothing
        // about the whole circle goes with it.
        if party.is_none() {
            say(netting.summary(number)?)?;
        }
        for statement in netting.statements(number, party)? {
            say(statement)?;
        }
    }
    if let (Some((number, ruling)), Some(by)) = (asks.decide, &who) {
        let decided = netting.decide(&rules, &books.book, number, ruling, by, now())?;
        books.untouched().map_err(failed)?;
        // The record first. If the journal does not get it any more, the
        // next run sees to that.
        log.write(&decided.archive)?;
        if let Some(clearing) = decided.outcome? {
            books.submit(&[clearing]).map_err(failed)?;
            // A large clearing is several chains, each fair by itself.
            while let Some(next) = netting.unfinished(&books.book, now()).map_err(failed)? {
                books.submit(&[next]).map_err(failed)?;
            }
        }
        say(netting.summary(number)?)?;
    }
    if asks.settle {
        for line in netting.settle(&books.book).map_err(failed)? {
            say(line)?;
        }
    }
    if let Some(party) = asks.if_fails {
        say(netting
            .if_fails(&books.book, party, &asks.cash)
            .map_err(failed)?)?;
    }
    if asks.cash_helps {
        for line in netting
            .cash_helps(&books.book, &asks.cash, asks.lend)
            .map_err(failed)?
        {
            say(line)?;
        }
    }
    if asks.show {
        say(netting.show(&books.book).map_err(failed)?)?;
    }
    Ok(())
}

/// What the command line asks for.
struct Asks<'a> {
    debts: Option<&'a str>,
    /// Propose this one of those that cancel the most.
    propose: Option<Choice>,
    /// Cash that parties have.
    cash: BTreeMap<u32, u64>,
    /// Propose to close out this party.
    close_out: Option<u32>,
    look: Option<(usize, Option<u32>)>,
    decide: Option<(usize, Ruling)>,
    settle: bool,
    if_fails: Option<u32>,
    cash_helps: bool,
    lend: Option<u64>,
    show: bool,
}

impl<'a> Asks<'a> {
    fn parse(args: &'a Args, members: &Members) -> Read<Asks<'a>> {
        let given = |name: &str| args.given(name);
        let count = |name: &str| {
            let wrong = || format!("{name} wants the number of a proposal, from 1");
            let read = |text: &str| text.parse().ok().filter(|n| *n > 0).ok_or_else(wrong);
            match args.flag(name) {
                Some(text) => read(text).map(Some),
                None => Ok(None),
            }
        };
        let decide = match (count("--approve")?, count("--decline")?) {
            (Some(_), Some(_)) => return Err("approve or decline, one at a time".into()),
            (Some(number), None) => {
                let date = args
                    .day("--date")?
                    .ok_or("--approve wants --date <yyyy-mm-dd>, when it counts")?;
                Some((number, Ruling::Approve(date)))
            }
            (None, Some(number)) => Some((number, Ruling::Decline)),
            (None, None) => None,
        };
        let close_out = args
            .flag("--close-out")
            .map(|p| party(p, members))
            .transpose()?;
        let propose = given("--propose");
        if (propose || close_out.is_some()) && decide.is_some() {
            return Err("whoever proposes a clearing does not decide on it: run them apart".into());
        }
        let cash = match args.flag("--cash") {
            Some(list) => cash(list, members)?,
            None => BTreeMap::new(),
        };
        let named = |name: &str| args.flag(name).map(|p| party(p, members)).transpose();
        let (one, if_fails) = (named("--party")?, named("--if-fails")?);
        Ok(Asks {
            debts: args.flag("--debts"),
            propose: propose.then(|| {
                if given("--oldest-first") {
                    Choice::OldestFirst
                } else {
                    Choice::Cash(cash.clone())
                }
            }),
            cash,
            close_out,
            look: count("--look")?.map(|number| (number, one)),
            decide,
            settle: given("--settle"),
            if_fails,
            cash_helps: given("--cash-helps"),
            lend: args
                .flag("--lend")
                .map(|sum| amount("--lend", sum, members))
                .transpose()?,
            show: given("--show"),
        })
    }

    /// Who is asking, by the capability they give. Whatever is written in
    /// the archive is written in the name of somebody.
    fn who(&self, args: &Args, revoked: Option<&mut List>, cell: CellId) -> Read<Option<Actor>> {
        let proposes = self.propose.is_some() || self.close_out.is_some();
        if !proposes && self.decide.is_none() {
            return Ok(None);
        }
        let token = args
            .flag("--token")
            .ok_or("in whose name? give --token <capability>")?;
        let grant = capability::verify(token, &issuer_public(args)?, now())
            .map_err(|e| format!("--token: {e}"))?;
        if let Some(list) = revoked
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
        if proposes && !grant.allows(Tool::ProposeBooking) {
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
    let refused = |e| format!("{path}: not a log this notary can continue: {e}");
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
fn open_books<'a>(netting: &Netting, path: &'a str) -> Read<Books<'a>> {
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
    // Asked before the file is opened to write, so that a journal that is
    // not this record's stays as it was.
    let unfinished = netting.unfinished(&trial, now()).map_err(|e| failed(&e))?;

    let storage = FileStorage::open(Path::new(path)).map_err(|e| failed(&e))?;
    let (journal, found) = Journal::open(storage).map_err(|e| failed(&e))?;
    if found.torn_bytes > 0 {
        let torn = found.torn_bytes;
        eprintln!("laicai: {path}: dropped {torn} bytes that a crash left half written");
    }
    let mut books = Books {
        path,
        journal,
        book: trial,
    };
    let mut next = unfinished;
    let resumed = next.is_some();
    while let Some(chain) = next {
        books.submit(&[chain]).map_err(|e| failed(&e))?;
        next = netting
            .unfinished(&books.book, now())
            .map_err(|e| failed(&e))?;
    }
    if resumed {
        eprintln!("laicai: {path}: finished a clearing approved before the last run ended");
    }
    let admit = netting.admit(&books.book, now());
    books.submit(&admit).map_err(|e| failed(&e))?;
    Ok(books)
}

/// The journal, and the book it comes to.
struct Books<'a> {
    path: &'a str,
    journal: Journal<FileStorage>,
    book: Book,
}

impl Books<'_> {
    /// Writes commands that the book is known to accept, all of them or,
    /// after a crash, none.
    fn submit(&mut self, commands: &[Command]) -> Read<()> {
        self.untouched()?;
        let kept = self.journal.append_all(commands);
        kept.map_err(|e| e.to_string())?;
        for command in commands {
            let reply = self.book.execute(command);
            if reply != Reply::default() {
                let first = reply.transfer_errors.first();
                return Err(format!("the book refused what it should not: {first:?}"));
            }
        }
        Ok(())
    }

    /// Whether the journal still ends where this run believes it does. Two
    /// runs at once would write over each other.
    fn untouched(&self) -> Read<()> {
        let mut file = File::open(self.path).map_err(|e| e.to_string())?;
        let mut next = Vec::new();
        file.seek(SeekFrom::Start(self.journal.mark().offset))
            .and_then(|_| file.take(64).read_to_end(&mut next))
            .map_err(|e| e.to_string())?;
        // What nobody has written to is not there, or is zeros.
        if next.iter().all(|b| *b == 0) {
            Ok(())
        } else {
            Err("another run is writing it".into())
        }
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
        if cash
            .insert(who, self::amount("--cash", amount, members)?)
            .is_some()
        {
            return Err(format!("--cash names party {who} twice"));
        }
    }
    Ok(cash)
}

/// A sum of the circle's money behind a flag.
fn amount(flag: &str, said: &str, members: &Members) -> Read<u64> {
    let mut sum = Fields::of(flag, json!({ "amount": said.trim() }))?;
    let sum = sum.money("amount", members.currency())?;
    u64::try_from(sum).map_err(|_| format!("{flag}: too much"))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The first of two runs has both files from before it reads either
    /// until it ends, so the second cannot decide on what is about to change.
    #[test]
    fn of_two_runs_at_once_the_second_does_not_begin() {
        let dir = std::env::temp_dir().join(format!("laicai-net-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (log, books) = (dir.join("archive"), dir.join("journal"));
        let (log, books) = (log.to_str().unwrap(), books.to_str().unwrap());
        let members = || {
            let names = BTreeMap::from([(1, "one".into()), (2, "two".into())]);
            Members::new(CellId(1), Currency::EUR, names)
        };
        let netting = || Netting::new(members(), &[7; 32]);

        let mut kept = open_log(&mut netting(), log).unwrap();
        let held = open_log(&mut netting(), log).map(|_| ());
        assert!(held.unwrap_err().contains("run one at a time"));
        let mut first = open_books(&netting(), books).unwrap();
        let held = open_books(&netting(), books).map(|_| ());
        assert!(held.unwrap_err().contains("run one at a time"));

        // Whoever does not ask is noticed when this run comes to write.
        assert_eq!(kept.write(b"entries"), Ok(()));
        std::fs::write(log, b"entries and more").unwrap();
        assert!(kept.write(b"entries").is_err());
        let mut pile = Pile::default();
        pile.add(&members(), 1, (1, 2), 5, 20_261_201).unwrap();
        let (debts, _) = netting().owe(&first.book, &pile, 9).unwrap();
        let mut bytes = std::fs::read(books).unwrap();
        let end = usize::try_from(first.journal.mark().offset).unwrap();
        bytes.truncate(end);
        bytes.extend(b"a frame");
        std::fs::write(books, bytes).unwrap();
        assert!(first.submit(&debts).is_err());
    }
}
