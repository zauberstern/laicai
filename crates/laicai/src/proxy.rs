//! `laicai proxy`: laicai in front of another MCP server.
//!
//! The other server runs as a child process and is spoken to over its
//! stdin and stdout, the way an MCP client would run it. The agent is
//! given this process in its place.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use laicai_core::Digest;
use laicai_seal::archive;
use laicai_wire::proxy::{self, Proxy, Upstream};
use laicai_wire::rpc::LEGACY;
use serde_json::{Value, json};

use crate::{DEMO_NOTARY, Disk, LogFile, flag, seed};

/// The longest line taken from the upstream. It is a stranger too.
const MAX_REPLY: u64 = 8 << 20;

/// The upstream server, as a child process.
struct Child {
    process: std::process::Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Child {
    fn start(command: &[String]) -> Result<Child, String> {
        let (program, arguments) = command
            .split_first()
            .ok_or("which server? give its command after `--`")?;
        let mut process = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let (to, from) = (process.stdin.take(), process.stdout.take());
        let mut child = Child {
            process,
            to: to.ok_or("the upstream has no stdin")?,
            from: BufReader::new(from.ok_or("the upstream has no stdout")?),
        };
        // Servers from before the 2026 revision expect a handshake and
        // answer nothing until they have had one. Newer ones refuse it,
        // which does no harm.
        let hello = json!({
            "jsonrpc": "2.0", "id": "laicai-hello", "method": "initialize",
            "params": {
                "protocolVersion": LEGACY, "capabilities": {},
                "clientInfo": { "name": "laicai", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        child
            .ask(&hello)
            .and_then(|_| {
                child.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            })
            .map_err(|e| format!("{program}: {e}"))?;
        Ok(child)
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        serde_json::to_writer(&mut self.to, message)?;
        self.to.write_all(b"\n")?;
        self.to.flush()
    }
}

impl Upstream for Child {
    fn ask(&mut self, request: &Value) -> io::Result<Value> {
        self.send(request)?;
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = self
                .from
                .by_ref()
                .take(MAX_REPLY + 1)
                .read_until(b'\n', &mut line)?;
            if read == 0 {
                return Err(io::Error::other("the upstream stopped answering"));
            }
            if line.len() as u64 > MAX_REPLY {
                return Err(io::Error::other(
                    "the upstream sent a line too long to take",
                ));
            }
            // Its notifications, its requests to a client and anything
            // else it prints are not answers to this.
            match serde_json::from_slice::<Value>(&line) {
                Ok(reply)
                    if reply.get("id") == request.get("id") && reply.get("method").is_none() =>
                {
                    return Ok(reply);
                }
                _ => {}
            }
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let (args, command) = (&args[..split], args.get(split + 1..).unwrap_or_default());
    let mut upstream = Child::start(command)?;

    if args.iter().any(|a| a == "--pin") {
        let pins: BTreeMap<String, String> = proxy::survey(&mut upstream)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(name, pin)| (name, pin.to_hex()))
            .collect();
        let listed = serde_json::to_string_pretty(&json!({ "tools": pins }));
        println!("{}", listed.map_err(|e| e.to_string())?);
        return Ok(());
    }

    let path = flag(args, "--pins").ok_or("--pins <file> is required (make one with --pin)")?;
    let pins = read_pins(path)?;
    let sensitive = flag(args, "--sensitive")
        .map(|path| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}")))
        .transpose()?
        .unwrap_or_default();
    let notary = seed(args, "LAICAI_NOTARY_SEED", DEMO_NOTARY)?;
    let mut proxy = Proxy::new(upstream, pins, sensitive.lines().map(str::trim), &notary);
    let mut disk = Disk {
        archive: flag(args, "--archive")
            .map(|path| {
                let log = LogFile::open(path)?;
                let refused = |e| format!("{path}: not a log this notary can continue: {e:?}");
                let keep = archive::recover(&log.bytes, &proxy.notary()).map_err(refused)?;
                let entries = proxy.resume(&log.bytes[..keep]).map_err(refused)?;
                log.carry_on(keep, entries)
            })
            .transpose()?,
        journal: None,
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
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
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
