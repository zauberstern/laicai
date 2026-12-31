//! A disk that is photographed at some moment of the work done on it, so a
//! simulated machine can die there while the real one carries on.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laicai_book::store::disk::{Disk, MemDisk, MemFiles};

use crate::rng::Rng;

/// A [`MemDisk`] and a camera. A clone is the same disk.
#[derive(Clone, Debug)]
pub(crate) struct Camera(Arc<Mutex<Film>>);

#[derive(Debug)]
struct Film {
    disk: MemDisk,
    rng: Rng,
    /// Moments there have been since the film was changed.
    moments: u64,
    /// The moment a tape asks for, or the last one before it.
    wanted: Option<u64>,
    photo: MemFiles,
}

impl Film {
    /// Every moment is as likely as any other to be the one kept, unless a
    /// tape has said which.
    fn moment(&mut self) {
        self.moments += 1;
        let keep = match self.wanted {
            Some(wanted) => self.moments <= wanted,
            None => self.rng.below(self.moments) == 0,
        };
        if keep {
            self.photo = self.disk.files().clone();
        }
    }
}

impl Camera {
    pub(crate) fn new(rng: Rng) -> Camera {
        Camera(Arc::new(Mutex::new(Film {
            disk: MemDisk::default(),
            wanted: rng.is_taped().then_some(1),
            rng,
            moments: 0,
            photo: MemFiles::default(),
        })))
    }

    fn film(&self) -> MutexGuard<'_, Film> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts over: the photo will be of a moment from now on, this one
    /// included.
    pub(crate) fn rewind(&self) {
        let mut film = self.film();
        film.moments = 0;
        if film.rng.is_taped() {
            film.wanted = Some(1 + film.rng.below(64));
        }
        film.moment();
    }

    /// The files at one moment since [`Camera::rewind`].
    pub(crate) fn photo(&self) -> MemFiles {
        self.film().photo.clone()
    }

    /// The files now.
    pub(crate) fn files(&self) -> MemFiles {
        self.film().disk.files().clone()
    }
}

impl Disk for Camera {
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        // Two halves, for the machine to die between.
        let (one, two) = bytes.split_at(bytes.len() / 2);
        for part in [one, two] {
            let mut film = self.film();
            film.disk.append(name, part)?;
            film.moment();
        }
        Ok(())
    }

    fn sync(&self, name: &str) -> io::Result<()> {
        let mut film = self.film();
        film.disk.sync(name)?;
        film.moment();
        Ok(())
    }

    fn read(&self, name: &str, at: u64, into: &mut [u8]) -> io::Result<()> {
        self.film().disk.read(name, at, into)
    }

    fn len(&self, name: &str) -> io::Result<Option<u64>> {
        Disk::len(&self.film().disk, name)
    }

    fn names(&self) -> io::Result<Vec<String>> {
        self.film().disk.names()
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut film = self.film();
        film.disk.rename(from, to)?;
        film.moment();
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let mut film = self.film();
        film.disk.remove(name)?;
        film.moment();
        Ok(())
    }
}
