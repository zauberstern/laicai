//! `laicai serve`: one agent over stdin and stdout, or many over HTTP.

use std::io::{self, BufWriter};
use std::net::TcpListener;

use ed25519_dalek::VerifyingKey;
use laicai_book::Command;
use laicai_core::hex;
use laicai_flow::{Policy, capability};
use laicai_sim::fixture;
use laicai_wire::{Gateway, Hub, Keys, World, office};

use crate::args::{Args, DEMO_NOTARY, DEMO_PSEUDONYMS, now, read_text};
use crate::disk::Disk;
use crate::token::issuer_public;
use crate::{listen, revoked, servers, sso};

/// The rules to serve by: the file `--policy` names, or the shipped ones.
pub(crate) fn policy(args: &Args) -> Result<Policy, String> {
    let Some(path) = args.flag("--policy") else {
        return Ok(Policy::shipped());
    };
    read_policy(path)
}

pub(crate) fn read_policy(path: &str) -> Result<Policy, String> {
    let text = read_text(path)?;
    Policy::with_rules(&text).map_err(|e| format!("{path}: {e}"))
}

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let issuer = issuer_public(args)?;
    let notary = args.seed("LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let pseudonyms = args.seed("LAICAI_PSEUDONYM_SEED", DEMO_PSEUDONYMS)?;
    let keys = Keys { notary, pseudonyms };
    if let Some(address) = args.flag("--listen") {
        return listen(args, address, &issuer, &keys);
    }
    let token = args
        .flag("--token")
        .ok_or("--token or --listen is required")?;
    let grant = capability::verify(token, &issuer, now())
        .map_err(|e| format!("capability refused: {e}"))?;
    let (world, setup, whose) = office(args)?;
    eprintln!(
        "laicai: serving cell {} to `{}` from {whose}",
        grant.cell.0, grant.agent
    );
    let mut gateway = Gateway::new(world, grant, policy(args)?, &keys);
    let mut disk = Disk::open(args, &setup, &mut gateway)?;
    if disk.files.archive.is_some() {
        eprintln!(
            "laicai: archiving every answer; notary {}",
            hex::encode(gateway.notary().as_bytes())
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
pub(crate) fn office(args: &Args) -> Result<(World, Vec<Command>, String), String> {
    let Some(path) = args.flag("--office") else {
        let (world, setup) = fixture::office();
        return Ok((world, setup, "the fictional demo office".to_owned()));
    };
    let text = read_text(path)?;
    let (world, setup) = office::load(&text).map_err(|e| format!("{path}: {e}"))?;
    if let (Some(place), None) = (world.unfunded.first(), args.flag("--journal")) {
        return Err(format!(
            "{path}: {place}: pays out more than the client has, and there is no --journal to \
             say where it came from"
        ));
    }
    Ok((world, setup, format!("the office in {path}")))
}

/// Serves many agents over HTTP, each with its own capability as a
/// bearer token.
fn listen(args: &Args, address: &str, issuer: &VerifyingKey, keys: &Keys) -> Result<(), String> {
    let listener = TcpListener::bind(address).map_err(|e| format!("{address}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    // A bearer token in plain HTTP belongs to whoever listens on the wire.
    if !bound.ip().is_loopback() && !args.given("--behind-proxy") {
        return Err(format!(
            "{bound} is not a loopback address. laicai does not speak TLS itself: put a \
             TLS-terminating proxy in front and pass --behind-proxy to confirm it is there"
        ));
    }
    let (world, setup, whose) = office(args)?;
    let (company, front) = args
        .flag("--sso")
        .map(sso::Company::open)
        .transpose()?
        .unzip();
    let (servers, commands) = args
        .flag("--servers")
        .map(servers::read)
        .transpose()?
        .unwrap_or_default();
    let mut hub = Hub::new(world, policy(args)?, keys, *issuer).with_servers(servers);
    let mut disk = Disk::open(args, &setup, hub.gateway())?;
    let files = std::mem::take(&mut disk.files);
    eprintln!(
        "laicai: serving {whose} on http://{bound}/mcp; notary {}",
        hex::encode(hub.gateway().notary().as_bytes())
    );
    let door = sso::Door::new(*issuer, company, front.unwrap_or_default());
    listen::run(&listener, hub, (disk, files), door, commands)
}

pub(crate) fn revoked_list(args: &Args) -> Result<Option<revoked::List>, String> {
    args.flag("--revoked").map(revoked::List::open).transpose()
}
