//! `laicai follow`: keep a checked copy of a server's journal and archive.
//!
//! Both files only ever grow, so a copy is kept current by appending what
//! is new. What makes this more than `cp` is that nothing is appended
//! unchecked: the journal must replay to a book whose invariants hold, the
//! archive must audit under the notary's key, and each must still begin
//! with exactly what was copied before. A source that fails any of these is
//! reported and the copy is left as it was, so the copy is always a state
//! the server really passed through and can be served from.
//!
//! Given both files, it copies the log first and the journal only as far as
//! the copied log vouches for it, so that the two copies open together.
//!
//! It copies after the fact. An answer acknowledged since the last pass is
//! not in the copy yet, and this does not pretend otherwise.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use laicai_book::journal::{claim, open_appendable, whole_len};
use laicai_book::{Book, Journal, MemStorage, Position};
use laicai_seal::archive;
use laicai_wire::gateway::last_position;

use crate::agree::claimed;
use crate::args::{Args, read_bytes};

/// How much of `source` is good, and a line about what it holds.
type Checked = Result<(usize, String), String>;

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let to = args
        .flag("--to")
        .ok_or("--to names the directory the copy is kept in")?;
    let journal = args.flag("--journal");
    let log = args
        .flag("--archive")
        .map(|path| args.notary().map(|key| (path, key)))
        .transpose()?;
    if journal.is_none() && log.is_none() {
        return Err("follow what? give --journal, --archive, or both".into());
    }
    let every = args.number("--every")?;
    std::fs::create_dir_all(to).map_err(|e| format!("{to}: {e}"))?;
    let _claimed = claimed(Path::new(to))?;
    loop {
        let mut vouched = None;
        if let Some((from, notary)) = &log {
            bring_up(from, &Path::new(to).join("answers.log"), |bytes| {
                let checked = check_archive(bytes, notary)?;
                vouched = last_position(&bytes[..checked.0]);
                Ok(checked)
            })?;
        }
        if let Some(from) = journal {
            bring_up(from, &Path::new(to).join("books.journal"), |bytes| {
                check_journal(bytes, vouched)
            })?;
        }
        let Some(seconds) = every else {
            return Ok(());
        };
        std::thread::sleep(Duration::from_secs(seconds));
    }
}

/// Appends to `copy` whatever `from` has gained and `check` vouches for.
fn bring_up(from: &str, copy: &Path, check: impl FnOnce(&[u8]) -> Checked) -> Result<(), String> {
    let source = read_bytes(from)?;
    // A server that was started on the copy has it from then on.
    let failed = |e| format!("{}: {e}", copy.display());
    let ours = match File::open(copy) {
        Ok(file) => claim(&file).map_err(failed).map(|()| Some(file))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(failed(e)),
    };
    let held = match std::fs::read(copy) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("{}: {e}", copy.display())),
    };
    let (good, holds) = check(&source).map_err(|e| format!("{from}: {e}; nothing was copied"))?;
    if held.len() > good || source[..held.len()] != held {
        return Err(format!(
            "{from} no longer begins with the {} bytes copied from it before: it is another \
             file, or its history was rewritten; nothing was copied",
            held.len()
        ));
    }
    let mut file = open_appendable(copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    if ours.is_none() {
        claim(&file).map_err(failed)?;
    }
    file.write_all(&source[held.len()..good])
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{}: {e}", copy.display()))?;
    println!(
        "{}: {} new bytes; {holds}",
        copy.display(),
        good - held.len()
    );
    Ok(())
}

fn check_journal(bytes: &[u8], vouched: Option<Position>) -> Checked {
    let good = whole_len(bytes, vouched).map_err(|e| e.to_string())?;
    let storage = MemStorage {
        bytes: bytes[..good].to_vec(),
    };
    let (_, found) = Journal::open(storage).map_err(|e| e.to_string())?;
    let mut book = Book::new();
    for command in &found.commands {
        book.execute(command);
    }
    book.check()
        .map_err(|broken| format!("replays to a book that does not hold: {broken:?}"))?;
    Ok((
        good,
        format!(
            "{} commands, state {}",
            found.commands.len(),
            book.digest().to_hex()
        ),
    ))
}

fn check_archive(bytes: &[u8], notary: &VerifyingKey) -> Checked {
    let promised = archive::recover(bytes, notary).map_err(|e| e.to_string())?;
    let audit = archive::audit(&bytes[..promised], notary).map_err(|e| e.to_string())?;
    Ok((
        promised,
        format!("{} entries under {} heads", audit.entries, audit.heads),
    ))
}
