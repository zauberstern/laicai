//! What a replica holds on its disk: the copy, and the note of how much of it counts.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use laicai_book::journal::{claim, open_appendable, whole_len};
use laicai_core::digest::Domain;
use laicai_wire::quorum::Held;

use super::{len, named, pair, read_pair};

/// How much of the end of each file stands for all of it when two
/// machines compare what they hold. The end of the log is a signed head
/// over everything before it, in both files.
pub(super) const END: u64 = 64 << 10;

/// The note a replica keeps of how much it last said it holds.
const NOTE: &str = "replica.held";

/// One line of the note: two lengths and a digest of them.
const LINE: usize = 48;

/// The two files a replica keeps in `to`, and its note.
pub(super) fn kept(to: &Path) -> [PathBuf; 3] {
    ["books.journal", "answers.log", NOTE].map(|name| to.join(name))
}

/// One line of the note.
fn line(held: Held) -> [u8; LINE] {
    let mut line = [0; LINE];
    line[..16].copy_from_slice(&pair(held));
    line[16..].copy_from_slice(
        &Domain::Archive
            .hash_parts(&[NOTE.as_bytes(), &pair(held)])
            .0,
    );
    line
}

/// How much the note at `note` says is held, if it says: its last line
/// that is whole. A line the power went out over is none.
fn noted(note: &Path) -> Result<Option<Held>, String> {
    match std::fs::read(note) {
        Ok(bytes) => Ok(bytes
            .as_chunks::<LINE>()
            .0
            .iter()
            .rev()
            .find(|found| **found == line(read_pair(&found[..])))
            .map(|found| read_pair(&found[..]))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(named(note)(e)),
    }
}

/// Makes the names in a directory last through a power cut: a file
/// that was made, renamed or taken away there.
fn sync_names(dir: &Path) -> io::Result<()> {
    // Elsewhere a directory cannot be opened to be synced.
    if cfg!(unix) {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Writes down that `held` is held. The note is small and written anew
/// each time it has grown long.
pub(super) fn note_down(note: &mut File, at: &Path, held: Held, anew: bool) -> io::Result<()> {
    if anew || note.metadata()?.len() >= 64 << 10 {
        let fresh = at.with_extension("new");
        std::fs::write(&fresh, line(held))?;
        File::open(&fresh)?.sync_all()?;
        std::fs::rename(&fresh, at)?;
        if let Some(dir) = at.parent() {
            sync_names(dir)?;
        }
        *note = open_appendable(at)?;
        return Ok(());
    }
    note.write_all(&line(held))?;
    note.sync_data()
}

/// What the copies in `to` hold, which the note says and which counts, and
/// what they have, which is all that lies there. Copies without a note are a
/// server's own files, or new, and count up to their journal's last whole
/// record.
pub(super) fn look(to: &Path) -> Result<(Held, Held), String> {
    let [journal, log, note] = kept(to);
    // The note first: a replica that is writing meanwhile adds to the
    // files before it adds to the note.
    let noted = noted(&note)?;
    let has = (
        len(&journal).map_err(named(&journal))?,
        len(&log).map_err(named(&log))?,
    );
    if let Some(held) = noted {
        if has.0 < held.0 || has.1 < held.1 {
            return Err(format!(
                "{} holds less than it said it held ({} and {} bytes, not {} and {}): empty it, \
                 or put a current replica's files there",
                to.display(),
                has.0,
                has.1,
                held.0,
                held.1
            ));
        }
        return Ok((held, has));
    }
    let bytes = if has.0 == 0 {
        Vec::new()
    } else {
        std::fs::read(&journal).map_err(named(&journal))?
    };
    // What cannot be read as a journal is left for the server to refuse.
    let whole = whole_len(&bytes, None).map_or(has.0, |whole| whole as u64);
    Ok(((whole, has.1), (whole, has.1)))
}

/// Makes the two files in `to` as long as `this` says, which is never
/// longer than they are.
pub(super) fn cut(to: &Path, this: Held) -> Result<(), String> {
    let [journal, log, _] = kept(to);
    for (path, len) in [(&journal, this.0), (&log, this.1)] {
        if self::len(path).map_err(named(path))? == len {
            continue;
        }
        let file = File::options()
            .write(true)
            .open(path)
            .map_err(named(path))?;
        file.set_len(len)
            .and_then(|()| file.sync_all())
            .map_err(named(path))?;
    }
    Ok(())
}

/// A server is being started on files that may be a replica's copies:
/// makes them what the replica last said it held, and takes its note
/// away, since from here on they are a server's.
pub(crate) fn no_longer_a_replica(journal: Option<&str>, log: Option<&str>) -> Result<(), String> {
    // Where a file really lies, whatever name or link it was given by.
    let really = |path: &str| {
        let path = Path::new(path);
        std::fs::canonicalize(path).unwrap_or_else(|_| {
            let dir = match path.parent() {
                Some(parent) if parent != Path::new("") => parent,
                _ => Path::new("."),
            };
            let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
            path.file_name()
                .map_or_else(|| dir.clone(), |name| dir.join(name))
        })
    };
    let (journal, log) = (journal.map(really), log.map(really));
    // Either file can lie in a replica's directory.
    let mut to = None;
    for dir in [&journal, &log]
        .into_iter()
        .flatten()
        .filter_map(|path| path.parent())
    {
        let note = dir.join(NOTE);
        if note.try_exists().map_err(named(&note))? {
            to = Some(dir.to_owned());
            break;
        }
    }
    let Some(to) = to else {
        return Ok(());
    };
    let to = to.as_path();
    let [ours, theirs, note] = kept(to);
    if !(journal.as_deref() == Some(&ours) && log.as_deref() == Some(&theirs)) {
        return Err(format!(
            "{} holds a replica's copies, which are books.journal and answers.log there, both \
             or neither: serve with --journal and --archive naming the two, or copy them \
             elsewhere without its note",
            to.display()
        ));
    }
    // Nothing is taken from under a replica that still runs.
    let _claimed = claimed(to)?;
    let (held, _) = look(to)?;
    cut(to, held)?;
    std::fs::remove_file(&note)
        .and_then(|()| sync_names(to))
        .map_err(named(&note))?;
    eprintln!(
        "laicai: {} held a replica's copies: {} bytes of the journal and {} of the log, as it \
         last said; they are this server's files now",
        to.display(),
        held.0,
        held.1
    );
    Ok(())
}

/// Claims the directory `to` for one that keeps copies there, as long as
/// this is kept. A server claims it when it takes a replica's over.
pub(crate) fn claimed(to: &Path) -> Result<Option<File>, String> {
    // Elsewhere a directory cannot be opened.
    if !cfg!(unix) {
        return Ok(None);
    }
    let dir = File::open(to).map_err(named(to))?;
    match claim(&dir) {
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Err(format!(
            "{}: another process keeps its copies here; stop it first",
            to.display()
        )),
        Err(e) => Err(named(to)(e)),
        Ok(()) => Ok(Some(dir)),
    }
}

/// Before a replica says anything of copies that have no note: they
/// were put there by hand and synced by nobody, so they are synced, and
/// noted as what is held, before any server hears of them.
pub(super) fn settle(to: &Path, held: Held) -> Result<(), String> {
    let [journal, log, note] = kept(to);
    if note.try_exists().map_err(named(&note))? {
        return Ok(());
    }
    for path in [&journal, &log] {
        // A server that still writes them would not know them for copies.
        open_appendable(path)
            .and_then(|file| claim(&file).and_then(|()| file.sync_all()))
            .map_err(named(path))?;
    }
    let mut noting = open_appendable(&note).map_err(named(&note))?;
    note_down(&mut noting, &note, held, true).map_err(named(&note))
}
