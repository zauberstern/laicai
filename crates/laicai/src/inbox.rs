//! The folder the banks' files, files of prices and files of what funds
//! hold are put in.
//!
//! `serve --inbox <dir>` looks there before a request: one listing of the
//! folder and one `stat` of each file in it. Files are never taken away, so
//! that costs more every day, and the one thread that owns the books does
//! it. In a folder of more than [`FEW`] files a look is therefore paid off
//! before the next is taken, as a scapegoat tree pays for putting itself in
//! order: looking takes a twentieth of the time at most until a look takes
//! 50 ms, and what has come is seen [`LONGEST_REST`] later at most.
//!
//! A file is handed to the gateway once it has lain still for a moment,
//! since a file still being written is not yet what the bank sent, and
//! again whenever it has changed since. It stays where it is, as it came,
//! and is handed over again at the next start, when the gateway knows it by
//! its digest.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use laicai_wire::Taken;

/// A file changed less than this long ago may still be being written.
const UNSETTLED: Duration = Duration::from_secs(2);

/// A file larger than this is not a bank's statement.
const LARGEST: u64 = 16 << 20;

/// Up to this many files are looked at before every request, which takes
/// some hundred microseconds.
const FEW: usize = 256;

/// How many times as long as a look at more of them took is let pass
/// before the next.
const REST: u32 = 20;

/// The longest that is let pass, however long a look takes.
const LONGEST_REST: Duration = Duration::from_secs(1);

/// How long not to look again after a look at `files` files that took
/// `took`.
fn rest(files: usize, took: Duration) -> Duration {
    if files <= FEW {
        Duration::ZERO
    } else {
        took.saturating_mul(REST).min(LONGEST_REST)
    }
}

pub(crate) struct Inbox {
    dir: PathBuf,
    /// The files handed over, as they looked then.
    taken: BTreeMap<String, (SystemTime, u64)>,
    /// Not to look again before this.
    next: Option<Instant>,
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
            next: None,
        })
    }

    /// The files that are new or have changed, by name, in the order of
    /// their names. None if it is too soon to look again.
    pub(crate) fn arrived(&mut self) -> Vec<(String, String)> {
        let begun = Instant::now();
        if self.next.is_some_and(|next| begun < next) {
            return Vec::new();
        }
        let (files, new) = self.look();
        let done = Instant::now();
        self.next = done.checked_add(rest(files, done - begun));
        new
    }

    /// Looks through the folder: how many files are in it, and those that
    /// are new or have changed.
    fn look(&mut self) -> (usize, Vec<(String, String)>) {
        let Ok(listing) = std::fs::read_dir(&self.dir) else {
            eprintln!("laicai: {}: the inbox cannot be read", self.dir.display());
            return (0, Vec::new());
        };
        let mut found: Vec<(String, PathBuf)> = listing
            .flatten()
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .filter(|(name, _)| !name.starts_with('.'))
            .collect();
        found.sort();
        let files = found.len();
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
        (files, new)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_folder_is_never_rested_from_and_a_large_one_never_for_long() {
        let slow = Duration::from_secs(9);
        assert_eq!(rest(FEW, slow), Duration::ZERO);
        let ms = Duration::from_millis;
        assert_eq!(rest(FEW + 1, ms(3)), ms(60));
        assert_eq!(rest(FEW + 1, slow), LONGEST_REST);
    }
    /// The rest is kept: until it is over a file that came is not seen,
    /// and after it the file is. A small folder has none.
    #[test]
    fn a_large_folder_is_not_looked_through_again_too_soon() {
        let dir = std::env::temp_dir().join(format!("laicai-rest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let drop_in = |name: String| {
            let path = dir.join(name);
            std::fs::write(&path, "x").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            let old = SystemTime::now() - Duration::from_secs(60);
            file.set_modified(old).unwrap();
        };
        let mut inbox = Inbox::open(dir.to_str().unwrap()).unwrap();
        for n in 0..FEW {
            drop_in(format!("{n:04}"));
        }
        assert_eq!(inbox.arrived().len(), FEW);
        drop_in("one more".into());
        assert_eq!(inbox.arrived().len(), 1);
        // The folder is large now, and that look is being rested from.
        let over = inbox.next.unwrap();
        inbox.next = over.checked_add(Duration::from_secs(600));
        drop_in("another".into());
        assert_eq!(inbox.arrived().len(), 0);
        inbox.next = Some(over);
        while Instant::now() < over {}
        let begun = Instant::now();
        assert_eq!(inbox.arrived().len(), 1);
        assert!(inbox.next.unwrap() - begun > begun.elapsed().min(LONGEST_REST));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
