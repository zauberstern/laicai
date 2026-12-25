//! The folder the banks' files, files of prices and files of what funds
//! hold are put in.
//!
//! `serve --inbox <dir>` looks there before every request: one listing
//! of the folder and one `stat` of each file in it, so it is a folder to
//! clear now and then. A file is handed to the gateway once it has lain
//! still for a moment, since a file still being written is not yet what
//! the bank sent, and again whenever it has changed since. It stays
//! where it is, as it came, and is handed over again at the next start,
//! when the gateway knows it by its digest.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use laicai_wire::Taken;

/// A file changed less than this long ago may still be being written.
const UNSETTLED: Duration = Duration::from_secs(2);

/// A file larger than this is not a bank's statement.
const LARGEST: u64 = 16 << 20;

pub(crate) struct Inbox {
    dir: PathBuf,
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
            taken: BTreeMap::new(),
        })
    }

    /// The files that are new or have changed, by name, in the order of
    /// their names.
    pub(crate) fn arrived(&mut self) -> Vec<(String, String)> {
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
        let mut new = Vec::new();
        for (name, path) in found {
            let Ok(looks) = std::fs::metadata(&path) else {
                continue;
            };
            let Ok(at) = looks.modified() else { continue };
            if !looks.is_file() || self.taken.get(&name) == Some(&(at, looks.len())) {
                continue;
            }
            // A time ahead of this machine's clock says nothing about
            // whether the file is finished, and waiting would not either.
            if SystemTime::now()
                .duration_since(at)
                .is_ok_and(|age| age <= UNSETTLED)
            {
                continue;
            }
            if looks.len() > LARGEST {
                self.taken.insert(name.clone(), (at, looks.len()));
                eprintln!("laicai: inbox: {name} is too large to be a statement");
                continue;
            }
            // What could not be read this time is tried again the next.
            match std::fs::read(&path) {
                Ok(bytes) => {
                    self.taken.insert(name.clone(), (at, looks.len()));
                    // A statement's free text is often in an older
                    // encoding; none of it is read, and the tags are ASCII.
                    new.push((name, String::from_utf8_lossy(&bytes).into_owned()));
                }
                Err(e) => eprintln!("laicai: inbox: {name}: {e}"),
            }
        }
        new
    }

    /// Says on standard error what became of a file.
    pub(crate) fn filed(name: &str, outcome: &Result<Taken, String>) {
        match outcome {
            Ok(Taken::Statement(received)) if received.new => eprintln!(
                "laicai: inbox: {name}: {} of {} for client {} at custodian {}",
                received.kind.name(),
                received.date,
                received.cell.0,
                received.custodian.0
            ),
            Ok(Taken::Prices(priced)) if priced.new => eprintln!(
                "laicai: inbox: {name}: prices taken: {}, of them in place of another: {}; lines for securities the office does not have: {}",
                priced.added + priced.corrected,
                priced.corrected,
                priced.unknown
            ),
            Ok(Taken::Filings(filed)) if filed.new => eprintln!(
                "laicai: inbox: {name}: funds that hold something else now: {}, funds looked through again: {}; funds that have said something for a later day: {}; lines for funds or securities the office does not have: {}",
                filed.funds, filed.again, filed.outdated, filed.unknown
            ),
            Ok(Taken::Filings(_)) => eprintln!(
                "laicai: inbox: {name}: the same as a file already filed, or refused before"
            ),
            Ok(_) => eprintln!("laicai: inbox: {name}: the same as a file already filed"),
            Err(why) => eprintln!("laicai: inbox: {name}: {why}"),
        }
    }
}
