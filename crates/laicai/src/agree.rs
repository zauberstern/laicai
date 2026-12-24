//! `serve --replicas` and `laicai replica`: a record counts as kept once
//! enough machines hold it.
//!
//! The server writes each flush to its own journal and log, as it always
//! did, and syncs. Then it sends the same bytes to the machines named
//! with `--replicas`, each of which appends them to its copies, syncs,
//! and says how much it now holds. Only when the machines that hold the
//! flush are enough between them does `persist` return, and nothing is
//! answered before it does. What "enough" means is `--agree`: see
//! [`laicai_wire::quorum`].
//!
//! A replica's copies are the two files under the names `laicai follow`
//! gives them, so a server can be started from them. A replica that
//! was away says what it has when it comes back and is sent the rest. One
//! whose copies are not the beginning of this server's files, or are
//! longer than them, is not written to and does not count: it holds
//! another history, and the operator has to say which is the true one.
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
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use laicai_book::journal::{open_appendable, whole_len};
use laicai_core::Digest;
use laicai_core::digest::Domain;
use laicai_wire::quorum::{self, Agreement, FIRST, Held, Member, Members, Progress};

/// What a replica says first, before its lengths.
const HELLO: &[u8; 12] = b"laicai-rep-1";
/// The most of both files that goes in one piece.
const PIECE: u64 = 4 << 20;
/// How long a machine that does not answer is left alone before it is
/// tried again.
const LEFT_ALONE: Duration = Duration::from_millis(500);
/// How long to wait for a machine to take a connection or say hello.
const KNOCK: Duration = Duration::from_millis(500);

/// One digest of the first `held` bytes of both files.
fn digest(journal: &Path, log: &Path, held: Held) -> io::Result<Digest> {
    let first = |path: &Path, len: u64| -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match File::open(path) {
            Ok(file) => file.take(len).read_to_end(&mut bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        if bytes.len() as u64 == len {
            Ok(bytes)
        } else {
            Err(io::Error::other(format!(
                "{} is shorter than {len} bytes",
                path.display()
            )))
        }
    };
    Ok(Domain::Archive.hash_parts(&[&first(journal, held.0)?, &first(log, held.1)?]))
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

/// A machine that is being written to.
struct Line {
    stream: TcpStream,
    /// How much of each file has been sent to it.
    sent: Held,
    /// Part of an answer that has not all come yet.
    partial: Vec<u8>,
}

struct Peer {
    member: Member,
    address: String,
    line: Option<Line>,
    /// When it was last found away, or refused.
    tried: Option<Instant>,
    /// Whether standard error has been told that it is away.
    away: bool,
}

/// The other machines, and the rule for when they are enough.
pub(crate) struct Agreeing {
    journal: PathBuf,
    log: PathBuf,
    members: Members,
    enough: Agreement,
    peers: Vec<Peer>,
    progress: Progress,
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
        let mut groups = vec![(FIRST, group.to_owned())];
        let mut peers = Vec::new();
        for (place, named) in replicas.split(',').enumerate() {
            let (address, at) = named.split_once('@').unwrap_or((named, group));
            if address.is_empty() || !address.contains(':') {
                return Err(format!(
                    "--replicas wants host:port[@group],..., got `{named}`"
                ));
            }
            let member = Member::try_from(place + 1).map_err(|_| "too many replicas")?;
            groups.push((member, at.to_owned()));
            peers.push(Peer {
                member,
                address: address.to_owned(),
                line: None,
                tried: None,
                away: false,
            });
        }
        let members = Members::new(groups);
        eprintln!(
            "laicai: a record is kept once {} hold it, of {} machines",
            match agree {
                "group" => "more than half of this machine's group",
                "all" => "all",
                _ => "more than half",
            },
            members.len()
        );
        Ok(Agreeing {
            journal: journal.into(),
            log: log.into(),
            members,
            enough,
            peers,
            progress: Progress::new(),
            within: Duration::from_secs(within),
        })
    }

    /// Returns once enough machines hold all that this one's log does,
    /// and the first `journal` bytes of its journal.
    ///
    /// # Errors
    ///
    /// They did not within the time allowed, or this machine's own files
    /// cannot be read.
    pub(crate) fn agree(&mut self, journal: u64) -> io::Result<()> {
        // The journal's file has room at its end that is not written
        // yet, so its length is not how much it holds.
        let held = (journal, len(&self.log)?);
        self.progress.note(FIRST, held);
        let until = Instant::now() + self.within;
        loop {
            for at in 0..self.peers.len() {
                self.bring(at, held);
                self.hear(at);
            }
            if self.progress.agreed_on(&self.members, self.enough, held) {
                return Ok(());
            }
            if Instant::now() >= until {
                let with: Vec<String> = self
                    .peers
                    .iter()
                    .filter(|peer| {
                        let has = self.progress.of(peer.member);
                        has.0 >= held.0 && has.1 >= held.1
                    })
                    .map(|peer| peer.address.clone())
                    .collect();
                return Err(io::Error::other(format!(
                    "the last records are on this machine and on {} of {} others ({}), which is \
                     not enough to count as kept; nobody was told of them",
                    with.len(),
                    self.peers.len(),
                    if with.is_empty() {
                        "none".to_owned()
                    } else {
                        with.join(", ")
                    }
                )));
            }
            if self.peers.iter().all(|peer| peer.line.is_none()) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// Sees to it that the machine at `at` has been sent everything up
    /// to `held`, taking up with it again if it was away.
    fn bring(&mut self, at: usize, held: Held) {
        if self.peers[at].line.is_none() {
            let peer = &self.peers[at];
            if peer.tried.is_some_and(|when| when.elapsed() < LEFT_ALONE) {
                return;
            }
            match self.take_up(at, held) {
                Ok(line) => {
                    let peer = &mut self.peers[at];
                    eprintln!(
                        "laicai: replica {} holds {} bytes of the journal and {} of the log",
                        peer.address, line.sent.0, line.sent.1
                    );
                    self.progress.forget(peer.member);
                    self.progress.note(peer.member, line.sent);
                    peer.line = Some(line);
                    peer.away = false;
                    peer.tried = None;
                }
                Err(why) => {
                    let peer = &mut self.peers[at];
                    if !peer.away {
                        eprintln!("laicai: replica {}: {why}", peer.address);
                    }
                    peer.away = true;
                    peer.tried = Some(Instant::now());
                    return;
                }
            }
        }
        let (journal, log) = (self.journal.clone(), self.log.clone());
        let peer = &mut self.peers[at];
        let Some(line) = &mut peer.line else { return };
        if let Err(why) = send(line, &journal, &log, held) {
            eprintln!("laicai: replica {}: {why}", peer.address);
            peer.line = None;
            peer.away = true;
            peer.tried = Some(Instant::now());
        }
    }

    /// Knocks at the machine at `at` and hears what it holds.
    fn take_up(&self, at: usize, held: Held) -> Result<Line, String> {
        let address = &self.peers[at].address;
        let to = address
            .to_socket_addrs()
            .ok()
            .and_then(|mut found| found.next())
            .ok_or("no such address")?;
        let mut stream = TcpStream::connect_timeout(&to, KNOCK).map_err(|e| e.to_string())?;
        let wire = |e: io::Error| e.to_string();
        stream.set_nodelay(true).map_err(wire)?;
        stream.set_read_timeout(Some(KNOCK)).map_err(wire)?;
        stream.set_write_timeout(Some(self.within)).map_err(wire)?;
        let mut hello = [0; 60];
        stream.read_exact(&mut hello).map_err(wire)?;
        if &hello[..12] != HELLO {
            return Err("is not a laicai replica of this version".into());
        }
        let has = (number(&hello[12..]), number(&hello[20..]));
        let refuse = |why: String| {
            let _ = (&stream).write_all(&[0]);
            Err(why)
        };
        if has.0 > held.0 || has.1 > held.1 {
            return refuse(format!(
                "holds more than this machine ({} and {} bytes, here {} and {}): it has \
                 records this one never had, and is left as it is",
                has.0, has.1, held.0, held.1
            ));
        }
        let same = digest(&self.journal, &self.log, has).map_err(wire)?;
        if same.0[..] != hello[28..] {
            return refuse(
                "holds another history: its copies are not the beginning of this machine's \
                 files, and it is left as it is"
                    .into(),
            );
        }
        stream.write_all(&[1]).map_err(wire)?;
        // From here an answer is waited for a little at a time.
        stream
            .set_read_timeout(Some(Duration::from_millis(2)))
            .map_err(wire)?;
        Ok(Line {
            stream,
            sent: has,
            partial: Vec::new(),
        })
    }

    /// Takes whatever the machine at `at` has said since it was last
    /// listened to.
    fn hear(&mut self, at: usize) {
        let peer = &mut self.peers[at];
        let Some(line) = &mut peer.line else { return };
        let mut some = [0; 256];
        let gone = match line.stream.read(&mut some) {
            Ok(0) => Some("hung up".to_owned()),
            Ok(n) => {
                line.partial.extend_from_slice(&some[..n]);
                None
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                None
            }
            Err(e) => Some(e.to_string()),
        };
        let mut gone = gone;
        while line.partial.len() >= 16 {
            let said = (number(&line.partial), number(&line.partial[8..]));
            line.partial.drain(..16);
            if said.0 > line.sent.0 || said.1 > line.sent.1 {
                gone = Some("says it holds more than it was sent".to_owned());
                break;
            }
            self.progress.note(peer.member, said);
        }
        if let Some(why) = gone {
            eprintln!("laicai: replica {}: {why}", peer.address);
            peer.line = None;
            peer.away = true;
            peer.tried = Some(Instant::now());
        }
    }
}

/// Sends `line` what it has not been sent of both files up to `held`.
fn send(line: &mut Line, journal: &Path, log: &Path, held: Held) -> Result<(), String> {
    let part = |path: &Path, from: u64, most: u64| -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        if most > 0 {
            let mut file = File::open(path)?;
            file.seek(SeekFrom::Start(from))?;
            file.take(most).read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    };
    while line.sent.0 < held.0 || line.sent.1 < held.1 {
        let wire = |e: io::Error| e.to_string();
        let of_journal =
            part(journal, line.sent.0, (held.0 - line.sent.0).min(PIECE)).map_err(wire)?;
        let of_log = part(log, line.sent.1, (held.1 - line.sent.1).min(PIECE)).map_err(wire)?;
        let mut piece = Vec::with_capacity(24 + of_journal.len() + of_log.len());
        piece.extend_from_slice(&line.sent.0.to_le_bytes());
        piece.extend_from_slice(&line.sent.1.to_le_bytes());
        for bytes in [&of_journal, &of_log] {
            let size = u32::try_from(bytes.len()).map_err(|_| "a piece is too large")?;
            piece.extend_from_slice(&size.to_le_bytes());
        }
        piece.extend_from_slice(&of_journal);
        piece.extend_from_slice(&of_log);
        line.stream.write_all(&piece).map_err(wire)?;
        line.sent.0 += of_journal.len() as u64;
        line.sent.1 += of_log.len() as u64;
        if of_journal.is_empty() && of_log.is_empty() {
            return Err("this machine's files are shorter than they were".into());
        }
    }
    Ok(())
}

/// `laicai replica`: holds copies of a server's journal and log in `to`,
/// and takes what the server at the other end of `listen` sends.
pub(crate) fn replica(listen: &str, to: &str) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{to}: {e}"))?;
    let journal = Path::new(to).join("books.journal");
    let log = Path::new(to).join("answers.log");
    let door = TcpListener::bind(listen).map_err(|e| format!("{listen}: {e}"))?;
    let at = door.local_addr().map_err(|e| e.to_string())?;
    let held = |path: &Path| len(path).map_err(|e| format!("{}: {e}", path.display()));
    eprintln!(
        "laicai: replica at {at}, keeping {to}: {} bytes of the journal and {} of the log",
        held(&journal)?,
        held(&log)?
    );
    for stream in door.incoming() {
        let Ok(stream) = stream else { continue };
        if let Err(why) = keep(&stream, &journal, &log) {
            eprintln!("laicai: replica: {why}; waiting for the server to come again");
        }
    }
    Ok(())
}

/// A journal a server wrote has room at its end, all zeros, for what it
/// would have written next. A copy has none: it ends where its records
/// do, so that its length says how much it holds.
fn without_room(journal: &Path) -> Result<(), String> {
    let named = |e: io::Error| format!("{}: {e}", journal.display());
    let bytes = match std::fs::read(journal) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(named(e)),
    };
    // What cannot be read as a journal is left for the server to refuse.
    let Ok(whole) = whole_len(&bytes, None) else {
        return Ok(());
    };
    if whole == bytes.len() {
        return Ok(());
    }
    if bytes[whole..].iter().any(|byte| *byte != 0) {
        return Err(format!(
            "{} ends in a record that was not written whole; `laicai check-journal` says more",
            journal.display()
        ));
    }
    let file = File::options().write(true).open(journal).map_err(named)?;
    file.set_len(whole as u64)
        .and_then(|()| file.sync_all())
        .map_err(named)
}

/// Takes what one server sends, for as long as it sends.
fn keep(mut stream: &TcpStream, journal: &Path, log: &Path) -> Result<(), String> {
    let wire = |e: io::Error| e.to_string();
    let named = |path: &Path| {
        let path = path.to_owned();
        move |e: io::Error| format!("{}: {e}", path.display())
    };
    stream.set_nodelay(true).map_err(wire)?;
    without_room(journal)?;
    let mut held = (
        len(journal).map_err(named(journal))?,
        len(log).map_err(named(log))?,
    );
    let mut hello = HELLO.to_vec();
    hello.extend_from_slice(&held.0.to_le_bytes());
    hello.extend_from_slice(&held.1.to_le_bytes());
    hello.extend_from_slice(&digest(journal, log, held).map_err(wire)?.0);
    stream.write_all(&hello).map_err(wire)?;
    let mut taken = [0; 1];
    stream.read_exact(&mut taken).map_err(wire)?;
    if taken[0] != 1 {
        return Err(
            "the server will not write here: these copies are not the beginning of its files"
                .into(),
        );
    }
    let mut files = [
        open_appendable(journal).map_err(named(journal))?,
        open_appendable(log).map_err(named(log))?,
    ];
    loop {
        let mut front = [0; 24];
        match stream.read_exact(&mut front) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
        let from = (number(&front), number(&front[8..]));
        if from != held {
            return Err(format!(
                "the server sent what follows {} and {} bytes, and {} and {} are held",
                from.0, from.1, held.0, held.1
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
        for ((file, size), path) in files.iter_mut().zip(sizes).zip([journal, log]) {
            let mut bytes = Vec::new();
            stream.take(size).read_to_end(&mut bytes).map_err(wire)?;
            if bytes.len() as u64 != size {
                return Err("the server hung up in the middle of a piece".into());
            }
            if size > 0 {
                file.write_all(&bytes)
                    .and_then(|()| file.sync_data())
                    .map_err(named(path))?;
            }
        }
        held = (held.0 + sizes[0], held.1 + sizes[1]);
        let mut said = held.0.to_le_bytes().to_vec();
        said.extend_from_slice(&held.1.to_le_bytes());
        stream.write_all(&said).map_err(wire)?;
    }
}
