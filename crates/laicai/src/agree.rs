//! `serve --replicas` and `laicai replica`: a record counts as kept once
//! enough machines hold it, as `--agree` says ([`laicai_wire::quorum`]).
//!
//! The server syncs a flush to its own journal and log and sends the same
//! bytes to every replica, which appends, syncs, notes how much it holds and
//! says so. `persist` returns, and anything is answered, only once enough
//! hold it. Each replica has a worker of its own, so a slow or dead one holds
//! up nobody.
//!
//! The disks work at the same time: a flush goes out [`Ahead`] of the server's
//! own sync (as in `BtrLog`, Kuschewski et al.). The replica syncs it, and does
//! not note it before the server says that it holds it too. Until then the
//! server may still lose it, and a copy that counted it would hold a history
//! the server never had.
//!
//! A replica's copies are the two files as `laicai follow` names them, and a
//! note. Only what the note says counts, so a copy is always a state the
//! server was in, journal and log together. One that was away is sent the
//! rest. One whose copies are not the beginning of this server's files holds
//! another history: it is not written to and does not count.
//!
//! There is no vote. The operator says which machine takes the bookings and
//! when another takes over. A server that cannot reach enough machines stops
//! without answering, and whether that flush stands is settled when they meet
//! again.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laicai_core::Digest;
use laicai_core::digest::Domain;
use laicai_wire::quorum::{self, Agreement, FIRST, Held, Member, Members, Progress};

mod note;
mod replica;
#[cfg(test)]
mod tests;

use note::END;
pub(crate) use note::{claimed, no_longer_a_replica};
pub(crate) use replica::replica;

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

/// One digest for the first `has` bytes of both files, of which `held` are
/// known to be on the disk: their lengths, and as much of each end as a power
/// cut can have damaged, which is the last piece sent.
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

/// A flush for the replicas that hold all before it, sent while the server's
/// own disk is still at it.
struct Ahead {
    from: Held,
    to: Held,
    /// As it goes over the line.
    piece: Vec<u8>,
}

/// What a worker has to do next.
enum Next {
    /// The server holds this much now.
    Holds(Held),
    /// This can go out already.
    Ahead(Arc<Ahead>),
}

/// What follows the first `after` bytes, as it goes over the line. With the
/// `last` piece the replica has what the server held at a flush, and says so.
/// One with nothing in it asks whether it is still there.
fn piece(after: Held, journal: &[u8], log: &[u8], last: bool) -> Vec<u8> {
    let mut piece = pair(after).to_vec();
    for bytes in [journal, log] {
        piece.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(0).to_le_bytes());
    }
    piece.push(u8::from(last));
    piece.extend_from_slice(journal);
    piece.extend_from_slice(log);
    piece
}

/// What the workers and the server share.
#[derive(Default)]
struct Shared {
    /// The flush the server's disk is at, if it can go out already.
    ahead: Option<Arc<Ahead>>,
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
            // One machine named twice would count as two. A name can lead to
            // several places, and any one of them shared is the same machine.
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

    /// Lets the replicas have a flush that this machine is about to sync: what
    /// comes after the first `from` bytes of its journal, and at the end of its
    /// log, which it is not written to yet. One larger than a piece waits
    /// until it is synced, because what a replica has and never noted has to
    /// be short enough to be compared whole.
    pub(crate) fn ahead(&self, from: u64, journal: &[u8], log: &[u8]) {
        let sizes = (journal.len() as u64, log.len() as u64);
        if sizes == (0, 0) || sizes.0 > PIECE || sizes.1 > PIECE {
            return;
        }
        // If the length cannot be read, `agree` will say so.
        let Ok(logged) = len(&self.log) else { return };
        let from = (from, logged);
        let ahead = Ahead {
            from,
            to: (from.0 + sizes.0, from.1 + sizes.1),
            piece: piece(from, journal, log, false),
        };
        lock(&self.meeting).ahead = Some(Arc::new(ahead));
        self.meeting.1.notify_all();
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
            let target = self.target();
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

    /// What the server holds, once it has said so.
    fn target(&self) -> Held {
        let mut shared = lock(&self.meeting);
        loop {
            if let Some(target) = shared.target {
                return target;
            }
            shared = self
                .meeting
                .1
                .wait(shared)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// What to do for a replica that was `sent` so much and last `said` it
    /// holds so much: what the server holds once that is something else, or
    /// is still the same after a [`BEAT`]; or what can go out before that.
    fn next(&self, sent: Held, said: Option<Held>) -> Next {
        let until = Instant::now() + BEAT;
        let mut shared = lock(&self.meeting);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            // What went out ahead is the server's to hold first. Until it does
            // there is nothing to ask the replica: the question would be the
            // word that it counts.
            let early = shared.target == said && said != Some(sent);
            if let Some(target) = shared.target
                && !early
                && (Some(target) != said || left.is_zero())
            {
                return Next::Holds(target);
            }
            if let Some(ahead) = &shared.ahead
                && said == Some(sent)
                && ahead.from == sent
            {
                return Next::Ahead(Arc::clone(ahead));
            }
            shared = self
                .meeting
                .1
                .wait_timeout(shared, left.max(Duration::from_millis(1)))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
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
            let target = match self.next(sent, said) {
                Next::Holds(target) => target,
                Next::Ahead(ahead) => {
                    if let Err(e) = stream.write_all(&ahead.piece) {
                        return e.to_string();
                    }
                    sent = ahead.to;
                    continue;
                }
            };
            if target.0 < sent.0 || target.1 < sent.1 {
                return "this machine's files are shorter than they were".into();
            }
            let news = sent != target || said.is_some_and(|said| said != target);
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
                let piece = piece(sent, &of_journal, &of_log, next == target);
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
