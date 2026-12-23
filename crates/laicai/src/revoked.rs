//! The list of capabilities taken back: the file `serve --revoked` reads,
//! and the command that adds to it.
//!
//! The server looks at the file before every request and reads it again
//! when it has changed, so a line added by hand, by a script or by
//! `laicai revoke` counts from the next request on. A list that is missing
//! or cannot be read opens the door to nobody: the operator who took a
//! capability back meant it, and a server that shrugs at the file would
//! never say that it had missed something.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::time::{Duration, SystemTime};

use laicai_core::Digest;
use laicai_flow::{Grant, Revoked, capability};
use laicai_wire::Standing;

use crate::flag;

/// A file changed less than this long before it was read may change again
/// without its time stamp showing it.
const UNSETTLED: Duration = Duration::from_secs(2);

/// The file, and what it said when last read.
pub(crate) struct List {
    path: String,
    /// What the file looked like then, if it had settled.
    seen: Option<(SystemTime, u64)>,
    said: Option<Revoked>,
}

impl List {
    /// Reads the list at `path`, which has to exist and be readable.
    pub(crate) fn open(path: &str) -> Result<List, String> {
        let mut list = List {
            path: path.to_owned(),
            seen: None,
            said: None,
        };
        list.refresh().map_err(|e| format!("{path}: {e}"))?;
        Ok(list)
    }

    /// Whether `grant` still stands, by the list as it is now.
    pub(crate) fn standing(&mut self, grant: &Grant) -> Standing {
        let could = self.said.is_some();
        if let Err(e) = self.refresh() {
            self.said = None;
            self.seen = None;
            if could {
                eprintln!(
                    "laicai: {}: {e}; nobody is served until this can be read",
                    self.path
                );
            }
        } else if !could {
            eprintln!("laicai: {}: readable again", self.path);
        }
        match &self.said {
            None => Standing::Unknown,
            Some(revoked) if revoked.covers(grant) => Standing::Revoked,
            Some(_) => Standing::Good,
        }
    }

    fn refresh(&mut self) -> Result<(), String> {
        let looks = |found: std::fs::Metadata| {
            let changed = found.modified().map_err(|e| e.to_string())?;
            Ok::<_, String>((changed, found.len()))
        };
        let now = looks(std::fs::metadata(&self.path).map_err(|e| e.to_string())?)?;
        if self.seen == Some(now) {
            return Ok(());
        }
        let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
        let opened = looks(file.metadata().map_err(|e| e.to_string())?)?;
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|e| e.to_string())?;
        self.said = Some(Revoked::parse(&text)?);
        let settled = SystemTime::now()
            .duration_since(opened.0)
            .is_ok_and(|age| age > UNSETTLED);
        self.seen = settled.then_some(opened);
        Ok(())
    }
}

/// `laicai revoke`: adds one line to the list, creating it if need be.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let path = flag(args, "--revoked").ok_or("--revoked names the list to add to")?;
    let entry = match (flag(args, "--token"), flag(args, "--holder")) {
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
