//! A history directory that is read and never changed.
//!
//! The store that reads settled history also writes it: as the rest of
//! the journal is replayed it lets go of what settles and names a new
//! checkpoint. Here all of that goes to memory. Files that are there
//! are read where they lie; nothing in the directory is added, renamed
//! or removed, so a server can be running on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laicai_book::store::disk::Disk;

/// What was written since the directory was opened, none of it there.
#[derive(Default)]
struct Changes {
    /// Files written or renamed here, whole.
    made: BTreeMap<String, Vec<u8>>,
    /// Files of the directory that are no longer under their name.
    gone: BTreeSet<String>,
}

/// A directory, and in memory whatever was written to it.
pub struct Overlay {
    dir: PathBuf,
    changes: Mutex<Changes>,
}

impl Overlay {
    /// The history in `dir`, which has to be there.
    pub fn open(dir: &str) -> io::Result<Overlay> {
        if !std::fs::metadata(dir)?.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        Ok(Overlay {
            dir: dir.into(),
            changes: Mutex::default(),
        })
    }

    fn changes(&self) -> MutexGuard<'_, Changes> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A file of the directory, whole, unless its name was given away.
    fn lying(&self, name: &str, changes: &Changes) -> io::Result<Vec<u8>> {
        if changes.gone.contains(name) {
            return Err(io::ErrorKind::NotFound.into());
        }
        std::fs::read(self.dir.join(name))
    }
}

impl Disk for Overlay {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let mut changes = self.changes();
        if !changes.made.contains_key(name) {
            let before = match self.lying(name, &changes) {
                Ok(before) => before,
                Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
                Err(e) => return Err(e),
            };
            changes.made.insert(name.to_owned(), before);
        }
        changes
            .made
            .get_mut(name)
            .ok_or(io::ErrorKind::NotFound)?
            .extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&self, _: &str) -> io::Result<()> {
        Ok(())
    }

    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        let changes = self.changes();
        if let Some(made) = changes.made.get(name) {
            let from = usize::try_from(at).map_err(io::Error::other)?;
            let part = from
                .checked_add(into.len())
                .and_then(|end| made.get(from..end))
                .ok_or(io::ErrorKind::UnexpectedEof)?;
            into.copy_from_slice(part);
            return Ok(());
        }
        if changes.gone.contains(name) {
            return Err(io::ErrorKind::NotFound.into());
        }
        drop(changes);
        let mut file = File::open(self.dir.join(name))?;
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(into)
    }

    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        let changes = self.changes();
        if let Some(made) = changes.made.get(name) {
            return Ok(Some(made.len() as u64));
        }
        if changes.gone.contains(name) {
            return Ok(None);
        }
        match std::fs::metadata(self.dir.join(name)) {
            Ok(found) => Ok(Some(found.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn names(&self) -> io::Result<Vec<String>> {
        let changes = self.changes();
        let mut names: BTreeSet<String> = changes.made.keys().cloned().collect();
        for entry in std::fs::read_dir(&self.dir)? {
            if let Ok(name) = entry?.file_name().into_string()
                && !changes.gone.contains(&name)
            {
                names.insert(name);
            }
        }
        Ok(names.into_iter().collect())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut changes = self.changes();
        let bytes = match changes.made.remove(from) {
            Some(made) => made,
            None => self.lying(from, &changes)?,
        };
        changes.gone.insert(from.to_owned());
        changes.gone.remove(to);
        changes.made.insert(to.to_owned(), bytes);
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let mut changes = self.changes();
        changes.made.remove(name);
        changes.gone.insert(name.to_owned());
        Ok(())
    }
}
