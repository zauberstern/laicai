//! `laicai`: the command line.
//!
//! ```text
//! laicai demo                       a guided tour of a fictional office
//! laicai token --cell 1 --ttl 3600  sign a capability for an agent
//! laicai serve --token <lcap1...>   serve MCP on stdin/stdout
//! laicai serve --listen <addr>      serve MCP over HTTP to many agents
//! laicai sim --seeds 1000           run the deterministic simulator
//! laicai verify-log <archive> --notary <hex>
//! laicai check-journal <journal>    replay a journal and digest its book
//! laicai check-office <file>        read an office file and say what is in it
//! laicai follow --to <directory>    keep a checked copy of a journal and archive
//! laicai proxy --pins <file> -- <server>   stand in front of another MCP server
//! ```
//!
//! Arguments are parsed by hand: a dozen subcommands do not need a framework,
//! and every dependency is one more thing to audit in a tool that guards
//! money.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Book, Command, FileStorage, Journal, Mark, MemStorage, journal};
use laicai_flow::{Grant, Issuer, Policy, Tool, capability};
use laicai_seal::witness::Refused;
use laicai_seal::{SignedHead, Witness, archive};
use laicai_sim::fixture;
use laicai_wire::gateway::last_position;
use laicai_wire::restart::{History, RestartError, restart};
use laicai_wire::{Gateway, Host, Hub, Keys, World, office};

mod demo;
mod follow;
mod listen;
mod load;
mod proxy;

const USAGE: &str = "\
laicai: a deterministic gateway between AI agents and books of account

usage:
  laicai demo
  laicai token --cell <id> [--tools nav,exposure,...] [--ttl <seconds>] [--agent <name>]
  laicai token --cell <id> --reviewer <login> [--ttl <seconds>]
  laicai serve --token <capability> [--office <file>] [--archive <path>] [--journal <path>]
  laicai serve --listen <address:port> [--office <file>] [--archive <path>] [--journal <path>]
               [--behind-proxy]
  laicai serve ... --history <dir>   keep settled history on disk, to start fast and hold less in memory
  laicai serve ... --adopt-journal   take a restored journal as it is, and say so in the log
  laicai sim [--seeds <n> | --seed <n>] [--ticks <n>]
  laicai attacks
  laicai load --target <address:port> --token <capability> [--connections <n>] [--seconds <n>] [--tool <name>]
  laicai verify-log <archive> --notary <hex public key>
  laicai witness <archive> --notary <hex public key> --state <path>
  laicai check-journal <journal> [--archive <path> --notary <hex public key>]
  laicai check-office <file>
  laicai follow --to <directory> [--journal <path>] [--archive <path> --notary <hex public key>]
                [--every <seconds>]
  laicai proxy --pin -- <server command>
  laicai proxy --pins <file> [--archive <path>] [--sensitive <file>] -- <server command>

keys come from LAICAI_ISSUER_SEED, LAICAI_NOTARY_SEED and, for serve,
LAICAI_PSEUDONYM_SEED; a witness signs with LAICAI_WITNESS_SEED
(64 hex digits each).
`--demo-keys` uses fixed, public test keys instead; never in production.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("demo") => demo::run(),
        Some("token") => token(&args[1..]),
        Some("serve") => serve(&args[1..]),
        Some("sim") => sim(&args[1..]),
        Some("attacks") => attacks(),
        Some("load") => load(&args[1..]),
        Some("verify-log") => verify_log(&args[1..]),
        Some("witness") => witness(&args[1..]),
        Some("check-journal") => check_journal(&args[1..]),
        Some("check-office") => check_office(&args[1..]),
        Some("follow") => follow(&args[1..]),
        Some("proxy") => proxy::run(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            print!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("laicai: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The value after `--name`, if present.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn number(args: &[String], name: &str, default: u64) -> Result<u64, String> {
    flag(args, name).map_or(Ok(default), |v| {
        v.parse()
            .map_err(|_| format!("{name} wants a number, got `{v}`"))
    })
}

fn seed(args: &[String], var: &str, demo: [u8; 32]) -> Result<[u8; 32], String> {
    if args.iter().any(|a| a == "--demo-keys") {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            eprintln!("laicai: using public demo keys; anything signed now proves nothing");
        });
        return Ok(demo);
    }
    let hex = std::env::var(var)
        .map_err(|_| format!("{var} is not set (or pass --demo-keys to experiment)"))?;
    laicai_core::hex::decode(hex.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| format!("{var} must be 64 hex digits"))
}

const DEMO_ISSUER: [u8; 32] = [0x11; 32];
const DEMO_NOTARY: [u8; 32] = [0x22; 32];
const DEMO_PSEUDONYMS: [u8; 32] = [0x33; 32];

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn token(args: &[String]) -> Result<(), String> {
    let issuer = Issuer::from_seed(&seed(args, "LAICAI_ISSUER_SEED", DEMO_ISSUER)?);
    let cell = laicai_core::CellId(
        u32::try_from(number(args, "--cell", 0)?).map_err(|_| "--cell is too large")?,
    );
    if cell.0 == 0 {
        return Err("--cell is required".into());
    }
    let tools: Vec<Tool> = match flag(args, "--tools") {
        None => Tool::ALL.to_vec(),
        Some(list) => list
            .split(',')
            .map(|n| Tool::from_name(n.trim()).ok_or_else(|| format!("no tool named `{n}`")))
            .collect::<Result<_, _>>()?,
    };
    let ttl = number(args, "--ttl", 3600)?;
    if let Some(login) = flag(args, "--reviewer") {
        // A person's token: it decides what agents proposed and opens no
        // tool. The nonce keeps two issued in the same second apart.
        let grant = Grant::reviewer(login, cell, now().saturating_add(ttl), now());
        println!("{}", issuer.issue(&grant));
        return Ok(());
    }
    let grant = Grant::new(
        flag(args, "--agent").unwrap_or("agent"),
        cell,
        &tools,
        now().saturating_add(ttl),
        now(),
    );
    println!("{}", issuer.issue(&grant));
    Ok(())
}

fn serve(args: &[String]) -> Result<(), String> {
    let issuer = Issuer::from_seed(&seed(args, "LAICAI_ISSUER_SEED", DEMO_ISSUER)?);
    let notary = seed(args, "LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let pseudonyms = seed(args, "LAICAI_PSEUDONYM_SEED", DEMO_PSEUDONYMS)?;
    let keys = Keys { notary, pseudonyms };
    if let Some(address) = flag(args, "--listen") {
        return listen(args, address, &issuer, &keys);
    }
    let token = flag(args, "--token").ok_or("--token or --listen is required")?;
    let grant = capability::verify(token, &issuer.public(), now())
        .map_err(|e| format!("capability refused: {e:?}"))?;
    let (world, setup, whose) = office(args)?;
    eprintln!(
        "laicai: serving cell {} to `{}` from {whose}",
        grant.cell.0, grant.agent
    );
    let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
    let mut disk = Disk::open(args, &setup, &mut gateway)?;
    if disk.archive.is_some() {
        eprintln!(
            "laicai: archiving every answer; notary {}",
            laicai_core::hex::encode(gateway.notary().as_bytes())
        );
    }
    let stdin = io::stdin().lock();
    let stdout = BufWriter::new(io::stdout().lock());
    gateway
        .serve(stdin, stdout, &mut disk)
        .map_err(|e| format!("i/o: {e}"))
}

/// The office to serve, the commands that opened its book, and what to
/// call it in the log: the file `--office` names, or failing that the
/// fictional one.
fn office(args: &[String]) -> Result<(World, Vec<Command>, String), String> {
    let Some(path) = flag(args, "--office") else {
        let (world, setup) = fixture::office();
        return Ok((world, setup, "the fictional demo office".to_owned()));
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let (world, setup) = office::load(&text).map_err(|e| format!("{path}: {e}"))?;
    Ok((world, setup, format!("the office in {path}")))
}

/// Serves many agents over HTTP, each with its own capability as a
/// bearer token.
fn listen(args: &[String], address: &str, issuer: &Issuer, keys: &Keys) -> Result<(), String> {
    let listener = TcpListener::bind(address).map_err(|e| format!("{address}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    // This speaks plain HTTP, and a bearer token in plain HTTP belongs to
    // whoever is listening on the wire. Off the loopback, something in
    // front must be terminating TLS, and the operator has to say so.
    if !bound.ip().is_loopback() && !args.iter().any(|a| a == "--behind-proxy") {
        return Err(format!(
            "{bound} is not a loopback address. laicai does not speak TLS itself: put a \
             TLS-terminating proxy in front and pass --behind-proxy to confirm it is there"
        ));
    }
    let (world, setup, whose) = office(args)?;
    let mut hub = Hub::new(world, Policy::shipped(), keys, issuer.public());
    let disk = Disk::open(args, &setup, hub.gateway())?;
    eprintln!(
        "laicai: serving {whose} on http://{bound}/mcp; notary {}",
        laicai_core::hex::encode(hub.gateway().notary().as_bytes())
    );
    listen::run(&listener, hub, disk)
}

/// An archive as it was found.
struct LogFile<'a> {
    path: &'a str,
    file: File,
    bytes: Vec<u8>,
}

impl<'a> LogFile<'a> {
    fn open(path: &'a str) -> Result<LogFile<'a>, String> {
        let read = || {
            let mut file = journal::open_appendable(path.as_ref())?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(LogFile { path, file, bytes })
        };
        read().map_err(|e: io::Error| format!("{path}: {e}"))
    }

    /// Cuts off what no head covers, for a log of `entries` to be written
    /// on after its first `keep` bytes.
    fn carry_on(self, keep: usize, entries: u64) -> Result<File, String> {
        let path = self.path;
        let torn = self.bytes.len() - keep;
        if torn > 0 {
            eprintln!("laicai: {path}: dropping {torn} bytes written after the last signed head");
            self.file
                .set_len(keep as u64)
                .and_then(|()| self.file.sync_all())
                .map_err(|e| format!("{path}: {e}"))?;
        }
        if entries > 0 {
            eprintln!("laicai: {path}: continuing a log of {entries} entries");
        }
        Ok(self.file)
    }
}

/// Where the records go. Nothing is answered until `persist` has returned.
struct Disk {
    archive: Option<File>,
    journal: Option<Journal<FileStorage>>,
}

impl Disk {
    /// Opens what `--archive` and `--journal` name, brings the gateway up to
    /// what they record and holds the two to each other. New files start a
    /// new history; existing ones are checked in full and carried on, less
    /// whatever a crash left behind that nobody was told about.
    fn open(args: &[String], setup: &[Command], gateway: &mut Gateway) -> Result<Disk, String> {
        let adopt = args.iter().any(|a| a == "--adopt-journal");
        let (log, books) = (flag(args, "--archive"), flag(args, "--journal"));
        let archive = log.map(LogFile::open).transpose()?;
        let storage = books
            .map(|path| FileStorage::open(path.as_ref()).map_err(|e| format!("{path}: {e}")))
            .transpose()?;
        let bytes = archive.as_ref().map(|log| log.bytes.as_slice());
        let past = flag(args, "--history");
        if past.is_some() && books.is_none() {
            return Err("--history is built from a journal: give --journal too".into());
        }
        let history = past
            .map(|path| match FileDisk::open(path.as_ref()) {
                Ok(disk) => Ok(History {
                    disk: Arc::new(disk),
                    sizes: Sizes::default(),
                }),
                Err(e) => Err(format!("{path}: {e}")),
            })
            .transpose()?;
        let resumed = restart(gateway, setup, bytes, storage, history, adopt).map_err(|e| {
            let path = match e {
                RestartError::Log(_) | RestartError::JournalMissing { .. } => log,
                RestartError::Journal(_) | RestartError::OtherBooks => books,
                RestartError::History(_) => past,
            };
            format!("{}: {e}", path.unwrap_or_default())
        })?;
        if resumed.rebuilt {
            eprintln!(
                "laicai: {}: the log does not name this history, so it was built again from \
                 the journal",
                past.unwrap_or_default()
            );
        }
        let archive = archive
            .map(|log| log.carry_on(resumed.archive_len, resumed.entries))
            .transpose()?;
        if resumed.dropped > 0 {
            eprintln!(
                "laicai: {}: dropped {} commands the log does not vouch for; nobody was told \
                 of them, and the log now says so",
                books.unwrap_or_default(),
                resumed.dropped
            );
        }
        let mut disk = Disk {
            archive,
            journal: resumed.journal,
        };
        disk.persist(&gateway.take_archive(), &[])
            .map_err(|e| format!("{}: {e}", log.unwrap_or_default()))?;
        Ok(disk)
    }
}

impl Host for Disk {
    fn now(&mut self) -> u64 {
        now()
    }

    fn mark(&self) -> Option<Mark> {
        self.journal.as_ref().map(Journal::mark)
    }

    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> io::Result<()> {
        if let Some(journal) = &mut self.journal {
            journal
                .append_all(commands)
                .map_err(|e| io::Error::other(format!("journal: {e:?}")))?;
        }
        if let Some(file) = &mut self.archive
            && !archive.is_empty()
        {
            file.write_all(archive)?;
            file.sync_data()?;
        }
        Ok(())
    }
}

fn sim(args: &[String]) -> Result<(), String> {
    let ticks = number(args, "--ticks", 500)?;
    let seeds: Vec<u64> = match flag(args, "--seed") {
        Some(s) => vec![s.parse().map_err(|_| "--seed wants a number")?],
        None => (0..number(args, "--seeds", 100)?).collect(),
    };
    let mut out = io::stdout().lock();
    let mut failed = 0;
    let (mut calls, mut faults) = (0, 0);
    // A seed is a world of its own, so each core can have one. What is
    // printed does not depend on how many there are.
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let outcomes = seeds.chunks(cores).flat_map(|some| {
        std::thread::scope(|scope| {
            let running: Vec<_> = some
                .iter()
                .map(|&s| scope.spawn(move || laicai_sim::run(s, ticks)))
                .collect();
            running
                .into_iter()
                .map(|run| run.join().expect("a panic in the simulator is a finding"))
                .collect::<Vec<_>>()
        })
    });
    for o in outcomes {
        let s = o.seed;
        calls += o.calls;
        faults += o.faults;
        for (tick, what) in &o.violations {
            failed += 1;
            let _ = writeln!(out, "seed {s} tick {tick}: {what}");
        }
    }
    let _ = writeln!(
        out,
        "{} seeds, {ticks} ticks each, {calls} tool calls, {faults} disk faults, {failed} violations",
        seeds.len()
    );
    if failed > 0 {
        Err("replay a seed with `laicai sim --seed <n>`".into())
    } else {
        Ok(())
    }
}

fn load(args: &[String]) -> Result<(), String> {
    let tool = flag(args, "--tool").unwrap_or("nav");
    if Tool::from_name(tool).is_none() {
        return Err(format!("no tool named `{tool}`"));
    }
    load::run(
        flag(args, "--target").ok_or("--target is required")?,
        flag(args, "--token").ok_or("--token is required")?,
        number(args, "--connections", 8)?.max(1),
        number(args, "--seconds", 5)?.max(1),
        tool,
    )
}

/// Mounts every attack on the board and says how each one ended.
fn attacks() -> Result<(), String> {
    let mut out = io::stdout().lock();
    let mut through = 0;
    for attack in laicai_sim::attacks::BOARD {
        let (verdict, detail) = match (attack.mount)() {
            Ok(defence) => ("held", defence.to_owned()),
            Err(how) => {
                through += 1;
                ("GOT THROUGH", how)
            }
        };
        let _ = writeln!(
            out,
            "{verdict:<11}  {:<26}  {}\n{:>13}{detail}",
            attack.class, attack.attempt, ""
        );
    }
    let total = laicai_sim::attacks::BOARD.len();
    let _ = writeln!(out, "\n{} of {total} attacks stopped", total - through);
    if through > 0 {
        Err("an attack got through".into())
    } else {
        Ok(())
    }
}

/// The archive path and the notary's public key from the command line.
fn archive_and_notary(args: &[String]) -> Result<(&str, ed25519_dalek::VerifyingKey), String> {
    let path = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or("which archive?")?;
    Ok((path, notary_key(args)?))
}

fn notary_key(args: &[String]) -> Result<ed25519_dalek::VerifyingKey, String> {
    let key = flag(args, "--notary").ok_or("--notary is required")?;
    let key: [u8; 32] = laicai_core::hex::decode(key)
        .and_then(|b| b.try_into().ok())
        .ok_or("--notary must be 64 hex digits")?;
    Ok(ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|_| "not an ed25519 public key")?)
}

fn follow(args: &[String]) -> Result<(), String> {
    let to = flag(args, "--to").ok_or("--to names the directory the copy is kept in")?;
    let journal = flag(args, "--journal");
    let log = flag(args, "--archive")
        .map(|path| notary_key(args).map(|key| (path, key)))
        .transpose()?;
    if journal.is_none() && log.is_none() {
        return Err("follow what? give --journal, --archive, or both".into());
    }
    let every = flag(args, "--every")
        .map(|_| number(args, "--every", 0))
        .transpose()?;
    follow::run(journal, log, to, every)
}

/// A second party checks an archive against the head it remembers from
/// last time, and countersigns the new head only if history merely grew.
/// The state file holds one line, the last head accepted; it is the
/// witness's whole memory, and worth anchoring somewhere the operator of
/// the log cannot reach.
fn witness(args: &[String]) -> Result<(), String> {
    let (path, notary) = archive_and_notary(args)?;
    let state = flag(args, "--state").ok_or("--state is required")?;
    let secret = seed(args, "LAICAI_WITNESS_SEED", [0x77; 32])?;
    let remembered = match std::fs::read_to_string(state) {
        Ok(line) => Some(
            SignedHead::from_line(&line).ok_or_else(|| format!("{state}: not a laicai head"))?,
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{state}: {e}")),
    };
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let (audit, tree) = archive::replay(&bytes, &notary).map_err(|e| format!("{path}: {e:?}"))?;
    let head = audit
        .last
        .ok_or_else(|| format!("{path}: no signed head to witness"))?;
    let proof = remembered
        .and_then(|seen| tree.consistency(seen.head.size, head.head.size).ok())
        .unwrap_or_default();

    let mut witness = Witness::new(&secret, notary, remembered);
    match witness.observe(head, &proof) {
        Ok(cosigned) => {
            std::fs::write(state, format!("{}\n", head.to_line()))
                .map_err(|e| format!("{state}: {e}"))?;
            println!("{}", head.to_line());
            println!(
                "cosigned by {} {}",
                laicai_core::hex::encode(&cosigned.witness),
                laicai_core::hex::encode(&cosigned.signature)
            );
            Ok(())
        }
        Err(Refused::NotFromTheNotary) => Err(format!("{path}: head not signed by this notary")),
        Err(Refused::Contradiction(evidence)) => Err(format!(
            "{path}: this log does not extend the one witnessed before.\n\
             Both heads below carry the notary's signature. Keep them: together\n\
             they prove the log was rewritten.\n  {}\n  {}",
            evidence.earlier.to_line(),
            evidence.later.to_line()
        )),
    }
}

fn verify_log(args: &[String]) -> Result<(), String> {
    let (path, key) = archive_and_notary(args)?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let audit = archive::audit(&bytes, &key).map_err(|e| format!("{path}: {e:?}"))?;
    println!(
        "{path}: {} entries, {} signed heads, all consistent",
        audit.entries, audit.heads
    );
    if let Some(h) = audit.last {
        println!("last head: size {} root {}", h.head.size, h.head.root);
    }
    Ok(())
}

/// Replays a journal without touching it, checks the book it rebuilds,
/// and prints that book's digest. Two copies of a journal are the same
/// books when the digests agree, which is how a backup is checked. Given
/// the signed log as well, it holds the journal to what the log vouches
/// for; without it, a journal that lost its end cannot be told from one
/// that never had it, and the output says so.
fn check_journal(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("which journal?")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let vouched = flag(args, "--archive")
        .map(|log| {
            let key = notary_key(args)?;
            let bytes = std::fs::read(log).map_err(|e| format!("{log}: {e}"))?;
            archive::recover(&bytes, &key)
                .and_then(|kept| archive::audit(&bytes[..kept], &key).map(|_| kept))
                .map_err(|e| format!("{log}: {e:?}"))
                .and_then(|kept| {
                    last_position(&bytes[..kept])
                        .ok_or_else(|| format!("{log}: this log vouches for no journal"))
                })
        })
        .transpose()?;
    // The journal is opened on a copy in memory: opening the file itself
    // would cut a torn tail off, and a checker should change nothing.
    let storage = MemStorage { bytes };
    let (_, found) = match vouched {
        Some(position) => Journal::open_vouched(storage, position),
        None => Journal::open(storage),
    }
    .map_err(|e| format!("{path}: {e}"))?;
    let mut book = Book::new();
    for command in &found.commands {
        book.execute(command);
    }
    book.check()
        .map_err(|broken| format!("{path}: replays to a book that does not hold: {broken:?}"))?;
    println!(
        "{path}: {} commands, {} accounts, {} postings, every invariant holds",
        found.commands.len(),
        book.accounts().count(),
        book.postings().len()
    );
    if found.torn_bytes > 0 {
        println!(
            "a torn tail of {} bytes follows the last whole command; it was never \
             acknowledged, and the next `serve` on this journal will drop it",
            found.torn_bytes
        );
    }
    if !found.unvouched.is_empty() {
        println!(
            "{} more commands follow that the log does not vouch for; they were never \
             acknowledged, and the next `serve` on both files will drop them",
            found.unvouched.len()
        );
    }
    match vouched {
        Some(position) => println!(
            "the signed log vouches for all {} commands",
            position.commands
        ),
        None => println!(
            "checked on its own: give --archive and --notary to learn whether its end is missing"
        ),
    }
    println!("state {}", book.digest().to_hex());
    Ok(())
}

fn check_office(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("which office file?")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let (world, setup) = office::load(&text).map_err(|e| format!("{path}: {e}"))?;
    let book = world.book.memory();
    book.check()
        .map_err(|broken| format!("{path}: opens a book that does not hold: {broken:?}"))?;
    println!(
        "{path}: {} clients, {} instruments, {} issuers; the book opens with {} commands, \
         {} accounts and {} postings, and every invariant holds",
        world.clients.len(),
        world.instruments.len(),
        world.issuers.len(),
        setup.len(),
        book.accounts().count(),
        book.postings().len()
    );
    println!("state {}", book.digest().to_hex());
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use laicai_book::store::disk::MemDisk;

    use super::*;

    /// The host the server really runs on has to say where its journal is.
    /// One that did not kept all of a day in memory until the next restart.
    #[test]
    fn a_running_server_moves_its_history_to_the_disk() {
        let dir = std::env::temp_dir().join(format!("laicai-moves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (world, setup) = fixture::office();
        let keys = Keys {
            notary: DEMO_NOTARY,
            pseudonyms: DEMO_PSEUDONYMS,
        };
        let grant = Grant::new("copilot", fixture::ADLER, &Tool::ALL, u64::MAX, 1);
        let mut gateway = Gateway::new(world, grant, Policy::shipped(), &keys);
        let history = History {
            disk: std::sync::Arc::new(MemDisk::default()),
            sizes: Sizes {
                stretch: 2,
                fanout: 2,
                cache: 8,
                threads: false,
            },
        };
        let journal = FileStorage::open(&dir.join("books.journal")).unwrap();
        let resumed = restart(
            &mut gateway,
            &setup,
            None,
            Some(journal),
            Some(history),
            false,
        )
        .unwrap();
        let mut disk = Disk {
            archive: None,
            journal: resumed.journal,
        };
        let begun = gateway.books().published();

        let fee = r#"{"kind":"fee","currency":"EUR","amount":"1.00","effective":"2026-06-02"}"#;
        let mut asked = String::new();
        for id in 7..27 {
            writeln!(
                asked,
                r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"propose_booking","arguments":{{"id":{id},"reading":{fee},"second_reading":{fee}}}}}}}"#
            )
            .unwrap();
        }
        let mut told = Vec::new();
        gateway
            .serve(asked.as_bytes(), &mut told, &mut disk)
            .unwrap();
        assert!(String::from_utf8(told).unwrap().contains("reserved"));
        assert!(gateway.books().published().is_some());
        assert_ne!(gateway.books().published(), begun);
        let _ = std::fs::remove_dir_all(dir);
    }
}
