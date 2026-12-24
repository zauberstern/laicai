//! `serve --replicas` and `laicai replica`: a record counts as kept once
//! enough machines hold it.
//!
//! The server writes each flush to its own journal and log, as it always
//! did, and syncs. Then the same bytes go to the machines named with
//! `--replicas`, each of which appends them to its copies, syncs, notes
//! how much it now holds, and says so. Only when the machines that hold
//! the flush are enough between them does `persist` return, and nothing
//! is answered before it does. What "enough" means is `--agree`: see
//! [`laicai_wire::quorum`].
//!
//! Each replica has a worker of its own here, so one that is slow, far
//! behind or gone is in nobody's way: the flush waits for enough of
//! them, not for all.
//!
//! A replica's copies are the two files under the names `laicai follow`
//! gives them, and beside them a note of how much of both it last said
//! it holds. Only that much counts. The server sends a flush in pieces
//! and a replica can be cut off between two of them; what lies beyond
//! the note is cut away when the server comes again, so what a replica
//! holds is always a state the server was in, journal and log together,
//! and a server can be started from it.
//!
//! A replica that was away says what it has when it comes back and is
//! sent the rest. One whose copies are not the beginning of this
//! server's files, or are longer than them, is not written to and does
//! not count: it holds another history, and the operator has to say
//! which is the true one.
//!
//! There is no vote here. Which machine takes the bookings is the
//! operator's word, and so is the moment another takes over; what the
//! rule gives the operator is which copies they may take over from.
//! A server that cannot reach enough machines stops without answering,
//! as it does when its own disk fails: the flush is on its disk, nobody
//! was told of it, and whether it stands is settled when the machines
//! meet again.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laicai_book::journal::{open_appendable, whole_len};
use laicai_core::Digest;
use laicai_core::digest::Domain;
use laicai_wire::quorum::{self, Agreement, FIRST, Held, Member, Members, Progress};

/// What a replica says first, before its lengths.
const HELLO: &[u8; 12] = b"laicai-rep-2";
/// The most of each file that goes in one piece.
const PIECE: u64 = 4 << 20;
/// How long a machine that does not answer is left alone before it is
/// tried again, and one that holds another history.
const LEFT_ALONE: Duration = Duration::from_millis(500);
const REFUSED: Duration = Duration::from_secs(5);
/// How long to wait for a machine to take a connection.
const KNOCK: Duration = Duration::from_millis(500);
/// How long a machine may take over one piece before it is given up
/// for now. Only its own worker waits that long.
const SLOW: Duration = Duration::from_secs(30);
/// How much of the end of each file stands for all of it when two
/// machines compare what they hold. The end of the log is a signed head
/// over everything before it, in both files.
const END: u64 = 64 << 10;
/// The note a replica keeps of how much it last said it holds.
const NOTE: &str = "replica.held";

fn named(path: &Path) -> impl Fn(io::Error) -> String {
    let path = path.to_owned();
    move |e| format!("{}: {e}", path.display())
}

fn len(path: &Path) -> io::Result<u64> {
    match std::fs::metadata(path) {
        Ok(found) => Ok(found.len()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

fn number(bytes: &[u8]) -> u64 {
    let mut eight = [0; 8];
    eight.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(eight)
}

fn pair(held: Held) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&held.0.to_le_bytes());
    bytes[8..].copy_from_slice(&held.1.to_le_bytes());
    bytes
}

/// The `most` bytes of the file at `path` from `from` on.
fn part(path: &Path, from: u64, most: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if most > 0 {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(from))?;
        file.take(most).read_to_end(&mut bytes)?;
    }
    if bytes.len() as u64 == most {
        Ok(bytes)
    } else {
        Err(io::Error::other(format!(
            "{} is shorter than {} bytes",
            path.display(),
            from + most
        )))
    }
}

/// One digest that stands for the first `held` bytes of both files:
/// their lengths, and the end of each.
fn digest(journal: &Path, log: &Path, held: Held) -> io::Result<Digest> {
    let end = |path: &Path, len: u64| part(path, len.saturating_sub(END), len.min(END));
    Ok(Domain::Archive.hash_parts(&[&pair(held), &end(journal, held.0)?, &end(log, held.1)?]))
}

/// What the workers and the server share.
#[derive(Default)]
struct Shared {
    /// How much of its files the server last made durable. Nothing
    /// until it has said so once.
    target: Option<Held>,
    progress: Progress,
}

type Meeting = Arc<(Mutex<Shared>, Condvar)>;

fn lock(meeting: &Meeting) -> MutexGuard<'_, Shared> {
    meeting.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The other machines, and the rule for when they are enough.
pub(crate) struct Agreeing {
    log: PathBuf,
    members: Members,
    enough: Agreement,
    /// Each replica's address, by which machine it is.
    addresses: Vec<(Member, String)>,
    meeting: Meeting,
    within: Duration,
}

impl Agreeing {
    /// What `--replicas`, `--group`, `--agree` and `--agree-within` ask
    /// for, for a server whose files are `journal` and `log`.
    pub(crate) fn open(
        replicas: &str,
        group: &str,
        agree: &str,
        within: u64,
        journal: &str,
        log: &str,
    ) -> Result<Agreeing, String> {
        let enough = quorum::named(agree)
            .ok_or_else(|| format!("--agree wants majority, group or all, got `{agree}`"))?;
        if within == 0 {
            return Err("--agree-within wants a second at least".into());
        }
        let mut groups = vec![(FIRST, group.to_owned())];
        let mut addresses = Vec::new();
        for (place, named) in replicas.split(',').enumerate() {
            let (address, at) = named.split_once('@').unwrap_or((named, group));
            if address.is_empty() || !address.contains(':') {
                return Err(format!(
                    "--replicas wants host:port[@group],..., got `{named}`"
                ));
            }
            let member = Member::try_from(place + 1).map_err(|_| "too many replicas")?;
            groups.push((member, at.to_owned()));
            addresses.push((member, address.to_owned()));
        }
        let members = Members::new(groups);
        // A setting under which this machine alone is enough would
        // answer with nothing held anywhere else, and look as if not.
        if enough(&members, &[FIRST].into()) {
            return Err(format!(
                "--agree {agree} would count a record as kept with this machine alone holding \
                 it: {}",
                if agree == "group" {
                    "no replica is in this machine's group; name it with --group and @group"
                } else {
                    "there is no other machine"
                }
            ));
        }
        eprintln!(
            "laicai: a record is kept once {} hold it, of {} machines",
            match agree {
                "group" => "more than half of this machine's group",
                "all" => "all",
                _ => "more than half",
            },
            members.len()
        );
        let meeting = Meeting::default();
        for (member, address) in &addresses {
            let worker = Worker {
                member: *member,
                address: address.clone(),
                journal: journal.into(),
                log: log.into(),
                meeting: Arc::clone(&meeting),
                said: None,
            };
            std::thread::spawn(move || worker.run());
        }
        Ok(Agreeing {
            log: log.into(),
            members,
            enough,
            addresses,
            meeting,
            within: Duration::from_secs(within),
        })
    }

    /// Returns once enough machines hold all that this one's log does,
    /// and the first `journal` bytes of its journal.
    ///
    /// # Errors
    ///
    /// They did not within the time allowed, or this machine's own log
    /// cannot be read.
    pub(crate) fn agree(&mut self, journal: u64) -> io::Result<()> {
        // The journal's file has room at its end that is not written
        // yet, so its length is not how much it holds.
        let held = (journal, len(&self.log)?);
        let until = Instant::now() + self.within;
        let mut shared = lock(&self.meeting);
        shared.target = Some(held);
        shared.progress.note(FIRST, held);
        self.meeting.1.notify_all();
        loop {
            if shared.progress.agreed_on(&self.members, self.enough, held) {
                return Ok(());
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            shared = self
                .meeting
                .1
                .wait_timeout(shared, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let with: Vec<&str> = self
            .addresses
            .iter()
            .filter(|(member, _)| {
                let has = shared.progress.of(*member);
                has.0 >= held.0 && has.1 >= held.1
            })
            .map(|(_, address)| address.as_str())
            .collect();
        Err(io::Error::other(format!(
            "the last records are on this machine and on {} of {} others ({}), which is not \
             enough to count as kept; nobody was told of them",
            with.len(),
            self.addresses.len(),
            if with.is_empty() {
                "none".to_owned()
            } else {
                with.join(", ")
            }
        )))
    }
}

/// What keeps one replica up to the server.
struct Worker {
    member: Member,
    address: String,
    journal: PathBuf,
    log: PathBuf,
    meeting: Meeting,
    /// What standard error was last told about this replica.
    said: Option<String>,
}

impl Worker {
    fn run(mut self) {
        loop {
            let target = self.target(None);
            match self.take_up(target) {
                Ok((stream, has)) => {
                    self.say(format!(
                        "holds {} bytes of the journal and {} of the log",
                        has.0, has.1
                    ));
                    {
                        let mut shared = lock(&self.meeting);
                        shared.progress.forget(self.member);
                        shared.progress.note(self.member, has);
                        self.meeting.1.notify_all();
                    }
                    let why = self.keep_up(&stream, has);
                    lock(&self.meeting).progress.forget(self.member);
                    self.say(why);
                    std::thread::sleep(LEFT_ALONE);
                }
                Err((why, pause)) => {
                    self.say(why);
                    std::thread::sleep(pause);
                }
            }
        }
    }

    /// Tells standard error something about this replica, once.
    fn say(&mut self, what: String) {
        if self.said.as_ref() != Some(&what) {
            eprintln!("laicai: replica {}: {what}", self.address);
            self.said = Some(what);
        }
    }

    /// What the server holds, once it has said so and it is not `but`.
    fn target(&self, but: Option<Held>) -> Held {
        let mut shared = lock(&self.meeting);
        loop {
            match shared.target {
                Some(target) if Some(target) != but => return target,
                _ => {
                    shared = self
                        .meeting
                        .1
                        .wait(shared)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }

    /// Knocks at the replica and hears what it holds, the server
    /// holding `held`. Failing that: why, and how long to leave it.
    fn take_up(&self, held: Held) -> Result<(TcpStream, Held), (String, Duration)> {
        let soon = |e: io::Error| (e.to_string(), LEFT_ALONE);
        let to = self
            .address
            .to_socket_addrs()
            .ok()
            .and_then(|mut found| found.next())
            .ok_or(("no such address".to_owned(), REFUSED))?;
        let mut stream = TcpStream::connect_timeout(&to, KNOCK).map_err(soon)?;
        stream.set_nodelay(true).map_err(soon)?;
        stream.set_read_timeout(Some(SLOW)).map_err(soon)?;
        stream.set_write_timeout(Some(SLOW)).map_err(soon)?;
        let mut hello = [0; 60];
        stream.read_exact(&mut hello).map_err(soon)?;
        if &hello[..12] != HELLO {
            return Err(("is not a laicai replica of this version".into(), REFUSED));
        }
        let has = (number(&hello[12..]), number(&hello[20..]));
        let refuse = |why: String| {
            let _ = (&stream).write_all(&[0]);
            Err((why, REFUSED))
        };
        if has.0 > held.0 || has.1 > held.1 {
            return refuse(format!(
                "holds more than this machine ({} and {} bytes, here {} and {}): it has \
                 records this one never had, and is left as it is",
                has.0, has.1, held.0, held.1
            ));
        }
        let same = digest(&self.journal, &self.log, has).map_err(soon)?;
        if same.0[..] != hello[28..] {
            return refuse(
                "holds another history: its copies are not the beginning of this machine's \
                 files, and it is left as it is"
                    .into(),
            );
        }
        stream.write_all(&[1]).map_err(soon)?;
        Ok((stream, has))
    }

    /// Sends the replica, which holds `sent`, whatever the server comes
    /// to hold, for as long as it takes it. Then: why it no longer does.
    fn keep_up(&self, mut stream: &TcpStream, mut sent: Held) -> String {
        loop {
            let target = self.target(Some(sent));
            if target.0 < sent.0 || target.1 < sent.1 {
                return "this machine's files are shorter than they were".into();
            }
            while sent != target {
                let sizes = (
                    (target.0 - sent.0).min(PIECE),
                    (target.1 - sent.1).min(PIECE),
                );
                let read = part(&self.journal, sent.0, sizes.0)
                    .and_then(|journal| Ok((journal, part(&self.log, sent.1, sizes.1)?)));
                let (of_journal, of_log) = match read {
                    Ok(parts) => parts,
                    Err(e) => return e.to_string(),
                };
                let next = (sent.0 + sizes.0, sent.1 + sizes.1);
                let mut piece = pair(sent).to_vec();
                for bytes in [&of_journal, &of_log] {
                    piece.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(0).to_le_bytes());
                }
                // With the last piece the replica holds what the server
                // held at a flush, and says so.
                piece.push(u8::from(next == target));
                piece.extend_from_slice(&of_journal);
                piece.extend_from_slice(&of_log);
                if let Err(e) = stream.write_all(&piece) {
                    return e.to_string();
                }
                sent = next;
            }
            let mut said = [0; 16];
            if let Err(e) = stream.read_exact(&mut said) {
                return if e.kind() == io::ErrorKind::UnexpectedEof {
                    "hung up".into()
                } else {
                    e.to_string()
                };
            }
            if (number(&said), number(&said[8..])) != sent {
                return "says it holds something other than it was sent".into();
            }
            lock(&self.meeting).progress.note(self.member, sent);
            self.meeting.1.notify_all();
        }
    }
}

/// The two files a replica keeps in `to`, and its note.
fn kept(to: &Path) -> [PathBuf; 3] {
    ["books.journal", "answers.log", NOTE].map(|name| to.join(name))
}

/// How much the note at `note` says is held, if it says.
fn noted(note: &Path) -> Result<Option<Held>, String> {
    match std::fs::read(note) {
        Ok(bytes) => Ok(bytes
            .as_chunks::<16>()
            .0
            .last()
            .map(|last| (number(last), number(&last[8..])))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(named(note)(e)),
    }
}

/// Writes down that `held` is held. The note is small and written anew
/// each time it has grown long.
fn note_down(note: &mut File, at: &Path, held: Held, anew: bool) -> io::Result<()> {
    if anew || note.metadata()?.len() >= 64 << 10 {
        let fresh = at.with_extension("new");
        std::fs::write(&fresh, pair(held))?;
        File::open(&fresh)?.sync_all()?;
        std::fs::rename(&fresh, at)?;
        *note = open_appendable(at)?;
        return Ok(());
    }
    note.write_all(&pair(held))?;
    note.sync_data()
}

/// Makes the copies in `to` what they were last said to be, and says how
/// much that is: what lies beyond was cut off in the middle of being
/// sent. Copies without a note are a server's own files, or new: they
/// count as far as their journal's last whole record, and the room a
/// server leaves at the end of its journal is cut away.
fn settle(to: &Path) -> Result<Held, String> {
    let [journal, log, note] = kept(to);
    let cut = |path: &Path, len: u64| -> Result<(), String> {
        if self::len(path).map_err(named(path))? == len {
            return Ok(());
        }
        let file = File::options()
            .write(true)
            .open(path)
            .map_err(named(path))?;
        file.set_len(len)
            .and_then(|()| file.sync_all())
            .map_err(named(path))
    };
    let has = (
        len(&journal).map_err(named(&journal))?,
        len(&log).map_err(named(&log))?,
    );
    if let Some(held) = noted(&note)? {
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
        cut(&journal, held.0)?;
        cut(&log, held.1)?;
        return Ok(held);
    }
    let bytes = if has.0 == 0 {
        Vec::new()
    } else {
        std::fs::read(&journal).map_err(named(&journal))?
    };
    // What cannot be read as a journal is left for the server to refuse.
    let whole = whole_len(&bytes, None).map_or(has.0, |whole| whole as u64);
    cut(&journal, whole)?;
    Ok((whole, has.1))
}

/// A server is being started on files that may be a replica's copies:
/// makes them what the replica last said it held, and takes its note
/// away, since from here on they are a server's.
pub(crate) fn no_longer_a_replica(journal: &str, log: &str) -> Result<(), String> {
    let to = match Path::new(journal).parent() {
        Some(parent) if parent != Path::new("") => parent,
        _ => Path::new("."),
    };
    let [ours, theirs, note] = kept(to);
    let mine = |path: &str, kept: &Path| Path::new(".").join(path) == Path::new(".").join(kept);
    if !note.exists() {
        return Ok(());
    }
    if !(mine(journal, &ours) && mine(log, &theirs)) {
        return Err(format!(
            "{} holds a replica's copies, which are books.journal and answers.log there, both \
             or neither: serve on both, or copy them elsewhere with its note",
            to.display()
        ));
    }
    let held = settle(to)?;
    std::fs::remove_file(&note).map_err(named(&note))?;
    eprintln!(
        "laicai: {} held a replica's copies: {} bytes of the journal and {} of the log, as it \
         last said; they are this server's files now",
        to.display(),
        held.0,
        held.1
    );
    Ok(())
}

/// `laicai replica`: holds copies of a server's journal and log in `to`,
/// and takes what the server at the other end of `listen` sends. With
/// no address, says what the copies hold and ends.
pub(crate) fn replica(listen: Option<&str>, to: &str) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{to}: {e}"))?;
    let held = settle(Path::new(to))?;
    let Some(listen) = listen else {
        println!(
            "{to}: {} bytes of the journal and {} of the log",
            held.0, held.1
        );
        return Ok(());
    };
    let door = TcpListener::bind(listen).map_err(|e| format!("{listen}: {e}"))?;
    let at = door.local_addr().map_err(|e| e.to_string())?;
    eprintln!(
        "laicai: replica at {at}, keeping {to}: {} bytes of the journal and {} of the log",
        held.0, held.1
    );
    // One server at a time. A server that comes takes the place of the
    // one before it, which may be gone without having said so.
    let mut serving: Option<(TcpStream, std::thread::JoinHandle<()>)> = None;
    for stream in door.incoming() {
        let Ok(stream) = stream else { continue };
        if let Some((before, done)) = serving.take() {
            let _ = before.shutdown(Shutdown::Both);
            let _ = done.join();
        }
        let Ok(theirs) = stream.try_clone() else {
            continue;
        };
        let to = PathBuf::from(to);
        let work = std::thread::spawn(move || {
            if let Err(why) = keep(&theirs, &to) {
                eprintln!("laicai: replica: {why}; waiting for the server to come again");
            }
        });
        serving = Some((stream, work));
    }
    Ok(())
}

/// Takes what one server sends, for as long as it sends.
fn keep(mut stream: &TcpStream, to: &Path) -> Result<(), String> {
    let wire = |e: io::Error| e.to_string();
    let [journal, log, note] = kept(to);
    stream.set_nodelay(true).map_err(wire)?;
    let mut held = settle(to)?;
    let mut hello = HELLO.to_vec();
    hello.extend_from_slice(&pair(held));
    hello.extend_from_slice(&digest(&journal, &log, held).map_err(wire)?.0);
    stream.write_all(&hello).map_err(wire)?;
    let mut taken = [0; 1];
    match stream.read_exact(&mut taken) {
        Ok(()) if taken[0] == 1 => {}
        Ok(()) => {
            return Err(
                "the server will not write here: these copies are not the beginning of its \
                 files"
                    .into(),
            );
        }
        // Another server came, or this one went.
        Err(_) => return Ok(()),
    }
    let mut files = [
        open_appendable(&journal).map_err(named(&journal))?,
        open_appendable(&log).map_err(named(&log))?,
    ];
    let mut noting = open_appendable(&note).map_err(named(&note))?;
    // Anew, since a note that was being added to when the power went
    // may end in half a line.
    note_down(&mut noting, &note, held, true).map_err(named(&note))?;
    let mut has = held;
    loop {
        let mut front = [0; 25];
        if stream.read_exact(&mut front).is_err() {
            return Ok(());
        }
        let from = (number(&front), number(&front[8..]));
        if from != has {
            return Err(format!(
                "the server sent what follows {} and {} bytes, and {} and {} are held",
                from.0, from.1, has.0, has.1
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
        has = (has.0 + sizes[0], has.1 + sizes[1]);
        if front[24] != 1 {
            continue;
        }
        // Both files first, then the note that they count, then word.
        for (file, path) in files.iter().zip([&journal, &log]) {
            file.sync_data().map_err(named(path))?;
        }
        held = has;
        note_down(&mut noting, &note, held, false).map_err(named(&note))?;
        if stream.write_all(&pair(held)).is_err() {
            return Ok(());
        }
    }
}
