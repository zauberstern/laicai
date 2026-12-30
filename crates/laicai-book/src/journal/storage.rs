//! Where a journal's bytes are: a file, or memory.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::skim::Peek;
use super::{AHEAD, SMALL};

/// Where frames go. A file in production; memory in the simulator, where the
/// storage can be told to tear, flip bits or fail its syncs.
pub trait Storage {
    /// Appends bytes at the end.
    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Makes everything appended so far durable.
    fn sync(&mut self) -> io::Result<()>;
    /// Reads the whole contents.
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        self.read_from(0)
    }
    /// Reads the contents after the first `offset` bytes. If there are not
    /// that many it fails with [`io::ErrorKind::UnexpectedEof`].
    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>>;
    /// Another way to look at the contents, for whoever cannot wait until
    /// this one is free, if there is one.
    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(None)
    }
    /// Cuts the contents down to `len` bytes.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

/// A journal file on disk.
#[derive(Debug)]
pub struct FileStorage {
    pub(super) file: File,
    /// Where the next bytes go.
    pub(super) end: u64,
    /// The file's length: zeros from `end` on.
    pub(super) len: u64,
    /// The directory that lists the file, until that is known to be durable.
    pub(super) listed: Option<PathBuf>,
}

impl FileStorage {
    /// Opens or creates the journal file, for this process alone to write.
    /// Its name is made durable with the first bytes that are: a start that
    /// writes nothing does not wait for that.
    ///
    /// # Errors
    ///
    /// Also if another process is writing it. See [`claim`].
    pub fn open(path: &Path) -> io::Result<FileStorage> {
        let mut options = OpenOptions::new();
        let file = options.read(true).write(true).create(true).open(path)?;
        claim(&file)?;
        FileStorage::over(file, path)
    }

    /// Opens a journal that is there, to read it. Another process can be
    /// writing it meanwhile, and writing to this fails.
    pub fn look(path: &Path) -> io::Result<FileStorage> {
        FileStorage::over(File::open(path)?, path)
    }

    pub(super) fn over(file: File, path: &Path) -> io::Result<FileStorage> {
        let len = file.metadata()?.len();
        Ok(FileStorage {
            file,
            end: len,
            len,
            listed: Some(parent(path).to_owned()),
        })
    }

    pub(super) fn sync_name(&mut self) -> io::Result<()> {
        if let Some(dir) = &self.listed {
            sync_dir(dir)?;
        }
        self.listed = None;
        Ok(())
    }
}

/// Makes this process the only one to write `file`, until it closes it or
/// dies. Readers are not stopped, and a file system without locks is taken as
/// it is.
///
/// # Errors
///
/// [`io::ErrorKind::WouldBlock`] if another has it.
pub fn claim(file: &File) -> io::Result<()> {
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "another process is writing it; run one at a time",
        )),
        // Network file systems say in several ways that they cannot.
        Ok(()) | Err(TryLockError::Error(_)) => Ok(()),
    }
}

/// Opens a file to read and append, creating it if need be, and syncs its
/// directory: after a power cut a new file whose name was never synced can be
/// gone with all that was in it.
pub fn open_appendable(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let file = options.read(true).append(true).create(true).open(path)?;
    sync_dir(parent(path))?;
    Ok(file)
}

/// The directory that lists a file.
fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if parent != Path::new("") => parent,
        _ => Path::new("."),
    }
}

/// Only Unix lets a directory be opened and synced.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

impl Storage for FileStorage {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(bytes)?;
        self.end += bytes.len() as u64;
        if self.end > self.len {
            self.len = self.end;
            if bytes.len() <= SMALL {
                self.file.write_all(&vec![0; AHEAD])?;
                self.len += AHEAD as u64;
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()?;
        self.sync_name()
    }

    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>> {
        if offset > self.file.metadata()?.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut buf = Vec::new();
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    #[cfg(unix)]
    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(Some(Box::new(self.file.try_clone()?)))
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)?;
        (self.end, self.len) = (len, len);
        self.file.sync_all()?;
        self.sync_name()
    }
}

/// A journal kept in memory.
#[derive(Clone, Debug, Default)]
pub struct MemStorage {
    /// The bytes, exposed so tests and the simulator can damage them.
    pub bytes: Vec<u8>,
}

impl Storage for MemStorage {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn read_from(&mut self, offset: u64) -> io::Result<Vec<u8>> {
        let from = usize::try_from(offset).unwrap_or(usize::MAX);
        let rest = self.bytes.get(from..);
        rest.map(<[u8]>::to_vec)
            .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn peek(&self) -> io::Result<Option<Box<dyn Peek>>> {
        Ok(Some(Box::new(self.bytes.clone())))
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.bytes
            .truncate(usize::try_from(len).unwrap_or(usize::MAX));
        Ok(())
    }
}
