//! `laicai token` and `laicai issuer-key`: capabilities, and the key that
//! signs them.

use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::VerifyingKey;
use laicai_core::{CellId, Domain, hex};
use laicai_flow::capability::OTHER_SERVERS;
use laicai_flow::{Grant, Issuer, Tool};

use crate::args::{Args, DEMO_ISSUER, now, public_key};

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let issuer = Issuer::from_seed(&args.seed("LAICAI_ISSUER_SEED", DEMO_ISSUER)?);
    let cell = args.number("--cell")?.filter(|cell| *cell > 0);
    let cell = CellId(cell.ok_or("--cell is required")?);
    let tools: Vec<Tool> = match args.flag("--tools") {
        None => Tool::ALL.to_vec(),
        Some(list) => list
            .split(',')
            .filter(|n| n.trim() != OTHER_SERVERS)
            .map(|n| Tool::from_name(n.trim()).ok_or_else(|| format!("no tool named `{n}`")))
            .collect::<Result<_, _>>()?,
    };
    let ttl = args.number_or("--ttl", 3600)?;
    if let Some(login) = args.flag("--reviewer") {
        // A person's token decides what agents proposed and opens no tool.
        hand_over(
            &issuer,
            &Grant::reviewer(login, cell, now().saturating_add(ttl), nonce()),
        );
        return Ok(());
    }
    let grant = Grant::new(
        args.flag("--agent").unwrap_or("agent"),
        cell,
        &tools,
        now().saturating_add(ttl),
        nonce(),
    );
    let named = args.flag("--tools").unwrap_or_default().split(',');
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
    let digest =
        Domain::Capability.hash_parts(&[&since.to_le_bytes(), &std::process::id().to_le_bytes()]);
    digest
        .0
        .iter()
        .take(8)
        .fold(0, |n, b| n << 8 | u64::from(*b))
}

pub(crate) fn issuer_key(args: &Args) -> Result<(), String> {
    let issuer = Issuer::from_seed(&args.seed("LAICAI_ISSUER_SEED", DEMO_ISSUER)?);
    println!("{}", hex::encode(issuer.public().as_bytes()));
    Ok(())
}

/// The key `serve` checks capabilities with. It refuses to run beside the
/// seed that signs them: whoever took over the server could make themselves
/// a capability for anything.
pub(crate) fn issuer_public(args: &Args) -> Result<VerifyingKey, String> {
    if args.given("--demo-keys") {
        let demo = args.seed("LAICAI_ISSUER_SEED", DEMO_ISSUER)?;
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
