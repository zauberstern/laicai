//! `laicai`: the command line. `usage.txt` says what each command does.

use std::process::ExitCode;

use laicai_flow::Policy;

use crate::args::Args;

mod agree;
mod args;
mod balance;
mod check;
mod child;
mod deleverage;
mod demo;
mod disk;
mod feed;
mod follow;
mod fund;
mod groups;
mod gym;
mod history;
mod holdings;
mod inbox;
mod lag;
mod listen;
mod load;
mod market;
mod net;
mod odds;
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
mod serve;
mod servers;
mod shapes;
mod sso;
mod threads;
mod token;
mod trace;
mod trial;
mod usage;
mod watched;

type Run = fn(&Args) -> Result<(), String>;

const COMMANDS: &[(&str, Run)] = &[
    ("attacks", trial::attacks),
    ("balance", balance::run),
    ("check-history", history::check),
    ("check-journal", check::journal),
    ("check-office", check::office_file),
    ("check-policy", check::policy),
    ("deleverage", deleverage::run),
    ("demo", demo::run),
    ("follow", follow::run),
    ("fund", fund::run),
    ("groups", groups::run),
    ("gym build", gym::build),
    ("gym check", gym::check),
    ("gym measure", gym::measured),
    ("gym serve", gym::serve),
    ("history", history::tell),
    ("issuer-key", token::issuer_key),
    ("lag", lag::run),
    ("leans", holdings::leaning),
    ("load", load::run),
    ("market", market::run),
    ("net", net::run),
    ("odds", odds::run),
    ("order-key", pay::order_key),
    ("owners", holdings::owned),
    ("pack", recheck::pack),
    ("pair", pair::run),
    ("pay", pay::run),
    ("policy", |_| {
        print!("{}", Policy::shipped_rules());
        Ok(())
    }),
    ("proxy", proxy::run),
    ("read-log", read::run),
    ("recheck", recheck::run),
    ("replay", replay::run),
    ("replica", agree::replica),
    ("report", past::report),
    ("reproduce", past::reproduce),
    ("revoke", revoked::run),
    ("serve", serve::run),
    ("shapes", shapes::run),
    ("sign", recheck::sign),
    ("sign-orders", pay::sign),
    ("sim", trial::sim),
    ("token", token::run),
    ("trace", trace::run),
    ("verify-balance", pay::verify),
    ("verify-log", check::verify_log),
    ("witness", check::witness),
];

fn main() -> ExitCode {
    let written: Vec<String> = std::env::args().skip(1).collect();
    match run(&written) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("laicai: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(written: &[String]) -> Result<(), String> {
    let Some((first, rest)) = written.split_first() else {
        print!("{}", usage::USAGE);
        return Ok(());
    };
    match first.as_str() {
        "-h" | "--help" | "help" => {
            print!("{}", usage::USAGE);
            return Ok(());
        }
        "-V" | "--version" | "version" => {
            println!("laicai {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let two = rest.first().map(|second| format!("{first} {second}"));
    let known = |name: &str| COMMANDS.iter().find(|command| command.0 == name);
    let (known, rest) = match two.and_then(|two| known(&two)) {
        Some(command) => (Some(command), &rest[1..]),
        None => (known(first), rest),
    };
    let name = known.map_or(first.as_str(), |command| command.0);
    let help = usage::help(name);
    // What comes after `--` is another program's.
    let mut ours = rest.iter().take_while(|a| *a != "--");
    if ours.any(|a| a == "--help" || a == "-h")
        && let Some(help) = &help
    {
        print!("{help}");
        return Ok(());
    }
    let Some((_, run)) = known else {
        return Err(match help {
            Some(help) => format!("`{name}` is several commands\n{help}"),
            None => format!("there is no command `{name}`; `laicai help` lists them"),
        });
    };
    let args = usage::read(name, rest)
        .map_err(|e| format!("{name}: {e}\n`laicai {name} --help` says how it is used"))?;
    run(&args)
}
