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
//! It copies after the fact. An answer acknowledged since the last pass is
//! not in the copy yet, and this does not pretend otherwise.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use laicai_book::{Book, Journal, MemStorage};
use laicai_seal::archive;

/// How much of `source` is good, and a line about what it holds.
type Checked = Result<(usize, String), String>;

pub(crate) fn run(
    journal: Option<&str>,
    log: Option<(&str, VerifyingKey)>,
    to: &str,
    every: Option<u64>,
) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{to}: {e}"))?;
    loop {
        if let Some(from) = journal {
            bring_up(from, &Path::new(to).join("books.journal"), check_journal)?;
        }
        if let Some((from, notary)) = &log {
            bring_up(from, &Path::new(to).join("answers.log"), |bytes| {
                check_archive(bytes, notary)
            })?;
        }
        let Some(seconds) = every else {
            return Ok(());
        };
        std::thread::sleep(Duration::from_secs(seconds));
    }
}

/// Appends to `copy` whatever `from` has gained and `check` vouches for.
fn bring_up(from: &str, copy: &Path, check: impl Fn(&[u8]) -> Checked) -> Result<(), String> {
    let source = std::fs::read(from).map_err(|e| format!("{from}: {e}"))?;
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
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(copy)
        .map_err(|e| format!("{}: {e}", copy.display()))?;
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

fn check_journal(bytes: &[u8]) -> Checked {
    let storage = MemStorage {
        bytes: bytes.to_vec(),
    };
    let (_, found) = Journal::open(storage).map_err(|e| e.to_string())?;
    let mut book = Book::new();
    for command in &found.commands {
        book.execute(command);
    }
    book.check()
        .map_err(|broken| format!("replays to a book that does not hold: {broken:?}"))?;
    let torn = usize::try_from(found.torn_bytes).map_err(|_| "torn tail out of range")?;
    Ok((
        bytes.len() - torn,
        format!(
            "{} commands, state {}",
            found.commands.len(),
            book.digest().to_hex()
        ),
    ))
}

fn check_archive(bytes: &[u8], notary: &VerifyingKey) -> Checked {
    let promised = archive::signed_prefix(bytes);
    let audit = archive::audit(&bytes[..promised], notary).map_err(|e| format!("{e:?}"))?;
    Ok((
        promised,
        format!("{} entries under {} heads", audit.entries, audit.heads),
    ))
}
