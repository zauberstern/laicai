//! The files settled history lives in.
//!
//! The store asks little of a file system: add to the end of a file, read
//! from the middle of one, make its bytes durable, and put one name in the
//! place of another. Nothing is ever written over.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::journal::{open_appendable, sync_dir};

/// A directory of files that only grow.
///
/// Until [`Disk::sync`] returns, a crash may keep any beginning of what was
/// appended to a file since the last one.
///
/// Runs are written by several threads at once, each to a file of its own.
pub trait Disk: Send + Sync {
    /// Adds bytes to the end of a file, creating it if need be.
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
    /// Makes a file, its name included, durable.
    fn sync(&self, name: &str) -> io::Result<()>;
    /// Fills `into` from `at` on, or fails if the file ends before that.
    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()>;
    /// How long a file is, if there is one of that name.
    fn len(&self, name: &str) -> io::Result<Option<u64>>;
    /// Every name, in order.
    fn names(&self) -> io::Result<Vec<String>>;
    /// Gives `from` the name `to`, in place of any file that had it. Durable
    /// when it returns; a crash before that leaves one or the other.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;
    /// Removes a file. After a crash it may still be there.
    fn remove(&self, name: &str) -> io::Result<()>;
}

/// A directory on a real disk.
#[derive(Debug)]
pub struct FileDisk {
    dir: PathBuf,
    /// Whether the directory's own name would outlive a power cut.
    listed: AtomicBool,
    open: Mutex<BTreeMap<String, Arc<File>>>,
}

impl FileDisk {
    /// Opens a directory, creating it if need be.
    pub fn open(dir: &Path) -> io::Result<FileDisk> {
        std::fs::create_dir_all(dir)?;
        Ok(FileDisk {
            dir: dir.canonicalize()?,
            listed: AtomicBool::new(false),
            open: Mutex::default(),
        })
    }

    /// The open file of a name. Whoever has it does not hold up the others.
    fn file(&self, name: &str) -> io::Result<Arc<File>> {
        if let Some(file) = self.held().get(name) {
            return Ok(file.clone());
        }
        let path = self.dir.join(name);
        let file = Arc::new(File::options().read(true).append(true).open(path)?);
        self.held().insert(name.to_owned(), file.clone());
        Ok(file)
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Arc<File>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Disk for FileDisk {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let file = match self.file(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                open_appendable(&self.dir.join(name))?;
                self.file(name)?
            }
            found => found?,
        };
        io::Write::write_all(&mut &*file, bytes)
    }

    fn sync(&self, name: &str) -> io::Result<()> {
        self.file(name)?.sync_data()
    }

    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        read_at(&*self.file(name)?, at, into)
    }

    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        match std::fs::metadata(self.dir.join(name)) {
            Ok(found) => Ok(Some(found.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            // A name that is not text is not one of ours.
            names.extend(entry?.file_name().into_string().ok());
        }
        names.sort_unstable();
        Ok(names)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        // Nothing here counts before it is renamed, so this is soon enough
        // for the directory itself, and whoever only reads need not wait.
        if !self.listed.load(Ordering::Acquire) {
            self.dir.parent().map_or(Ok(()), sync_dir)?;
            self.listed.store(true, Ordering::Release);
        }
        self.held().retain(|name, _| name != from && name != to);
        std::fs::rename(self.dir.join(from), self.dir.join(to))?;
        sync_dir(&self.dir)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        self.held().remove(name);
        std::fs::remove_file(self.dir.join(name))
    }
}

#[cfg(unix)]
fn read_at(file: &File, at: u64, into: &mut [u8]) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, into, at)
}

#[cfg(not(unix))]
fn read_at(mut file: &File, at: u64, into: &mut [u8]) -> io::Result<()> {
    use io::{Read, Seek};
    file.seek(io::SeekFrom::Start(at))?;
    file.read_exact(into)
}

/// Files in memory, which can be damaged, and which remember every step so
/// that a test can ask what a crash at any of them would have left. A clone
/// is the same disk.
#[derive(Clone, Debug, Default)]
pub struct MemDisk(Arc<Mutex<MemFiles>>);

/// What is on a [`MemDisk`].
#[derive(Clone, Debug, Default)]
pub struct MemFiles {
    /// The files as a running process sees them.
    pub files: BTreeMap<String, Vec<u8>>,
    /// How much of each would survive the power going out.
    pub synced: BTreeMap<String, usize>,
    /// Steps still allowed before every further one fails, if limited. An
    /// append of `n` bytes is `n + 1` steps, and stops part way.
    pub fuse: Option<u64>,
    /// Steps taken.
    pub steps: u64,
}

impl From<MemFiles> for MemDisk {
    fn from(files: MemFiles) -> MemDisk {
        MemDisk(Arc::new(Mutex::new(files)))
    }
}

impl MemFiles {
    /// What is there after the machine dies now. The part of each file that
    /// was never synced is kept or lost as a whole: `keep` says which.
    #[must_use]
    pub fn after_crash(&self, keep: bool) -> MemFiles {
        let mut left = MemFiles::default();
        for (name, bytes) in &self.files {
            let safe = self.synced.get(name).copied();
            let kept = if keep { Some(bytes.len()) } else { safe };
            // Neither synced nor kept: not even the name is there.
            if let Some(len) = kept {
                left.files.insert(name.clone(), bytes[..len].to_vec());
                left.synced.insert(name.clone(), len);
            }
        }
        left
    }

    /// Takes `wanted` steps, or as many as are left.
    fn burn(&mut self, wanted: u64) -> u64 {
        let taken = self.fuse.map_or(wanted, |left| left.min(wanted));
        self.steps += taken;
        if let Some(left) = &mut self.fuse {
            *left -= taken;
        }
        taken
    }

    fn step(&mut self) -> io::Result<()> {
        if self.burn(1) == 1 {
            Ok(())
        } else {
            Err(io::Error::other("the machine is gone"))
        }
    }

    fn get(&self, name: &str) -> io::Result<&Vec<u8>> {
        self.files
            .get(name)
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

impl MemDisk {
    /// The files, for looking at and for damaging.
    pub fn files(&self) -> MutexGuard<'_, MemFiles> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Disk for MemDisk {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let mut disk = self.files();
        disk.step()?;
        let taken = usize::try_from(disk.burn(bytes.len() as u64)).unwrap_or(bytes.len());
        let file = disk.files.entry(name.to_owned()).or_default();
        file.extend_from_slice(&bytes[..taken]);
        if taken < bytes.len() {
            return Err(io::Error::other("the machine is gone"));
        }
        Ok(())
    }

    fn sync(&self, name: &str) -> io::Result<()> {
        let mut disk = self.files();
        disk.step()?;
        let len = disk.get(name)?.len();
        disk.synced.insert(name.to_owned(), len);
        Ok(())
    }

    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        let from = usize::try_from(at).unwrap_or(usize::MAX);
        let disk = self.files();
        let part = disk
            .get(name)?
            .get(from..from.saturating_add(into.len()))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        into.copy_from_slice(part);
        Ok(())
    }

    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        Ok(self.files().files.get(name).map(|bytes| bytes.len() as u64))
    }

    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.files().files.keys().cloned().collect())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut disk = self.files();
        disk.step()?;
        let bytes = disk.get(from)?.clone();
        let synced = disk.synced.remove(from).unwrap_or(0);
        disk.files.remove(from);
        disk.files.insert(to.to_owned(), bytes);
        disk.synced.insert(to.to_owned(), synced);
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let mut disk = self.files();
        disk.step()?;
        disk.files.remove(name);
        disk.synced.remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directorys_name_is_durable_before_what_is_in_it_counts() {
        let name = format!("laicai-disk-name-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let disk = FileDisk::open(&path).unwrap();
        disk.append("one", b"something").unwrap();
        disk.sync("one").unwrap();
        assert!(!disk.listed.load(Ordering::Acquire));
        disk.rename("one", "other").unwrap();
        assert!(disk.listed.load(Ordering::Acquire));
        std::fs::remove_dir_all(path).unwrap();
    }
}
