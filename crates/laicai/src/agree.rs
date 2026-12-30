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
//! them, not for all. A worker with nothing to send asks its replica
//! every second whether it is still there, so a line that died in a
//! quiet hour is found and mended before the next booking needs it.
//!
//! A replica's copies are the two files under the names `laicai follow`
//! gives them, and beside them a note of how much of both it last said
//! it holds. Only that much counts. The server sends a flush in pieces
//! and a replica can be cut off between two of them; what lies beyond
//! the note is kept, since it is the beginning of what comes next, but
//! it is no part of the copy until the flush is whole, and it is cut
//! away when a server is started there. So what a replica holds is
//! always a state the server was in, journal and log together.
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

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laicai_book::journal::{claim, open_appendable, whole_len};
use laicai_core::Digest;
use laicai_core::digest::Domain;
use laicai_wire::quorum::{self, Agreement, FIRST, Held, Member, Members, Progress};

use crate::args::Args;

/// What a replica says first, before its lengths.
const HELLO: &[u8; 12] = b"laicai-rep-4";
/// All a replica says first: the word, then what it holds and what it
/// has, each with a digest, and which replica it is.
const GREETING: usize = 12 + 2 * (16 + 32) + 16;
/// A number a replica process draws when it starts. Whoever is reached
/// under two addresses has the same one at both.
type Who = [u8; 16];
/// What a server says that reached a replica it already counts.
const COUNTED: u8 = 3;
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
/// How long a worker with nothing to send waits before it asks its
/// replica whether it is there, and how long it waits for the answer.
const BEAT: Duration = Duration::from_secs(1);
const BEAT_HEARD: Duration = Duration::from_secs(3);
/// How long a replica waits for a server that knocked to say whether it
/// will write there.
const WORD: Duration = Duration::from_secs(5);
/// The longest `--agree-within`, a day.
const LONGEST: u64 = 86_400;
/// How much of the end of each file stands for all of it when two
/// machines compare what they hold. The end of the log is a signed head
/// over everything before it, in both files.
const END: u64 = 64 << 10;
/// The note a replica keeps of how much it last said it holds.
const NOTE: &str = "replica.held";
/// One line of the note: two lengths and a digest of them.
const LINE: usize = 48;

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

fn read_pair(bytes: &[u8]) -> Held {
    (number(bytes), number(&bytes[8..]))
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

/// One digest that stands for the first `has` bytes of both files, of
/// which the first `held` are known to be on the disk: their lengths,
/// and the end of each, as much of it as a power cut can have damaged.
/// A replica syncs after each piece, so that is the last piece.
fn digest_since(journal: &Path, log: &Path, held: Held, has: Held) -> io::Result<Digest> {
    let end = |path: &Path, held: u64, has: u64| {
        let much = has.saturating_sub(held).clamp(END, PIECE).min(has);
        part(path, has - much, much)
    };
    Ok(Domain::Archive.hash_parts(&[
        &pair(has),
        &end(journal, held.0, has.0)?,
        &end(log, held.1, has.1)?,
    ]))
}

/// What the workers and the server share.
#[derive(Default)]
struct Shared {
    /// How much of its files the server last made durable. Nothing
    /// until it has said so once.
    target: Option<Held>,
    progress: Progress,
    /// Which replica each member that was taken up is.
    who: BTreeMap<Member, Who>,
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
        if within == 0 || within > LONGEST {
            return Err(format!(
                "--agree-within wants a second at least and a day at most, got {within}"
            ));
        }
        let mut groups = vec![(FIRST, group.to_owned())];
        let mut addresses = Vec::new();
        let (mut seen, mut places) = (BTreeSet::new(), BTreeSet::new());
        for (place, named) in replicas.split(',').enumerate() {
            let (address, at) = named.split_once('@').unwrap_or((named, group));
            if address.is_empty() || !address.contains(':') {
                return Err(format!(
                    "--replicas wants host:port[@group],..., got `{named}`"
                ));
            }
            // One machine named twice would count as two, under one
            // name or under two that lead to the same place.
            // A name can lead to several places, in an order that is
            // the machine's own: any one of them shared is the same.
            let leads: Vec<String> = address
                .to_socket_addrs()
                .map(|found| found.map(|to| to.to_string()).collect())
                .unwrap_or_default();
            let known = leads.iter().any(|to| places.contains(to));
            if !seen.insert(address.to_owned()) || known {
                return Err(format!("--replicas names `{address}` twice"));
            }
            places.extend(leads);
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

/// A replica that was taken up: the line to it, what it holds, and
/// what it has, which is where sending goes on.
struct Taken {
    stream: TcpStream,
    held: Held,
    has: Held,
}

impl Worker {
    fn run(mut self) {
        loop {
            let target = self.target(None, None);
            match self.take_up(target) {
                Ok(taken) => {
                    self.say(format!(
                        "holds {} bytes of the journal and {} of the log",
                        taken.held.0, taken.held.1
                    ));
                    {
                        let mut shared = lock(&self.meeting);
                        shared.progress.forget(self.member);
                        shared.progress.note(self.member, taken.held);
                        self.meeting.1.notify_all();
                    }
                    let why = self.keep_up(&taken.stream, taken.has);
                    self.part();
                    let _ = taken.stream.shutdown(Shutdown::Both);
                    self.say(why);
                    std::thread::sleep(LEFT_ALONE);
                }
                Err((why, pause)) => {
                    self.part();
                    self.say(why);
                    std::thread::sleep(pause);
                }
            }
        }
    }

    /// This replica counts for nothing from here on.
    fn part(&self) {
        let mut shared = lock(&self.meeting);
        shared.progress.forget(self.member);
        shared.who.remove(&self.member);
    }

    /// Whether another member is this same replica. If none is, it is this
    /// one from here on.
    fn known(&self, who: Who) -> bool {
        let mut shared = lock(&self.meeting);
        let known = shared
            .who
            .iter()
            .any(|(member, it)| *member != self.member && *it == who);
        if !known {
            shared.who.insert(self.member, who);
        }
        known
    }

    /// Tells standard error something about this replica, once.
    fn say(&mut self, what: String) {
        if self.said.as_ref() != Some(&what) {
            eprintln!("laicai: replica {}: {what}", self.address);
            self.said = Some(what);
        }
    }

    /// What the server holds, once it has said so. While that is `but`,
    /// waits for it to become something else: for good, or for `beat`
    /// and then says `but` again.
    fn target(&self, but: Option<Held>, beat: Option<Duration>) -> Held {
        let until = beat.map(|beat| Instant::now() + beat);
        let mut shared = lock(&self.meeting);
        loop {
            match (shared.target, until) {
                (Some(target), _) if Some(target) != but => return target,
                (Some(target), Some(until)) if Instant::now() >= until => return target,
                (_, Some(until)) => {
                    let left = until.saturating_duration_since(Instant::now());
                    shared = self
                        .meeting
                        .1
                        .wait_timeout(shared, left.max(Duration::from_millis(1)))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                (_, None) => {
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
    /// holding `target`. Failing that: why, and how long to leave it.
    fn take_up(&self, target: Held) -> Result<Taken, (String, Duration)> {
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
        let mut hello = [0; GREETING];
        stream.read_exact(&mut hello).map_err(soon)?;
        if &hello[..12] != HELLO {
            return Err(("is not a laicai replica of this version".into(), REFUSED));
        }
        let (held, has) = (read_pair(&hello[12..]), read_pair(&hello[60..]));
        let within = |it: Held| it.0 <= target.0 && it.1 <= target.1;
        let ours = |it: Held, theirs: &[u8]| -> Result<bool, (String, Duration)> {
            Ok(within(it)
                && digest_since(&self.journal, &self.log, held, it)
                    .map_err(soon)?
                    .0[..]
                    == *theirs)
        };
        let refuse_with = |word: u8, why: String| {
            let _ = (&stream).write_all(&[word]);
            Err((why, REFUSED))
        };
        let refuse = |why| refuse_with(0, why);
        if !within(held) {
            return refuse(format!(
                "holds more than this machine ({} and {} bytes, here {} and {}): it has \
                 records this one never had, and is left as it is",
                held.0, held.1, target.0, target.1
            ));
        }
        if !ours(held, &hello[28..60])? {
            return refuse(
                "holds another history: its copies are not the beginning of this machine's \
                 files, and it is left as it is"
                    .into(),
            );
        }
        let mut who = Who::default();
        who.copy_from_slice(&hello[108..]);
        if self.known(who) {
            return refuse_with(
                COUNTED,
                "is a replica that is already counted, under another address: it counts once"
                    .into(),
            );
        }
        // What it was sent beyond that and never said it holds is gone
        // on with if it is ours, and otherwise cut away.
        let has = if ours(has, &hello[76..])? { has } else { held };
        stream
            .write_all(&[if has == held { 2 } else { 1 }])
            .map_err(soon)?;
        Ok(Taken { stream, held, has })
    }

    /// Sends the replica, which has `sent`, whatever the server comes
    /// to hold, for as long as it takes it, and asks after it when
    /// there is nothing to send. Then: why it no longer does.
    fn keep_up(&self, mut stream: &TcpStream, mut sent: Held) -> String {
        // What the replica last said it holds, over this line.
        let mut said: Option<Held> = None;
        loop {
            let target = self.target(said, Some(BEAT));
            if target.0 < sent.0 || target.1 < sent.1 {
                return "this machine's files are shorter than they were".into();
            }
            let news = sent != target;
            loop {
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
                // With the last piece the replica has what the server
                // held at a flush, and says so. A piece with nothing in
                // it asks whether it is still there.
                piece.push(u8::from(next == target));
                piece.extend_from_slice(&of_journal);
                piece.extend_from_slice(&of_log);
                if let Err(e) = stream.write_all(&piece) {
                    return e.to_string();
                }
                sent = next;
                if sent == target {
                    break;
                }
            }
            let patience = if news { SLOW } else { BEAT_HEARD };
            if let Err(e) = stream.set_read_timeout(Some(patience)) {
                return e.to_string();
            }
            let mut word = [0; 16];
            if let Err(e) = stream.read_exact(&mut word) {
                return match e.kind() {
                    io::ErrorKind::UnexpectedEof => "hung up".into(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => "does not answer".into(),
                    _ => e.to_string(),
                };
            }
            if read_pair(&word) != sent {
                return "says it holds something other than it was sent".into();
            }
            said = Some(sent);
            lock(&self.meeting).progress.note(self.member, sent);
            self.meeting.1.notify_all();
        }
    }
}

/// The two files a replica keeps in `to`, and its note.
fn kept(to: &Path) -> [PathBuf; 3] {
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
fn note_down(note: &mut File, at: &Path, held: Held, anew: bool) -> io::Result<()> {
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

/// What the copies in `to` hold, and what they have: the first is what
/// was last said and counts, the second is all that lies there.
/// Nothing is changed. Copies without a note are a server's own files,
/// or new: they count as far as their journal's last whole record, and
/// have no more than that.
fn look(to: &Path) -> Result<(Held, Held), String> {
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
fn cut(to: &Path, this: Held) -> Result<(), String> {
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

/// Who a replica is writing for.
struct Place {
    /// What tells this replica from every other.
    who: Who,
    /// The line to the server that is written for, and which one it is.
    served: Mutex<(u64, Option<TcpStream>)>,
    /// Held by whoever writes to the files.
    files: Mutex<()>,
    /// What standard error was last told.
    said: Mutex<String>,
}

/// Before a replica says anything of copies that have no note: they
/// were put there by hand and synced by nobody, so they are synced, and
/// noted as what is held, before any server hears of them.
fn settle(to: &Path, held: Held) -> Result<(), String> {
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

/// Says what is held to whoever knocked, and if that is a server that
/// will write here, takes what it sends for as long as it sends. One
/// server is written for at a time: one that is taken up takes the
/// place of the one before, which may be gone without having said so.
/// Whoever only knocks, or is refused, takes nobody's place.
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
