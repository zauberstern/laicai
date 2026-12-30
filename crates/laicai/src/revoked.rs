//! The list of capabilities taken back: the file `serve --revoked` reads,
//! and the command that adds to it.
//!
//! A line added by hand, by a script or by `laicai revoke` counts from the
//! next request on. A list that is missing
//! or cannot be read opens the door to nobody: the operator who took a
//! capability back meant it, and a server that shrugs at the file would
//! never say that it had missed something.

use std::fs::OpenOptions;
use std::io::{Read, Write};

use laicai_core::Digest;
use laicai_flow::{Grant, Revoked, capability};
use laicai_wire::Standing;

use crate::args::Args;
use crate::watched::Watched;

/// The list as the server holds it.
pub(crate) struct List(Watched<Revoked>);

impl List {
    /// Reads the list at `path`, which has to exist and be readable.
    pub(crate) fn open(path: &str) -> Result<List, String> {
        Watched::open(
            path,
            "nobody is served until it can be read",
            Revoked::parse,
        )
        .map(List)
    }

    /// Whether `grant` still stands, by the list as it is now.
    pub(crate) fn standing(&mut self, grant: &Grant) -> Standing {
        match self.0.now() {
            None => Standing::Unknown,
            Some(revoked) if revoked.covers(grant) => Standing::Revoked,
            Some(_) => Standing::Good,
        }
    }
}

/// `laicai revoke`: adds one line to the list, creating it if need be.
pub(crate) fn run(args: &Args) -> Result<(), String> {
    let path = args
        .flag("--revoked")
        .ok_or("--revoked names the list to add to")?;
    let entry = match (args.flag("--token"), args.flag("--holder")) {
        (Some(token), None) => {
            let id = Digest::from_hex(token)
                .or_else(|| capability::id_of(token))
                .ok_or("--token wants a capability, or the id `laicai token` gave for it")?;
            format!("token {id}")
        }
        (None, Some(name)) if !name.trim().is_empty() && !name.contains(['\n', '\r']) => {
            format!("holder {}", name.trim())
        }
        _ => return Err("say which: --token <capability or id>, or --holder <name>".into()),
    };
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)
        .map_err(|e| format!("{path}: {e}"))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| format!("{path}: {e}"))?;
    // Whoever edited it last may have left the last line open.
    let open = !text.is_empty() && !text.ends_with('\n');
    let line = format!("{}{entry}\n", if open { "\n" } else { "" });
    file.write_all(line.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{path}: {e}"))?;
    Revoked::parse(&format!("{text}{line}")).map_err(|e| {
        format!("{path}: added, but {e}; the server serves nobody until that is mended")
    })?;
    println!("{entry}");
    Ok(())
}
