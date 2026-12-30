//! The other end: a machine that keeps a copy.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laicai_book::journal::{claim, open_appendable};
use laicai_wire::quorum::Held;

use super::note::{claimed, cut, kept, look, note_down, settle};
use super::{COUNTED, HELLO, PIECE, WORD, Who, digest_since, named, pair, read_pair};
use crate::args::Args;

/// Who a replica is writing for.
struct Place {
    /// What tells this replica from every other.
    pub(super) who: Who,
    /// The line to the server that is written for, and which one it is.
    pub(super) served: Mutex<(u64, Option<TcpStream>)>,
    /// Held by whoever writes to the files.
    pub(super) files: Mutex<()>,
    /// What standard error was last told.
    pub(super) said: Mutex<String>,
}

/// `laicai replica`: holds copies of a server's journal and log in `to`,
/// and takes what the server at the other end of `listen` sends. With
/// no address, says what the copies hold, changes nothing, and ends.
pub(crate) fn replica(args: &Args) -> Result<(), String> {
    let to = args
        .flag("--to")
        .ok_or("replica of what? give --to <directory>")?;
    let Some(listen) = args.flag("--listen") else {
        std::fs::metadata(to).map_err(|e| format!("{to}: {e}"))?;
        let (held, _) = look(Path::new(to))?;
        println!(
            "{to}: {} bytes of the journal and {} of the log",
            held.0, held.1
        );
        return Ok(());
    };
    // The address first: a second replica started on the same one by
    // mistake ends here, having touched nothing.
    let door = TcpListener::bind(listen).map_err(|e| format!("{listen}: {e}"))?;
    std::fs::create_dir_all(to).map_err(|e| format!("{to}: {e}"))?;
    let _claimed = claimed(Path::new(to))?;
    let (held, _) = look(Path::new(to))?;
    settle(Path::new(to), held)?;
    let at = door.local_addr().map_err(|e| e.to_string())?;
    eprintln!(
        "laicai: replica at {at}, keeping {to}: {} bytes of the journal and {} of the log",
        held.0, held.1
    );
    let mut who = Who::default();
    for half in who.chunks_mut(8) {
        // The standard library seeds each of these from the system's chance.
        let drawn = RandomState::new().build_hasher().finish();
        half.copy_from_slice(&drawn.to_le_bytes());
    }
    let place = Arc::new(Place {
        who,
        served: Mutex::default(),
        files: Mutex::default(),
        said: Mutex::default(),
    });
    for stream in door.incoming() {
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let (to, place) = (PathBuf::from(to), Arc::clone(&place));
        std::thread::spawn(move || {
            let why = keep(&stream, &to, &place).err().unwrap_or_default();
            let mut said = place.said.lock().unwrap_or_else(PoisonError::into_inner);
            // Once, however often the server knocks.
            if !why.is_empty() && *said != why {
                eprintln!("laicai: replica: {why}; waiting for the server to come again");
            }
            *said = why;
            drop(said);
            // Whoever is at the other end learns that nothing more
            // comes of this line.
            let _ = stream.shutdown(Shutdown::Both);
        });
    }
    Ok(())
}

/// What a replica said it holds and has, and from where the server
/// that took it up goes on.
type Greeted = ((Held, Held), Held);

/// Says what is held to whoever knocked. If that is a server that will
/// write here: what was said, and from where it goes on.
fn greet(mut stream: &TcpStream, to: &Path, who: Who) -> Result<Option<Greeted>, String> {
    let wire = |e: io::Error| e.to_string();
    let [journal, log, _] = kept(to);
    stream.set_nodelay(true).map_err(wire)?;
    stream.set_read_timeout(Some(WORD)).map_err(wire)?;
    let seen = look(to)?;
    let (held, has) = seen;
    let mut hello = HELLO.to_vec();
    for state in [held, has] {
        hello.extend_from_slice(&pair(state));
        hello.extend_from_slice(&digest_since(&journal, &log, held, state).map_err(wire)?.0);
    }
    hello.extend_from_slice(&who);
    stream.write_all(&hello).map_err(wire)?;
    let mut taken = [0; 1];
    match stream.read_exact(&mut taken) {
        Ok(()) if taken[0] == 1 => Ok(Some((seen, has))),
        Ok(()) if taken[0] == 2 => Ok(Some((seen, held))),
        Ok(()) if taken[0] == COUNTED => Err(
            "a server that is written for already came by another address too: it counts this \
             replica once"
                .into(),
        ),
        Ok(()) => Err(
            "a server came that will not write here: these copies are not the beginning of \
             its files"
                .into(),
        ),
        // Nobody who had anything to say.
        Err(_) => Ok(None),
    }
}

/// Says what is held to whoever knocked, and takes what a server sends for as
/// long as it sends. A server that is taken up replaces the one before, which
/// may be gone without having said so. Whoever only knocks, or is refused,
/// replaces nobody.
fn keep(mut stream: &TcpStream, to: &Path, place: &Place) -> Result<(), String> {
    let wire = |e: io::Error| e.to_string();
    let [journal, log, note] = kept(to);
    let Some((seen, from)) = greet(stream, to, place.who)? else {
        return Ok(());
    };
    let held = seen.0;
    let mine = {
        let mut served = place.served.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = served.1.take() {
            let _ = before.shutdown(Shutdown::Both);
        }
        served.0 += 1;
        served.1 = Some(stream.try_clone().map_err(wire)?);
        served.0
    };
    // The one before leaves the files before this one touches them.
    let _files = place.files.lock().unwrap_or_else(PoisonError::into_inner);
    let still = place
        .served
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .0
        == mine;
    // What was said to the server was true when it was said. If the one
    // before wrote more since, the server comes again and hears anew.
    if !still || look(to)? != seen {
        return Ok(());
    }
    cut(to, from)?;
    let mut files = [
        open_appendable(&journal).map_err(named(&journal))?,
        open_appendable(&log).map_err(named(&log))?,
    ];
    // Copies that were put here by hand were synced by nobody.
    for (file, path) in files.iter().zip([&journal, &log]) {
        claim(file)
            .and_then(|()| file.sync_all())
            .map_err(named(path))?;
    }
    let mut noting = open_appendable(&note).map_err(named(&note))?;
    // Anew, since a note that was being added to when the power went
    // may end in half a line.
    note_down(&mut noting, &note, held, true).map_err(named(&note))?;
    stream.set_read_timeout(None).map_err(wire)?;
    let (mut held, mut has) = (held, from);
    loop {
        let mut front = [0; 25];
        if stream.read_exact(&mut front).is_err() {
            return Ok(());
        }
        let after = read_pair(&front);
        if after != has {
            return Err(format!(
                "the server sent what follows {} and {} bytes, and {} and {} are here",
                after.0, after.1, has.0, has.1
            ));
        }
        let size = |bytes: &[u8]| {
            let mut four = [0; 4];
            four.copy_from_slice(&bytes[..4]);
            u64::from(u32::from_le_bytes(four))
        };
        let sizes = [size(&front[16..]), size(&front[20..])];
        if sizes[0] > PIECE || sizes[1] > PIECE {
            return Err("the server sent a piece larger than any it sends".into());
        }
        for ((file, size), path) in files.iter_mut().zip(sizes).zip([&journal, &log]) {
            let mut bytes = Vec::new();
            if stream.take(size).read_to_end(&mut bytes).is_err() || bytes.len() as u64 != size {
                return Ok(());
            }
            file.write_all(&bytes).map_err(named(path))?;
        }
        // Each piece is on the disk before the next is taken, so that
        // after a power cut only the last can be damaged.
        if sizes != [0, 0] {
            for (file, path) in files.iter().zip([&journal, &log]) {
                if let Err(e) = file.sync_data() {
                    // What a failed sync leaves may never reach the
                    // disk and still read back well: it is taken away,
                    // and sent again.
                    cut(to, held)?;
                    return Err(named(path)(e));
                }
            }
        }
        has = (has.0 + sizes[0], has.1 + sizes[1]);
        if front[24] != 1 {
            continue;
        }
        if has != held {
            // Both files first, then the note that they count, then word.
            held = has;
            note_down(&mut noting, &note, held, false).map_err(named(&note))?;
        }
        if stream.write_all(&pair(held)).is_err() {
            return Ok(());
        }
    }
}
