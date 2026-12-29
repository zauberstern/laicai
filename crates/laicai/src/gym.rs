//! `laicai gym`: a training ground for agents, on recorded days.
//!
//! ```text
//! laicai gym build --rows <file> --out <day>   make a day of what a venue published
//! laicai gym serve --day <day> ...             play games over stdin and stdout
//! laicai gym check --record <file> --day ...   play a record again and say how each game ended
//! ```
//!
//! `serve` first writes one line of JSON: the rules, the days, and the
//! names of the numbers an agent sees. After that both sides speak in
//! frames: a length in bytes (four, little-endian) and that many bytes. A
//! request is whole numbers of eight bytes, the first of them saying what
//! is asked ([`ask`]). An answer begins with a zero and goes on in numbers,
//! or begins with a one and goes on in words.
//!
//! With `--record`, every start and every step is written to a file before
//! it is played. A server started again with that file plays it through and
//! goes on from there, and `check` plays it through and says how each game
//! ended. A score therefore needs nobody's word for it: the record, the
//! day's file and laicai are enough.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use laicai_book::journal::open_appendable;
use laicai_core::Digest;
use laicai_core::digest::Domain;
use laicai_market::gym::rebuild::{read, rebuild};
use laicai_market::gym::{ACTION, Day, Fee, Game, GameError, Hall, Pace, Rules, Start, fields};
use serde_json::{Value, json};

use crate::flag;

/// What a request can ask, in its first number.
mod ask {
    /// Start games. How many, and for each: the table, the day, the market,
    /// when, a seed, and each agent's goal. Answered with what the agents at
    /// those tables see.
    pub(super) const START: i64 = 1;
    /// Play a step at every table. The agents' moves, table by table.
    /// Answered with what every agent sees.
    pub(super) const STEP: i64 = 2;
    /// Answered with what every agent sees, zeros where there is no game.
    pub(super) const LOOK: i64 = 3;
    /// Check the books of the game at a table. Answered with the digest of
    /// its book, as four numbers.
    pub(super) const CHECK: i64 = 4;
}

/// The most bytes one request may have.
const MOST: usize = 1 << 26;
/// The most games one server plays at a time.
const MOST_GAMES: u32 = 1 << 16;

/// The flags of `serve` that a value follows.
const SERVES: &[&str] = &[
    "--day",
    "--games",
    "--agents",
    "--steps",
    "--step-ms",
    "--step-acts",
    "--depth",
    "--hold",
    "--taker-fee",
    "--maker-fee",
    "--threads",
    "--record",
];

/// Refuses what nobody reads: a flag there is none of, one given twice, one
/// without its value, a value without a flag. A misspelt fee would
/// otherwise be no fee. A value follows each of `valued`, none follows
/// `bare`, and `--day` may be given as often as there are days.
fn only(args: &[String], valued: &[&str], bare: &[&str]) -> Result<(), String> {
    let mut rest = args.iter().map(String::as_str);
    let mut seen = Vec::new();
    while let Some(name) = rest.next() {
        if valued.contains(&name) {
            rest.next()
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("{name} wants a value"))?;
        } else if !bare.contains(&name) {
            let known = [valued, bare].concat().join(", ");
            return Err(format!("`{name}` means nothing here; there is {known}"));
        }
        if name != "--day" && seen.contains(&name) {
            return Err(format!("{name} is given twice"));
        }
        seen.push(name);
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("build") => build(&args[1..]),
        Some("serve") => serve(&args[1..]),
        Some("check") => check(&args[1..]),
        _ => Err("say `gym build`, `gym serve` or `gym check`".into()),
    }
}

fn number(args: &[String], name: &str, otherwise: u32) -> Result<u32, String> {
    match flag(args, name) {
        None => Ok(otherwise),
        Some(text) => text.parse().map_err(|_| {
            format!(
                "{name} wants a whole number up to {}, got `{text}`",
                u32::MAX
            )
        }),
    }
}

fn build(args: &[String]) -> Result<(), String> {
    only(args, &["--rows", "--out", "--cap", "--tick"], &[])?;
    let rows = flag(args, "--rows").ok_or("which rows? give --rows <file>")?;
    let out = flag(args, "--out").ok_or("where to? give --out <file>")?;
    let (cap, tick) = (number(args, "--cap", 1000)?, number(args, "--tick", 10)?);
    let bytes = std::fs::read(rows).map_err(|e| format!("{rows}: {e}"))?;
    let sources = read(&bytes).map_err(|e| format!("{rows}: {e}"))?;
    drop(bytes);
    let (day, fitted) = rebuild(cap, tick, &sources).map_err(|e| format!("{rows}: {e}"))?;
    std::fs::write(out, day.to_bytes()).map_err(|e| format!("{out}: {e}"))?;
    let said = json!({
        "digest": day.digest().to_hex(),
        "markets": day.listings().len(),
        "rows": fitted.rows,
        "orders_waited": fitted.rests,
        "orders_traded": fitted.takes,
        "cancelled": fitted.cancels,
        "cancelled_across": fitted.across,
        "heard": fitted.heard,
        "traded": fitted.traded,
        "traded_with_nobody": fitted.unmet,
        "traded_at_a_better_price": fitted.better,
        "rows_left_out": fitted.unplaced,
    });
    println!("{said}");
    Ok(())
}

/// Every file named after a `--day`.
fn days(args: &[String]) -> Result<Vec<Day>, String> {
    let named = args.windows(2).filter(|w| w[0] == "--day").map(|w| &w[1]);
    let days: Result<Vec<Day>, String> = named
        .map(|path| {
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            Day::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))
        })
        .collect();
    let days = days?;
    if days.is_empty() {
        return Err("which day? give --day <file>, once or more".into());
    }
    Ok(days)
}

fn rules(args: &[String]) -> Result<Rules, String> {
    let given = |name| args.iter().any(|a| a == name);
    let pace = match (given("--step-ms"), given("--step-acts")) {
        (true, true) => return Err("a step is --step-ms or --step-acts long, not both".into()),
        (_, true) => Pace::Acts(number(args, "--step-acts", 0)?),
        _ => Pace::Millis(number(args, "--step-ms", 1000)?),
    };
    let rules = Rules {
        agents: number(args, "--agents", 1)?,
        pace,
        steps: number(args, "--steps", 300)?,
        depth: number(args, "--depth", 5)?,
        hold: number(args, "--hold", 50_000)?,
        fee: Fee {
            taker: number(args, "--taker-fee", 0)?,
            maker: number(args, "--maker-fee", 0)?,
            curved: given("--fee-curved"),
        },
    };
    if rules.sound() {
        Ok(rules)
    } else {
        Err(GameError::Rules.to_string())
    }
}

/// The rules and the days, as the first line of a record has them.
fn heading(rules: &Rules, games: usize, days: &[Day]) -> Value {
    let (pace, length) = match rules.pace {
        Pace::Millis(n) => ("ms", n),
        Pace::Acts(n) => ("acts", n),
    };
    json!({
        "laicai_gym": 1,
        "games": games,
        "agents": rules.agents,
        "step": length,
        "step_in": pace,
        "steps": rules.steps,
        "depth": rules.depth,
        "hold": rules.hold,
        "taker_fee": rules.fee.taker,
        "maker_fee": rules.fee.maker,
        "fee_curved": rules.fee.curved,
        "days": days.iter().map(|d| d.digest().to_hex()).collect::<Vec<_>>(),
    })
}

/// Reads a heading back: the rules and how many games.
fn headed(line: &Value) -> Option<(Rules, usize)> {
    let small = |name: &str| u32::try_from(line.get(name)?.as_u64()?).ok();
    if small("laicai_gym")? != 1 {
        return None;
    }
    let pace = match line.get("step_in")?.as_str()? {
        "ms" => Pace::Millis(small("step")?),
        "acts" => Pace::Acts(small("step")?),
        _ => return None,
    };
    let rules = Rules {
        agents: small("agents")?,
        pace,
        steps: small("steps")?,
        depth: small("depth")?,
        hold: small("hold")?,
        fee: Fee {
            taker: small("taker_fee")?,
            maker: small("maker_fee")?,
            curved: line.get("fee_curved")?.as_bool()?,
        },
    };
    let games = small("games").filter(|n| (1..=MOST_GAMES).contains(n))?;
    Some((rules, usize::try_from(games).ok()?))
}

/// The whole numbers in a request.
fn words(bytes: &[u8]) -> Result<Vec<i64>, String> {
    let (words, rest) = bytes.as_chunks();
    if !rest.is_empty() || words.is_empty() {
        return Err("a request is whole numbers of eight bytes, at least one".into());
    }
    Ok(words.iter().map(|w| i64::from_le_bytes(*w)).collect())
}

/// Does what a request asks, and says what the agents then see.
fn answer(hall: &mut Hall, words: &[i64]) -> Result<Vec<i64>, String> {
    let agents = usize::try_from(hall.rules().agents).map_err(|e| e.to_string())?;
    let sees = hall.rules().sees() * agents;
    let told = |(table, e): (usize, GameError)| format!("table {table}: {e}");
    let mut out = vec![0];
    match *words {
        [ask::START, ref rest @ ..] => {
            let starts = starts(rest, agents)?;
            let tables: Vec<usize> = starts.iter().map(|s| s.0).collect();
            hall.start(starts).map_err(told)?;
            hall.see(tables, &mut out);
        }
        [ask::STEP, ref moves @ ..] => {
            hall.step(moves.to_vec()).map_err(told)?;
            hall.see(0..hall.games(), &mut out);
        }
        [ask::LOOK] => {
            for table in 0..hall.games() {
                let from = out.len();
                hall.see([table], &mut out);
                out.resize(from + sees, 0);
            }
        }
        [ask::CHECK, table] => {
            let table = usize::try_from(table).map_err(|_| "no such table")?;
            let found = hall.look(table, |g| g.check().map(|()| g.digest()));
            let digest = found
                .ok_or("there is no game at that table")?
                .map_err(|e| format!("the books of table {table} are wrong: {e:?}"))?;
            out.extend(
                digest
                    .0
                    .as_chunks()
                    .0
                    .iter()
                    .map(|w| i64::from_le_bytes(*w)),
            );
        }
        _ => return Err("not a request this server knows".into()),
    }
    Ok(out)
}

fn starts(words: &[i64], agents: usize) -> Result<Vec<(usize, usize, Start)>, String> {
    let wrong = "a start is a count, and for each game a table, a day, a market, a time, \
                 a seed and a goal for each agent";
    let (count, rest) = words.split_first().ok_or(wrong)?;
    let each = 5 + agents;
    if usize::try_from(*count)
        .ok()
        .and_then(|n| n.checked_mul(each))
        != Some(rest.len())
    {
        return Err(wrong.into());
    }
    let index = |n: i64| usize::try_from(n).map_err(|_| wrong.to_owned());
    rest.chunks_exact(each)
        .map(|w| {
            let start = Start {
                listing: index(w[2])?,
                at: u32::try_from(w[3]).map_err(|_| wrong)?,
                seed: w[4].cast_unsigned(),
                goals: w[5..].to_vec(),
            };
            Ok((index(w[0])?, index(w[1])?, start))
        })
        .collect()
}

/// A record: a line of heading, and then frames, each a length, the same
/// length with every bit turned over, a request, and a digest over it and
/// everything before it.
///
/// The length is there twice so that a changed one is known for what it is.
/// It would otherwise look like the end of a record cut short, and what
/// comes after it would be dropped.
struct Record {
    file: File,
    chain: Digest,
    /// How long the file is, if nobody else writes to it.
    long: u64,
}

/// A record as it was found.
struct Found {
    heading: Value,
    requests: Vec<Vec<u8>>,
    chain: Digest,
    /// How much of the file that is. What comes after was cut short.
    good: usize,
}

fn chained(chain: Digest, request: &[u8]) -> Digest {
    Domain::GymRecord.hash_parts(&[&chain.0, request])
}

/// A frame read: the request, the chain after it, and what follows.
type Frame<'a> = (&'a [u8], Digest, &'a [u8]);

/// One frame, if there is a whole one.
fn frame(rest: &[u8], chain: Digest) -> Result<Option<Frame<'_>>, String> {
    let Some((length, after)) = rest.split_first_chunk() else {
        return Ok(None);
    };
    let Some((again, after)) = after.split_first_chunk() else {
        return Ok(None);
    };
    let length = u32::from_le_bytes(*length);
    if length != !u32::from_le_bytes(*again) {
        return Err("its length has been changed".into());
    }
    let length = usize::try_from(length).map_err(|e| e.to_string())?;
    let Some((request, after)) = after.split_at_checked(length) else {
        return Ok(None);
    };
    let Some((digest, after)) = after.split_first_chunk() else {
        return Ok(None);
    };
    let next = chained(chain, request);
    if next.0 != *digest {
        return Err("its digest does not fit it and what comes before".into());
    }
    Ok(Some((request, next, after)))
}

/// Reads a record. Only its last request may be cut short, as it is when a
/// server is killed while writing; anything else that does not fit is
/// damage, and is refused.
fn find(bytes: &[u8]) -> Result<Found, String> {
    let not = "not a record of games";
    let end = bytes.iter().position(|b| *b == b'\n').ok_or(not)?;
    let line = &bytes[..end];
    let mut found = Found {
        heading: serde_json::from_slice(line).map_err(|_| not)?,
        requests: Vec::new(),
        chain: chained(Digest::default(), line),
        good: end + 1,
    };
    let mut rest = &bytes[end + 1..];
    let damaged = |n: usize, e| format!("request {n} is damaged: {e}");
    while let Some((request, chain, after)) =
        frame(rest, found.chain).map_err(|e| damaged(found.requests.len() + 1, e))?
    {
        rest = after;
        found.good = bytes.len() - rest.len();
        found.chain = chain;
        found.requests.push(request.to_vec());
    }
    Ok(found)
}

impl Record {
    /// Opens a record and plays what is in it. Returns how many requests
    /// that was.
    fn open(path: &str, heading: &Value, hall: &mut Hall) -> Result<(Record, usize), String> {
        let failed = |e: io::Error| format!("{path}: {e}");
        let mut file = open_appendable(Path::new(path)).map_err(failed)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(failed)?;
        let line = heading.to_string();
        // Nothing yet, or a first line that was cut short.
        if line.as_bytes().starts_with(&bytes) {
            file.set_len(0).map_err(failed)?;
            file.write_all(format!("{line}\n").as_bytes())
                .map_err(failed)?;
            let chain = chained(Digest::default(), line.as_bytes());
            let long = size(line.len() + 1);
            return Ok((Record { file, chain, long }, 0));
        }
        let found = find(&bytes).map_err(|e| format!("{path}: {e}"))?;
        if found.heading != *heading {
            return Err(format!(
                "{path}: this record was made with other rules or other days"
            ));
        }
        if found.good < bytes.len() {
            eprintln!(
                "{path}: dropped {} bytes at the end that are not a whole request",
                bytes.len() - found.good
            );
            file.set_len(size(found.good)).map_err(failed)?;
        }
        for request in &found.requests {
            // What was refused then is refused again, and changes the same.
            let _ = answer(hall, &words(request)?);
        }
        let (chain, long) = (found.chain, size(found.good));
        Ok((Record { file, chain, long }, found.requests.len()))
    }

    /// Writes a request down, unless somebody else has written to the file
    /// since: two servers with one record would each spoil the other's.
    fn add(&mut self, request: &[u8]) -> io::Result<()> {
        if self.file.metadata()?.len() != self.long {
            return Err(io::Error::other("somebody else is writing to it"));
        }
        self.chain = chained(self.chain, request);
        let length = u32::try_from(request.len()).map_err(io::Error::other)?;
        let mut frame = Vec::with_capacity(40 + request.len());
        frame.extend_from_slice(&length.to_le_bytes());
        frame.extend_from_slice(&(!length).to_le_bytes());
        frame.extend_from_slice(request);
        frame.extend_from_slice(&self.chain.0);
        self.long += size(frame.len());
        self.file.write_all(&frame)?;
        // Both may have looked before either wrote. Then the record is
        // spoilt, and neither goes on as if it were not.
        if self.file.metadata()?.len() == self.long {
            Ok(())
        } else {
            Err(io::Error::other("somebody else has written to it"))
        }
    }
}

fn size(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

fn threads(args: &[String]) -> Result<usize, String> {
    let there = std::thread::available_parallelism().map_or(1, usize::from);
    let there = u32::try_from(there).unwrap_or(1);
    usize::try_from(number(args, "--threads", there)?.clamp(1, 1024)).map_err(|e| e.to_string())
}

fn serve(args: &[String]) -> Result<(), String> {
    only(args, SERVES, &["--fee-curved"])?;
    let rules = rules(args)?;
    let games = number(args, "--games", 1)?;
    if games == 0 || games > MOST_GAMES {
        return Err(format!("--games runs from 1 to {MOST_GAMES}"));
    }
    let games = usize::try_from(games).map_err(|e| e.to_string())?;
    let threads = threads(args)?;
    let mut hall = Hall::new(days(args)?, rules, games, threads).map_err(|e| e.to_string())?;
    let mut hello = heading(&rules, games, hall.days());
    let mut record = None;
    let mut resumed = 0;
    if let Some(path) = flag(args, "--record") {
        let (opened, played) = Record::open(path, &hello, &mut hall)?;
        (record, resumed) = (Some(opened), played);
    }
    let day = |d: &Day| {
        let markets = d.listings().iter().map(|l| {
            json!({
                "name": l.name,
                "opened": l.base + u64::from(l.opens),
                "opens": l.opens,
                "closes": l.closes,
                "acts": l.acts.len(),
            })
        });
        json!({
            "digest": d.digest().to_hex(),
            "cap": d.cap(),
            "tick": d.tick(),
            "markets": markets.collect::<Vec<_>>(),
        })
    };
    hello["days"] = hall.days().iter().map(day).collect();
    hello["move"] = json!(ACTION);
    hello["sees"] = json!(fields(rules.depth));
    hello["resumed"] = json!(resumed);

    let mut out = BufWriter::new(io::stdout().lock());
    let mut requests = BufReader::new(io::stdin().lock());
    let gone = |e: io::Error| format!("writing answers: {e}");
    writeln!(out, "{hello}")
        .and_then(|()| out.flush())
        .map_err(gone)?;
    while let Some(request) = next(&mut requests)? {
        let done = words(&request).and_then(|words| {
            if let (Some(record), Some(&(ask::START | ask::STEP))) = (&mut record, words.first()) {
                // Not an answer to the asker: a server that cannot keep the
                // record it was told to keep does not go on.
                record.add(&request).map_err(|e| format!("\0{e}"))?;
            }
            answer(&mut hall, &words)
        });
        let mut reply = Vec::new();
        match done {
            Ok(words) => reply.extend(words.iter().flat_map(|w| w.to_le_bytes())),
            Err(e) if e.starts_with('\0') => {
                return Err(format!("writing the record: {}", &e[1..]));
            }
            Err(e) => {
                reply.extend(1i64.to_le_bytes());
                reply.extend(e.as_bytes());
            }
        }
        let length = u32::try_from(reply.len()).map_err(|_| "an answer too long to send")?;
        out.write_all(&length.to_le_bytes())
            .and_then(|()| out.write_all(&reply))
            .and_then(|()| out.flush())
            .map_err(gone)?;
    }
    Ok(())
}

/// The next request, or nothing if the asker has hung up.
fn next(from: &mut impl Read) -> Result<Option<Vec<u8>>, String> {
    let mut length = [0; 4];
    match from.read_exact(&mut length) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(format!("reading requests: {e}")),
    }
    let length = usize::try_from(u32::from_le_bytes(length)).map_err(|e| e.to_string())?;
    if length > MOST {
        return Err(format!("a request of {length} bytes is longer than {MOST}"));
    }
    let mut request = vec![0; length];
    from.read_exact(&mut request)
        .map_err(|e| format!("reading requests: {e}"))?;
    Ok(Some(request))
}

fn check(args: &[String]) -> Result<(), String> {
    only(args, &["--record", "--day", "--threads"], &[])?;
    let path = flag(args, "--record").ok_or("which record? give --record <file>")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let found = find(&bytes).map_err(|e| format!("{path}: {e}"))?;
    if found.good < bytes.len() {
        return Err(format!(
            "{path}: the last {} bytes are not a whole request",
            bytes.len() - found.good
        ));
    }
    let wrong = || format!("{path}: its first line is not one laicai writes");
    let (rules, games) = headed(&found.heading).ok_or_else(wrong)?;
    let days = days(args)?;
    if heading(&rules, games, &days) != found.heading {
        return Err(format!(
            "{path}: it was not made with these days, in this sequence"
        ));
    }
    let mut hall = Hall::new(days, rules, games, threads(args)?).map_err(|e| e.to_string())?;
    let mut out = BufWriter::new(io::stdout().lock());
    let (mut started, mut ended, mut refused) = (0, 0u64, 0u64);
    for request in &found.requests {
        let words = words(request)?;
        let done = answer(&mut hall, &words);
        refused += u64::from(done.is_err());
        match *words {
            [ask::START, count, ..] if done.is_ok() => {
                started += count;
                continue;
            }
            [ask::STEP, ..] if done.is_ok() => {}
            _ => continue,
        }
        for table in 0..hall.games() {
            let day = hall.day(table).map(Day::digest).unwrap_or_default();
            let end = |g: &Game| g.over().then(|| ending(table, day, g));
            let Some(Some(line)) = hall.look(table, end) else {
                continue;
            };
            ended += 1;
            writeln!(out, "{}", line?).map_err(|e| format!("writing answers: {e}"))?;
        }
    }
    // Whoever started more games than ended has not shown how the rest went.
    let said = json!({
        "requests": found.requests.len(),
        "refused": refused,
        "started": started,
        "ended": ended,
    });
    writeln!(out, "{said}")
        .and_then(|()| out.flush())
        .map_err(|e| format!("writing answers: {e}"))
}

/// How a game ended, once its books have been checked.
fn ending(table: usize, day: Digest, game: &Game) -> Result<Value, String> {
    game.check()
        .map_err(|e| format!("the books of table {table} are wrong: {e:?}"))?;
    let start = game.start();
    Ok(json!({
        "table": table,
        "day": day.to_hex(),
        "market": start.listing,
        "at": start.at,
        "seed": start.seed,
        "goals": start.goals,
        "twice_worth": game.scores(),
        "state": game.digest().to_hex(),
    }))
}
