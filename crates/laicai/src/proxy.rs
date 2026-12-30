//! `laicai proxy`: laicai in front of another MCP server.
//!
//! The other server runs as a child process and is spoken to over its
//! stdin and stdout, the way an MCP client would run it. The agent is
//! given this process in its place.

use std::collections::BTreeMap;
use std::io::{self, BufWriter};
use std::sync::Arc;

use laicai_core::Digest;
use laicai_seal::archive;
use laicai_wire::proxy::{self, Proxy};
use serde_json::{Value, json};

use crate::args::{Args, DEMO_NOTARY, read_text};
use crate::child::Child;
use crate::disk::{Disk, LogFile};

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let command = &args.beyond[..];
    let mut upstream = Child::start(command, &Arc::new(()))?;

    if args.given("--pin") {
        let pins: BTreeMap<String, String> = proxy::survey(&mut upstream)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(name, pin)| (name, pin.to_hex()))
            .collect();
        let listed = serde_json::to_string_pretty(&json!({ "tools": pins }));
        println!("{}", listed.map_err(|e| e.to_string())?);
        return Ok(());
    }

    let path = args
        .flag("--pins")
        .ok_or("--pins <file> is required (make one with --pin)")?;
    let pins = read_pins(path)?;
    let sensitive = args
        .flag("--sensitive")
        .map(read_text)
        .transpose()?
        .unwrap_or_default();
    let notary = args.seed("LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let mut proxy = Proxy::new(upstream, pins, sensitive.lines().map(str::trim), &notary)
        .serving(args.flag("--agent").unwrap_or("agent"));
    let mut disk = Disk {
        archive: args
            .flag("--archive")
            .map(|path| {
                let log = LogFile::open(path)?;
                let refused = |e| format!("{path}: not a log this notary can continue: {e}");
                let keep = archive::recover(&log.bytes, &proxy.notary()).map_err(refused)?;
                let entries = proxy.resume(&log.bytes[..keep]).map_err(refused)?;
                log.carry_on(keep, entries)
            })
            .transpose()?,
        ..Disk::default()
    };
    eprintln!(
        "laicai: proxying `{}`; notary {}",
        command.join(" "),
        laicai_core::hex::encode(proxy.notary().as_bytes())
    );
    let stdin = io::stdin().lock();
    let stdout = BufWriter::new(io::stdout().lock());
    proxy
        .serve(stdin, stdout, &mut disk)
        .map_err(|e| e.to_string())
}

/// Reads a pin file: `{ "tools": { "<name>": "<64 hex digits>" } }`.
fn read_pins(path: &str) -> Result<BTreeMap<String, Digest>, String> {
    let text = read_text(path)?;
    let file: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let tools = file["tools"]
        .as_object()
        .ok_or_else(|| format!("{path}: no `tools` object"))?;
    tools
        .iter()
        .map(|(name, pin)| {
            let pin = pin.as_str().and_then(Digest::from_hex);
            Ok((
                name.clone(),
                pin.ok_or_else(|| format!("{path}: the pin of `{name}` is not 64 hex digits"))?,
            ))
        })
        .collect()
}
