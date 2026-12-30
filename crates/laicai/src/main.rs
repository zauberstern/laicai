//! `laicai`: the command line.
//!
//! ```text
//! laicai demo                       a guided tour of a fictional office
//! laicai token --cell 1 --ttl 3600  sign a capability for an agent
//! laicai issuer-key                 the public half of the key that signs them
//! laicai revoke --revoked <file>    take a capability back
//! laicai policy                     print the shipped access rules
//! laicai check-policy <file>        read a policy and say who may do what
//! laicai serve --token <lcap1...>   serve MCP on stdin/stdout
//! laicai serve --listen <addr>      serve MCP over HTTP to many agents, with
//!                                   other vendors' servers behind it if asked
//! laicai sim --seeds 1000           run the deterministic simulator
//! laicai verify-log <archive> --notary <hex>
//! laicai read-log <archive> --notary <hex>  who asked what, and was told what
//! laicai check-journal <journal>    replay a journal and digest its book
//! laicai balance <journal>          one account, without reading the rest
//! laicai report --journal <file>    a client's balances on a day, as known then
//! laicai reproduce <archive>        ask an archived question again, and compare
//! laicai check-office <file>        read an office file and say what is in it
//! laicai owners --office <file>     who controls each entity, and who owns much of it
//! laicai leans --office <file>      how much of a portfolio goes through each fund
//! laicai follow --to <directory>    keep a checked copy of a journal and archive
//! laicai recheck <pack> --trust <file>     work a net asset value out again
//! laicai gym serve --day <file>    let agents train among a recorded day's orders
//! laicai proxy --pins <file> -- <server>   stand in front of another MCP server
//! laicai shapes --payments <file>   the loops, spreads and gatherings payments complete
//! laicai trace --from <account>      how much of the money can have come from there
//! laicai groups --payments <file>   accounts that keep each other busy, and go-betweens
//! laicai pair --statement <file> --book <file>   which line is which
//! laicai fund <file>                which account pays which bill, for the least cost
//! laicai net --circle <file>        cancel debts that run in loops
//! laicai pay --house <file>         a payment house: settled at once, or together with others
//! laicai sign-orders                orders for it, signed by who gives them
//! laicai order-key                  the public half of the key that signs them
//! laicai lag --tape <file>          whether a slow market could have been caught
//! laicai replay --tape <file>       what a strategy's account would have come to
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

use ed25519_dalek::VerifyingKey;
use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Book, Command, FileStorage, Journal, Mark, MemStorage, journal};
use laicai_flow::capability::OTHER_SERVERS;
use laicai_flow::{Action, Actor, Circumstances, Grant, Issuer, Policy, Tool, capability};
use laicai_seal::witness::Refused;
use laicai_seal::{SignedHead, Witness, archive};
use laicai_sim::fixture;
use laicai_wire::gateway::last_position;
use laicai_wire::restart::{History, RestartError, restart};
use laicai_wire::{Gateway, Host, Hub, Keys, Standing, World, office};

mod agree;
mod balance;
mod child;
mod demo;
mod feed;
mod flags;
mod follow;
mod fund;
mod groups;
mod gym;
mod holdings;
mod inbox;
mod lag;
mod listen;
mod load;
mod market;
mod net;
mod pair;
mod past;
mod pattern;
mod pay;
mod proxy;
mod queue;
mod read;
mod recheck;
mod replay;
mod revoked;
mod servers;
mod shapes;
mod sso;
mod trace;
mod watched;

const USAGE: &str = "\
laicai: a deterministic gateway between AI agents and books of account

usage:
  laicai demo
  laicai token --cell <id> [--tools nav,exposure,...,servers] [--ttl <seconds>] [--agent <name>]
  laicai token --cell <id> --reviewer <login> [--ttl <seconds>]
  laicai issuer-key                  the public half of the key that signs them
  laicai revoke --revoked <file> (--token <capability or id> | --holder <name>)
  laicai policy
  laicai check-policy <file>
  laicai serve --token <capability> [--office <file>] [--archive <path>] [--journal <path>]
               [--policy <file>] [--revoked <file>] [--inbox <dir>]
  laicai serve --listen <address:port> [--behind-proxy] [--sso <file>] [--servers <file>]
               [and any of the above but --token]
  laicai serve ... --history <dir>   keep settled history on disk, to start fast and hold less in memory
  laicai serve ... --adopt-journal   take a restored journal as it is, and say so in the log
  laicai serve ... --replicas <address:port[@group],...> [--group <name>] [--agree majority|group|all]
               [--agree-within <seconds>]   answer only once enough machines hold the record
  laicai sim [--seeds <n> | --seed <n>] [--ticks <n>]
  laicai attacks
  laicai load --target <address:port> --token <capability> [--connections <n>] [--seconds <n>] [--tool <name>]
               [--per-second <n>]
               how long answers take. With --per-second requests are due at that rate and measured from
               when they were due, as they would be if nobody waited for anybody
  laicai verify-log <archive> --notary <hex public key>
  laicai read-log <archive> --notary <hex public key> [--agent <name>] [--cell <id>] [--tool <name>]
  laicai witness <archive> --notary <hex public key> --state <path>
  laicai check-journal <journal> [--archive <path> --notary <hex public key>]
  laicai balance <journal> --account <id> [--history <dir>]
  laicai report --journal <path> (--cell <id> | --every-client) [--office <file>]
                [--on <yyyy-mm-dd>] [--known-at <yyyy-mm-dd | seconds>]
  laicai reproduce <archive> --entry <n> --notary <hex public key> --journal <path>
                [--office <file>] [--cell <id> --tool <name> [--arguments <json>]]
  laicai check-office <file>
  laicai owners --office <file>      who controls each entity, and who owns a quarter of it or more
  laicai leans --office <file> [--cell <id>] [--journal <path>] [--archive <path> --notary <hex public key>]
               how much of each client's securities goes through each fund, at any depth
  laicai follow --to <directory> [--journal <path>] [--archive <path> --notary <hex public key>]
                [--every <seconds>]
  laicai replica --to <directory> [--listen <address>]   without an address: say what it holds
  laicai sign <document>
  laicai pack --claim <file> <signed document>...
  laicai recheck <pack> --trust <file>
  laicai proxy --pin -- <server command>
  laicai proxy --pins <file> [--archive <path>] [--sensitive <file>] [--agent <name>] -- <server command>
  laicai market --venue <file> --journal <path> [--orders <file>] [--date <yyyy-mm-dd>] [--book]
               [--writers <n>]
               orders are read one JSON object to a line, from the file or from standard input.
               For several instruments give --venue and --journal once for each, in the same
               sequence, and `instrument` on every line
  laicai gym build --rows <file> --out <day> [--cap <price>] [--tick <price>]
  laicai gym serve --day <file> [--day <file> ...] [--games <n>] [--agents <n>] [--steps <n>]
               [--step-ms <n> | --step-acts <n>] [--depth <n>] [--hold <size>] [--taker-fee <millionths>]
               [--maker-fee <millionths>] [--fee-curved] [--threads <n>] [--record <file>]
  laicai gym check --record <file> --day <file> [--day <file> ...]
  laicai net --circle <file> --journal <path> --archive <path> [--debts <file>] [--show]
               [--propose --token <capability> [--cash <party>=<amount>,... | --oldest-first]]
               [--close-out <party> --token <capability>]
               [--settle] [--if-fails <id> [--cash <party>=<amount>,...]]
               [--look <n> [--party <id>]] [--policy <file>]
               [--approve <n> --date <yyyy-mm-dd> | --decline <n>, --token <reviewer's>] [--revoked <file>]
               debts are read one JSON object to a line; a clearing once approved is booked to its end.
               --close-out sets off only what one party and each other owe each other.
               --settle says how few payments would do for all that is open, and --if-fails who
               could not pay any more if one party did not
  laicai pay --house <file> --journal <path> [--orders <file> [--from <line>]] [--show] [--figures [--on <yyyy-mm-dd>]]
               [--statements <file>]
               orders are read one JSON object to a line, from the file or from standard input; with
               --show, --figures or --statements only from a file.
               --statements writes, for every party, a signed proof that its balance is in the total
  laicai pay --house <file> --plan <orders>   how a day of payments goes with less money and with more
               where the house file has keys, every order has to be signed
  laicai sign-orders --house <file> --by <party | house> --number <first> [--orders <file>]
               orders in, signed ones out, one to a line; the numbers of a signer only rise
  laicai order-key [--by <party | house>]
               the public half of the key that signs them; `--by` is for the demo's keys
  laicai verify-balance <statement> --notary <hex public key>
  laicai shapes [--payments <file>] [--within <seconds>] [--spread-within <seconds>] [--longest-loop <n>]
               [--steps <n>] [--figures | --timed <n>]
               which loops, spreads and gatherings each payment completes among those before it
  laicai shapes --pattern <file> [--payments <file>] [--steps <n>]
               which figures of payments the office drew itself each one completes
  laicai trace --from <account>,... [--to <account>] [--payments <file>] [--opening <file>]
               the least and the most of what one account received that can have come from others,
               with what proves it; without --to, everybody their money can have reached
  laicai groups [--payments <file>] [--least <n>] [--apart <n>]
               accounts that each deal with so many others of their group, and those without
               which two sides of at least so many accounts have nothing between them
  laicai pair --statement <file> --book <file> [--days <n>]
               which line of a bank's statement is which of a book, one or several, and which
               pairs could as well have been others
  laicai fund <file>
               which account pays which bill and what has to be moved first, for the least cost;
               or which bills cannot all be paid, and by how much
  laicai lag --tape <file> [--tape <file> ...] [--after <ms>,<ms>,...] [--move <basis points>]
               [--round <seconds>] [--most <shares>] [--taker-fee <millionths>] [--reverts <millionths>] [--json]
               whether orders matched so long after each move of one market would have caught
               another before it answered, on recorded days; nothing is sent anywhere
  laicai replay --tape <file> [--tape <file> ...] [--purse <dollars>] [--fee <millionths>]
               [--margin <millionths>] [--worst] [--journal <path>] [--json]
               what a strategy's account would have come to on recorded days, kept in a book
               that closes it when the margin is not there; nothing is sent anywhere

capabilities are signed with LAICAI_ISSUER_SEED, wherever `token` is run;
serve checks them with LAICAI_ISSUER_PUBLIC, which `issuer-key` prints, and
signs its log with LAICAI_NOTARY_SEED and pseudonyms with
LAICAI_PSEUDONYM_SEED, which `reproduce` needs too for transactions. A
witness signs with LAICAI_WITNESS_SEED, `sign` with LAICAI_SIGNER_SEED and
`sign-orders` with LAICAI_ORDER_SEED (64 hex digits each).
`--demo-keys` uses fixed, public test keys instead; never in production.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("laicai: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str);
    if let Some(command) = command {
        let rest = &args[1..];
        // What comes after `--` is another program's.
        let mut ours = rest.iter().take_while(|a| *a != "--");
        if ours.any(|a| a == "--help" || a == "-h")
            && let Some(help) = flags::help(USAGE, command)
        {
            print!("{help}");
            return Ok(());
        }
        if let Some(takes) = flags::of(command) {
            takes.check(rest).map_err(|e| {
                format!("{command}: {e}\n`laicai {command} --help` says how it is used")
            })?;
        }
    }
    match command {
        Some("demo") => demo::run(),
        Some("token") => token(&args[1..]),
        Some("issuer-key") => issuer_key(&args[1..]),
        Some("revoke") => revoked::run(&args[1..]),
        Some("policy") => {
            print!("{}", Policy::shipped_rules());
            Ok(())
        }
        Some("check-policy") => check_policy(&args[1..]),
        Some("serve") => serve(&args[1..]),
        Some("sim") => sim(&args[1..]),
        Some("attacks") => attacks(),
        Some("load") => load(&args[1..]),
        Some("verify-log") => verify_log(&args[1..]),
        Some("read-log") => read::run(&args[1..]),
        Some("witness") => witness(&args[1..]),
        Some("check-journal") => check_journal(&args[1..]),
        Some("balance") => balance::run(&args[1..]),
        Some("report") => past::report(&args[1..]),
        Some("reproduce") => past::reproduce(&args[1..]),
        Some("check-office") => check_office(&args[1..]),
        Some("follow") => follow(&args[1..]),
        Some("replica") => replica(&args[1..]),
        Some("sign") => recheck::sign(&args[1..]),
        Some("pack") => recheck::pack(&args[1..]),
        Some("recheck") => recheck::run(&args[1..]),
        Some("proxy") => proxy::run(&args[1..]),
        Some("gym") => gym::run(&args[1..]),
        Some("market") => market::run(&args[1..]),
        Some("shapes") => shapes::run(&args[1..]),
        Some("owners") => holdings::owned(&args[1..]),
        Some("leans") => holdings::leaning(&args[1..]),
        Some("trace") => trace::run(&args[1..]),
        Some("groups") => groups::run(&args[1..]),
        Some("pair") => pair::run(&args[1..]),
        Some("fund") => fund::run(&args[1..]),
        Some("net") => net::run(&args[1..]),
        Some("pay") => pay::run(&args[1..]),
        Some("sign-orders") => pay::sign(&args[1..]),
        Some("order-key") => pay::order_key(&args[1..]),
        Some("verify-balance") => pay::verify(&args[1..]),
        Some("lag") => lag::run(&args[1..]),
        Some("replay") => replay::run(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            print!("{USAGE}");
            Ok(())
        }
        Some("-V" | "--version" | "version") => {
            println!("laicai {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => Err(format!(
            "there is no command `{other}`; `laicai help` lists them"
        )),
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
const DEMO_ORDERS: [u8; 32] = [0x55; 32];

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
            .filter(|n| n.trim() != OTHER_SERVERS)
            .map(|n| Tool::from_name(n.trim()).ok_or_else(|| format!("no tool named `{n}`")))
            .collect::<Result<_, _>>()?,
    };
    let ttl = number(args, "--ttl", 3600)?;
    if let Some(login) = flag(args, "--reviewer") {
        // A person's token: it decides what agents proposed and opens no
        // tool.
        hand_over(
            &issuer,
            &Grant::reviewer(login, cell, now().saturating_add(ttl), nonce()),
        );
        return Ok(());
    }
    let grant = Grant::new(
        flag(args, "--agent").unwrap_or("agent"),
        cell,
        &tools,
        now().saturating_add(ttl),
        nonce(),
    );
    let named = flag(args, "--tools").unwrap_or_default().split(',');
    let grant = if named.map(str::trim).any(|n| n == OTHER_SERVERS) {
        grant.with_servers()
    } else {
        grant
    };
    hand_over(&issuer, &grant);
    Ok(())
}

/// Prints the token, and beside it what it is revoked by.
fn hand_over(issuer: &Issuer, grant: &Grant) {
    println!("{}", issuer.issue(grant));
    eprintln!("laicai: to take it back, revoke token {}", grant.id());
}

/// A number no other grant has, so that each can be revoked alone. It need
/// not be secret: the signature is what cannot be guessed.
fn nonce() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let digest = laicai_core::Domain::Capability
        .hash_parts(&[&since.to_le_bytes(), &std::process::id().to_le_bytes()]);
    digest
        .0
        .iter()
        .take(8)
        .fold(0, |n, b| n << 8 | u64::from(*b))
}

fn issuer_key(args: &[String]) -> Result<(), String> {
    let issuer = Issuer::from_seed(&seed(args, "LAICAI_ISSUER_SEED", DEMO_ISSUER)?);
    println!("{}", laicai_core::hex::encode(issuer.public().as_bytes()));
    Ok(())
}

/// The key `serve` checks capabilities with. The seed that signs them has
/// no business where agents connect: whoever took over that process could
/// make themselves a capability for anything.
fn issuer_public(args: &[String]) -> Result<VerifyingKey, String> {
    if args.iter().any(|a| a == "--demo-keys") {
        let demo = seed(args, "LAICAI_ISSUER_SEED", DEMO_ISSUER)?;
        return Ok(Issuer::from_seed(&demo).public());
    }
    if std::env::var_os("LAICAI_ISSUER_SEED").is_some() {
        return Err(
            "LAICAI_ISSUER_SEED is set here, and a server must not hold it: it signs \
             capabilities. Give the server LAICAI_ISSUER_PUBLIC, which `laicai issuer-key` \
             prints, and keep the seed where `laicai token` is run"
                .into(),
        );
    }
    let hex = std::env::var("LAICAI_ISSUER_PUBLIC").map_err(|_| {
        "LAICAI_ISSUER_PUBLIC is not set; `laicai issuer-key` prints it (or pass --demo-keys to \
         experiment)"
    })?;
    public_key(&hex).map_err(|e| format!("LAICAI_ISSUER_PUBLIC: {e}"))
}

fn public_key(hex: &str) -> Result<VerifyingKey, String> {
    let bytes: [u8; 32] = laicai_core::hex::decode(hex.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or("must be 64 hex digits")?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "not an ed25519 public key".into())
}

/// The rules to serve by: the file `--policy` names, or the shipped ones.
fn policy(args: &[String]) -> Result<Policy, String> {
    let Some(path) = flag(args, "--policy") else {
        return Ok(Policy::shipped());
    };
    read_policy(path)
}

fn read_policy(path: &str) -> Result<Policy, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Policy::with_rules(&text).map_err(|e| format!("{path}: {e}"))
}

/// Reads a policy as `serve` would and says what comes of it for an agent
/// and for an adviser of the client in question.
fn check_policy(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("which policy file?")?;
    let policy = read_policy(path)?;
    let cell = laicai_core::CellId(1);
    let agent = Actor::Agent {
        id: "an agent".into(),
        cell,
    };
    let adviser = Actor::Human {
        id: "an adviser".into(),
        cells: vec![cell],
    };
    let proposed = Circumstances {
        proposer: Some(agent.clone()),
        ..Circumstances::default()
    };
    println!("{:<18}{:<8}adviser", "", "agent");
    for action in Action::ALL {
        let may = |who: &Actor| {
            if policy.decide(who, action, cell, &proposed).allowed {
                "yes"
            } else {
                "no"
            }
        };
        println!("{:<18}{:<8}{}", action.name(), may(&agent), may(&adviser));
    }
    println!(
        "\nfor a client of their own; a rule that names one agent, person or client may say \
         otherwise for them. nobody reaches another's."
    );
    Ok(())
}

fn serve(args: &[String]) -> Result<(), String> {
    let issuer = issuer_public(args)?;
    let notary = seed(args, "LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let pseudonyms = seed(args, "LAICAI_PSEUDONYM_SEED", DEMO_PSEUDONYMS)?;
    let keys = Keys { notary, pseudonyms };
    if let Some(address) = flag(args, "--listen") {
        return listen(args, address, &issuer, &keys);
    }
    let token = flag(args, "--token").ok_or("--token or --listen is required")?;
    let grant = capability::verify(token, &issuer, now())
        .map_err(|e| format!("capability refused: {e}"))?;
    let (world, setup, whose) = office(args)?;
    eprintln!(
        "laicai: serving cell {} to `{}` from {whose}",
        grant.cell.0, grant.agent
    );
    let mut gateway = Gateway::new(world, grant, policy(args)?, &keys);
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
    if let (Some(place), None) = (world.unfunded.first(), flag(args, "--journal")) {
        return Err(format!(
            "{path}: {place}: pays out more than the client has, and there is no --journal to \
             say where it came from"
        ));
    }
    Ok((world, setup, format!("the office in {path}")))
}

/// Serves many agents over HTTP, each with its own capability as a
/// bearer token.
fn listen(
    args: &[String],
    address: &str,
    issuer: &VerifyingKey,
    keys: &Keys,
) -> Result<(), String> {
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
    let (company, front) = flag(args, "--sso")
        .map(sso::Company::open)
        .transpose()?
        .unzip();
    let (servers, commands) = flag(args, "--servers")
        .map(servers::read)
        .transpose()?
        .unwrap_or_default();
    let mut hub = Hub::new(world, policy(args)?, keys, *issuer).with_servers(servers);
    let disk = Disk::open(args, &setup, hub.gateway())?;
    eprintln!(
        "laicai: serving {whose} on http://{bound}/mcp; notary {}",
        laicai_core::hex::encode(hub.gateway().notary().as_bytes())
    );
    let door = sso::Door::new(*issuer, company, front.unwrap_or_default());
    listen::run(&listener, hub, disk, door, commands)
}

fn revoked_list(args: &[String]) -> Result<Option<revoked::List>, String> {
    flag(args, "--revoked").map(revoked::List::open).transpose()
}

/// An archive as it was found.
struct LogFile<'a> {
    path: &'a str,
    file: File,
    bytes: Vec<u8>,
}

impl<'a> LogFile<'a> {
    /// Opens the archive at `path` for this process alone to write, or
    /// makes it. A file that is something else is not touched.
    fn open(path: &'a str) -> Result<LogFile<'a>, String> {
        let read = || {
            let mut file = journal::open_appendable(path.as_ref())?;
            journal::claim(&file)?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            if !archive::begins(&bytes) {
                return Err(io::Error::other(
                    "this is not an archive, and it is left as it is",
                ));
            }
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
    /// Where to look before anyone is served.
    revoked: Option<revoked::List>,
    /// Where the banks' files are put.
    inbox: Option<inbox::Inbox>,
    /// The other machines that have to hold a record before it counts.
    agreeing: Option<agree::Agreeing>,
}

impl Disk {
    /// Opens what `--archive` and `--journal` name, brings the gateway up to
    /// what they record and holds the two to each other. New files start a
    /// new history; existing ones are checked in full and carried on, less
    /// whatever a crash left behind that nobody was told about.
    fn open(args: &[String], setup: &[Command], gateway: &mut Gateway) -> Result<Disk, String> {
        let adopt = args.iter().any(|a| a == "--adopt-journal");
        let (log, books) = (flag(args, "--archive"), flag(args, "--journal"));
        agree::no_longer_a_replica(books, log)?;
        let archive = log.map(LogFile::open).transpose()?;
        let storage = books
            .map(|path| FileStorage::open(path.as_ref()).map_err(|e| format!("{path}: {e}")))
            .transpose()?;
        let bytes = archive.as_ref().map(|log| log.bytes.as_slice());
        let past = flag(args, "--history");
        let history = past
            .map(|path| match FileDisk::open(path.as_ref()) {
                Ok(disk) => Ok(History {
                    disk: Arc::new(disk),
                    sizes: Sizes::default(),
                }),
                Err(e) => Err(format!("{path}: {e}")),
            })
            .transpose()?;
        gateway.set_time(now());
        let resumed = restart(gateway, setup, bytes, storage, history, adopt).map_err(|e| {
            let path = match e {
                RestartError::Log(_)
                | RestartError::Filings(_)
                | RestartError::JournalMissing { .. } => log,
                RestartError::Journal(_) | RestartError::OtherBooks(_) => books,
                RestartError::History(_) => past,
            };
            format!("{}: {e}", path.unwrap_or_default())
        })?;
        if let Some(why) = resumed.rebuilt {
            eprintln!(
                "laicai: {}: {why}, so it was built again from the journal",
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
            revoked: revoked_list(args)?,
            inbox: flag(args, "--inbox").map(inbox::Inbox::open).transpose()?,
            agreeing: agreeing(args)?,
        };
        // What lies in the inbox is filed before anyone is served.
        gateway.take_in(&mut disk);
        disk.persist(&gateway.take_archive(), &[])
            .map_err(|e| format!("{}: {e}", log.unwrap_or_default()))?;
        // Nobody is served by a machine whose records the others do not
        // hold, also when it has nothing new to say.
        if let Some(others) = &mut disk.agreeing {
            let journal = disk.journal.as_ref().map_or(0, |j| j.mark().offset);
            others.agree(journal).map_err(|e| e.to_string())?;
        }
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

    fn standing(&mut self, grant: &Grant) -> Standing {
        self.revoked
            .as_mut()
            .map_or(Standing::Good, |list| list.standing(grant))
    }

    fn arrived(&mut self) -> Vec<(String, String)> {
        self.inbox
            .as_mut()
            .map_or_else(Vec::new, inbox::Inbox::arrived)
    }

    fn filed(&mut self, name: &str, outcome: &Result<laicai_wire::Taken, String>) {
        inbox::Inbox::filed(name, outcome);
    }

    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> io::Result<()> {
        if let Some(journal) = &mut self.journal {
            journal
                .append_all(commands)
                .map_err(|e| io::Error::other(format!("journal: {e}")))?;
        }
        if let Some(file) = &mut self.archive
            && !archive.is_empty()
        {
            file.write_all(archive)?;
            file.sync_data()?;
        }
        // On this machine's disk is not yet kept, where others have to
        // hold it too.
        if let Some(others) = &mut self.agreeing
            && !(archive.is_empty() && commands.is_empty())
        {
            let journal = self.journal.as_ref().map_or(0, |j| j.mark().offset);
            others.agree(journal)?;
        }
        Ok(())
    }
}

/// The machines `--replicas` names, if any, and when they are enough.
fn agreeing(args: &[String]) -> Result<Option<agree::Agreeing>, String> {
    let Some(replicas) = flag(args, "--replicas") else {
        return Ok(None);
    };
    let (Some(journal), Some(log)) = (flag(args, "--journal"), flag(args, "--archive")) else {
        return Err(
            "--replicas hold copies of the journal and the log: give --journal and --archive"
                .into(),
        );
    };
    agree::Agreeing::open(
        replicas,
        flag(args, "--group").unwrap_or_default(),
        flag(args, "--agree").unwrap_or("majority"),
        number(args, "--agree-within", 5)?,
        journal,
        log,
    )
    .map(Some)
}

fn replica(args: &[String]) -> Result<(), String> {
    let to = flag(args, "--to").ok_or("replica of what? give --to <directory>")?;
    agree::replica(flag(args, "--listen"), to)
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
        flag(args, "--per-second")
            .map(|_| number(args, "--per-second", 1).map(|n| n.max(1)))
            .transpose()?,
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
fn archive_and_notary(args: &[String]) -> Result<(&str, VerifyingKey), String> {
    let path = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or("which archive?")?;
    Ok((path, notary_key(args)?))
}

fn notary_key(args: &[String]) -> Result<VerifyingKey, String> {
    let key = flag(args, "--notary").ok_or("--notary is required")?;
    public_key(key).map_err(|e| format!("--notary: {e}"))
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
    let (audit, tree) = archive::replay(&bytes, &notary).map_err(|e| format!("{path}: {e}"))?;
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
    let audit = archive::audit(&bytes, &key).map_err(|e| format!("{path}: {e}"))?;
    let last = audit
        .last
        .ok_or_else(|| format!("{path}: there is no signed head in it, so nothing to verify"))?;
    println!(
        "{path}: {} entries, {} signed heads, all consistent",
        audit.entries, audit.heads
    );
    println!("last head: size {} root {}", last.head.size, last.head.root);
    println!(
        "entries cut off after a signed head leave no trace in the file: compare the last head \
         with one kept elsewhere, as `laicai witness` does"
    );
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
                .map_err(|e| format!("{log}: {e}"))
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
    for place in &world.unfunded {
        println!(
            "{place}: pays out more than this file accounts for; it can be served only with the \
             journal of the bookings that paid for it"
        );
    }
    holdings::check_rates(path, &world);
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
            revoked: None,
            inbox: None,
            agreeing: None,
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
