//! The folder the banks' files are put in.
//!
//! `serve --inbox <dir>` looks there before every request. Looking costs
//! one `stat` of the folder while nothing in it has changed. A file is
//! handed to the gateway once it has lain still for a moment, since a file
//! still being written is not yet what the bank sent; it stays where it
//! is, as it came, and is handed over again at the next start, when the
//! gateway knows it by its digest.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use laicai_wire::Received;

/// A file changed less than this long ago may still be being written.
const UNSETTLED: Duration = Duration::from_secs(2);

/// A file larger than this is not a bank's statement.
const LARGEST: u64 = 16 << 20;

pub(crate) struct Inbox {
    dir: PathBuf,
    /// What the folder looked like when it was last read through, if
    /// everything in it had settled.
    seen: Option<SystemTime>,
    /// The files handed over, as they looked then.
    taken: BTreeMap<String, (SystemTime, u64)>,
}

impl Inbox {
    /// The folder at `dir`, which has to be there.
    pub(crate) fn open(dir: &str) -> Result<Inbox, String> {
        let found = std::fs::metadata(dir).map_err(|e| format!("{dir}: {e}"))?;
        if !found.is_dir() {
            return Err(format!("{dir}: --inbox is a folder"));
        }
        Ok(Inbox {
            dir: dir.into(),
            seen: None,
            taken: BTreeMap::new(),
        })
    }

    /// The files that are new or have changed, by name, in the order of
    /// their names.
    pub(crate) fn arrived(&mut self) -> Vec<(String, String)> {
        let changed = std::fs::metadata(&self.dir).and_then(|found| found.modified());
        if changed.is_ok() && changed.as_ref().ok() == self.seen.as_ref() {
            return Vec::new();
        }
        let Ok(listing) = std::fs::read_dir(&self.dir) else {
            eprintln!("laicai: {}: the inbox cannot be read", self.dir.display());
            return Vec::new();
        };
        let mut found: Vec<(String, PathBuf)> = listing
            .flatten()
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .filter(|(name, _)| !name.starts_with('.'))
            .collect();
        found.sort();
        let (mut new, mut settled) = (Vec::new(), true);
        for (name, path) in found {
            let Ok(looks) = std::fs::metadata(&path) else {
                continue;
            };
            let Ok(at) = looks.modified() else { continue };
            if !looks.is_file() || self.taken.get(&name) == Some(&(at, looks.len())) {
                continue;
            }
            if SystemTime::now()
                .duration_since(at)
                .is_ok_and(|age| age <= UNSETTLED)
            {
                settled = false;
                continue;
            }
            self.taken.insert(name.clone(), (at, looks.len()));
            if looks.len() > LARGEST {
                eprintln!("laicai: inbox: {name} is too large to be a statement");
                continue;
            }
            match std::fs::read_to_string(&path) {
                Ok(text) => new.push((name, text)),
                Err(e) => eprintln!("laicai: inbox: {name}: {e}"),
            }
        }
        // A folder that changed a moment ago is looked through again.
        let still = changed.as_ref().is_ok_and(|at| {
            SystemTime::now()
                .duration_since(*at)
                .is_ok_and(|age| age > UNSETTLED)
        });
        self.seen = changed.ok().filter(|_| settled && still);
        new
    }

    /// Says on standard error what became of a file.
    pub(crate) fn filed(name: &str, outcome: &Result<Received, String>) {
        match outcome {
            Ok(received) if received.new => eprintln!(
                "laicai: inbox: {name}: {} of {} for client {} at custodian {}",
                received.kind.name(),
                received.date,
                received.cell.0,
                received.custodian.0
            ),
            Ok(_) => eprintln!("laicai: inbox: {name}: the same as a file already filed"),
            Err(why) => eprintln!("laicai: inbox: {name}: {why}"),
        }
    }
}
