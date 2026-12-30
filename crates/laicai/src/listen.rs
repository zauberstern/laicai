//! `laicai serve --listen`: MCP over HTTP, for many agents at once.
//!
//! Connections are cheap threads that read and write; they hold no state
//! worth protecting. Every request crosses to the one thread that owns the
//! books, which has each answer on disk before it leaves. Agents take turns
//! there ([`crate::queue`]), however many requests one of them has. What
//! one has beyond half the connections waits outside, and is refused with a
//! 429 if that takes long.
//!
//! The disk is the slow part: a sync takes milliseconds and an answer
//! takes microseconds. So the books thread answers whatever is already
//! waiting, signs and syncs once for all of it, and only then lets the
//! replies go. One agent alone waits for one sync, as before. A hundred
//! wait for one between them. When there are several, those answered first
//! are not made to wait for all the questions of another.
//!
//! Seats are for those with something to say. When every connection is
//! taken, the next one gets the seat of whoever has kept the server
//! waiting longest, among the agent that has the most of them or, if those
//! are more, among all who have not proved a capability. Not listening to an
//! answer keeps the server waiting as much as not asking does. Opening
//! connections therefore shuts nobody out.
//!
//! Space is shared out like seats. A large request counts for its size among
//! those that are worked on, and the bodies still arriving and the answers
//! still leaving may take so much for one agent and so much for all.
//!
//! A token is checked by the connection it came on, as soon as the head of
//! the request is there. A stranger's body is not read, and nothing a
//! stranger sends costs the books thread anything.
//!
//! A call to another vendor's server crosses the queue twice, once to be
//! let go and once with the answer. The vendor is waited for in between, by
//! the connection that asked, while the books go on serving everyone else.
//!
//! Told to stop, the server answers what it has been asked, takes nothing
//! more and ends. Nothing depends on that: everything promised is already
//! synced, and a server that is killed instead has lost only questions.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use laicai_book::{Command, Mark};
use laicai_core::{CellId, Digest};
use laicai_flow::Grant;
use laicai_wire::door::{Admitted, Caller, Door as Side};
use laicai_wire::http::{self, Parsed, Request};
use laicai_wire::hub::{self, Call, Denied, Hub, Review, Step, Unanswered};
use laicai_wire::metrics::{self, Metrics, Outcome};
use laicai_wire::reply::{Receipts, Sealed};
use laicai_wire::wait::{Wait, Watchers};
use laicai_wire::{Host, Standing, Taken};

use crate::queue::{Crowd, Place, Queue};
use crate::servers::Lines;
use crate::sso::{Door, Front};
use serde_json::{Value, json};

/// Connections served at once. The next one takes the seat of one that is
/// only waiting, and is refused if there is none.
const MAX_CONNECTIONS: usize = 512;
/// Requests one agent may have in the server at once, and all agents
/// together. That leaves seats for whoever comes next: a connection that is
/// not worked for can always be shown out.
const MOST_AT_ONCE: usize = MAX_CONNECTIONS / 2;
const ALL_AT_ONCE: usize = MAX_CONNECTIONS - MAX_CONNECTIONS / 8;
/// A request counts once more for every so many bytes. Read, they can take
/// forty times the space, and a server full of large ones must still have
/// it.
const LARGE: usize = 8 * 1024;
/// Bytes of large bodies that are arriving and of large answers that are
/// leaving, for one agent and for all. What is no larger than [`KEPT`] every
/// connection has space for.
const MOST_BYTES: usize = 128 << 20;
const ALL_BYTES: usize = 512 << 20;
/// How long the next one waits for a place before it is refused. Refused at
/// once it would only be back at once.
const PATIENCE: Duration = Duration::from_secs(5);
/// Answers that may share one sync. It bounds how long the first of them
/// waits for the last.
const BATCH: usize = 256;
/// Where several agents wait, how long the first of them may wait for the
/// others, unless the sync itself takes longer: then half of the time still
/// goes into answers.
const SHARE: Duration = Duration::from_millis(1);
/// Whose turn it is when it is nobody's in particular.
pub(crate) const HOUSE: Digest = Digest::ZERO;
/// How long a connection may sit silent before it is dropped.
const IDLE: Duration = Duration::from_secs(60);
/// How long a client may leave an answer lying before it is dropped.
const DAWDLE: Duration = Duration::from_secs(10);
/// How long a client that was turned away may go on sending.
const LINGER: Duration = Duration::from_millis(500);
/// How long to wait before asking again for a connection there was no file
/// for.
const BREATH: Duration = Duration::from_millis(5);
/// How long answers that are under way may take once the server is told to
/// stop. Docker kills what has not stopped after ten seconds.
const LAST_WORDS: Duration = Duration::from_secs(8);
/// What a connection keeps of its buffers between two requests.
const KEPT: usize = 64 << 10;
/// "Too many open files", in this process and on this machine. The numbers
/// are the same on Linux, macOS and the BSDs.
const EMFILE: i32 = 24;
const ENFILE: i32 = 23;

/// What a connection asks of the thread that owns the books.
pub(crate) enum Job {
    Call {
        from: Asked,
        reply: Sender<Result<Option<Sealed>, Denied>>,
    },
    /// A call to another server's tool, to be let go or not.
    Send {
        from: Asked,
        reply: Sender<Result<Step, Denied>>,
    },
    /// What that server said to it.
    Told {
        asked: Box<Call>,
        said: Result<Value, Unanswered>,
        at: Instant,
        reply: Sender<Result<Value, Denied>>,
    },
    /// The tools another server offers now.
    Learn {
        server: String,
        offered: Vec<Value>,
        reply: Sender<u64>,
    },
    Review {
        who: Arc<Admitted>,
        ask: Review,
        at: Instant,
        reply: Sender<Result<Value, Denied>>,
    },
}

/// An agent's message, and what it came with.
pub(crate) struct Asked {
    who: Arc<Admitted>,
    message: Value,
    /// When it had been read.
    at: Instant,
}

/// Ends the process in good order when it is told to stop, and at once when
/// it is told twice.
#[cfg(unix)]
fn mind_signals(room: Arc<Room>) -> std::io::Result<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    let told = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register_conditional_shutdown(signal, 1, Arc::clone(&told))?;
    }
    let mut signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM])?;
    thread::Builder::new().name("stop".into()).spawn(move || {
        if signals.forever().next().is_none() {
            return;
        }
        told.store(true, Ordering::Relaxed);
        let left = room.empty(LAST_WORDS);
        // Whoever read this may be gone, and that must not stop it.
        let _ = match left {
            0 => writeln!(std::io::stderr(), "laicai: stopped"),
            _ => writeln!(
                std::io::stderr(),
                "laicai: stopped, with {left} connections still at it"
            ),
        };
        std::process::exit(0);
    })?;
    Ok(())
}

/// Serves until the process is stopped.
pub(crate) fn run(
    listener: &TcpListener,
    hub: Hub,
    host: impl Host + Send + 'static,
    door: Door,
    commands: BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    let jobs = Arc::new(Queue::default());
    let queue = Arc::clone(&jobs);
    let watchers = Arc::new(Watchers::here());
    let seen = Arc::new(Seen::default());
    let (among, counts) = (Arc::clone(&watchers), Arc::clone(&seen));
    thread::Builder::new()
        .name("books".into())
        .spawn(move || books(hub, host, &queue, &among, &counts))
        .map_err(|e| format!("could not start the books thread: {e}"))?;

    let lines = Arc::new(Lines::open(commands, &jobs)?);

    let (large, bodies) = mpsc::channel();
    thread::Builder::new()
        .name("large".into())
        .spawn(move || read_large(&bodies))
        .map_err(|e| format!("could not start the thread for large requests: {e}"))?;

    let (room, door) = (Arc::new(Room::default()), Arc::new(door));
    let crowd = Arc::new(Crowd::new(MOST_AT_ONCE, ALL_AT_ONCE));
    let space = Arc::new(Crowd::new(MOST_BYTES, ALL_BYTES));
    #[cfg(unix)]
    mind_signals(Arc::clone(&room)).map_err(|e| format!("could not listen for signals: {e}"))?;
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                // A connection that was gone again is nobody's fault. One
                // that found no file left to have waits outside, and asking
                // for it at once would only find the same.
                if matches!(e.raw_os_error(), Some(EMFILE | ENFILE)) {
                    room.show_out();
                }
                thread::sleep(BREATH);
                continue;
            }
        };
        let stream = Arc::new(stream);
        let Some(number) = room.seat(&stream, MAX_CONNECTIONS) else {
            seen.lock().turned_away();
            let mut out = Vec::new();
            http::respond(&mut out, 503, "text/plain", b"too many connections\n", true);
            let _ = (&*stream).write_all(&out);
            continue;
        };
        let (jobs, seats) = (Arc::clone(&jobs), Arc::clone(&room));
        let (door, lines) = (Arc::clone(&door), Arc::clone(&lines));
        let (watchers, seen) = (Arc::clone(&watchers), Arc::clone(&seen));
        let (crowd, large) = (Arc::clone(&crowd), large.clone());
        let space = Arc::clone(&space);
        let spawned = thread::Builder::new()
            .name("connection".into())
            .spawn(move || {
                // A connection that fails has failed for its client only.
                let doors = Doors {
                    jobs: &jobs,
                    crowd: &crowd,
                    space: &space,
                    large: &large,
                    door: &door,
                    lines: &lines,
                    watchers: &watchers,
                    seen: &seen,
                };
                let _ = connection(&stream, doors, &seats, number);
                seats.leave(number);
            });
        if spawned.is_err() {
            room.leave(number);
        }
    }
    Ok(())
}

/// What a connection's requests can lead to.
#[derive(Clone, Copy)]
struct Doors<'a> {
    jobs: &'a Queue<Job>,
    crowd: &'a Crowd,
    /// The bytes that bodies and answers take on their way.
    space: &'a Crowd,
    large: &'a Sender<Large>,
    door: &'a Door,
    lines: &'a Lines,
    watchers: &'a Watchers,
    seen: &'a Seen,
}

/// Writes all of an answer to a client that has `patience` for each million
/// bytes begun, however little of it it takes at a time.
fn send(mut stream: &TcpStream, answer: &[u8], patience: Duration) -> std::io::Result<()> {
    let first = stream.write(answer)?;
    if first == answer.len() {
        return Ok(());
    }
    let millions = u32::try_from(answer.len() >> 20).unwrap_or(u32::MAX);
    let until = Instant::now() + patience * (1 + millions);
    let mut rest = &answer[first..];
    while !rest.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        stream.set_write_timeout(Some(left))?;
        rest = match stream.write(rest) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => &rest[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => rest,
            Err(e) => return Err(e),
        };
    }
    stream.set_write_timeout(Some(patience))
}

/// The body of a large request, and who waits for what it says.
type Large = (Vec<u8>, Sender<Option<Value>>);

/// Reads the large requests, one after the other. The allocator keeps some
/// of what a thread has used for the next time, and what every connection
/// may keep of its largest would add up.
fn read_large(bodies: &Receiver<Large>) {
    for (body, reply) in bodies {
        let _ = reply.send(serde_json::from_slice(&body).ok());
    }
}

/// What the body of a request says, if it is JSON.
fn message(body: &[u8], large: &Sender<Large>) -> Option<Value> {
    if body.len() < LARGE {
        return serde_json::from_slice(body).ok();
    }
    let (reply, said) = mpsc::channel();
    large.send((body.to_vec(), reply)).ok()?;
    said.recv().ok()?
}

/// The counters. Whoever wants to read them does not go through the books
/// for it: it needs no token.
#[derive(Default)]
struct Seen {
    metrics: Mutex<Metrics>,
    sessions: AtomicUsize,
}

impl Seen {
    fn lock(&self) -> MutexGuard<'_, Metrics> {
        self.metrics.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Who is connected, and who among them is keeping the server waiting.
#[derive(Default)]
struct Room {
    seats: Mutex<Seats>,
}

#[derive(Default)]
struct Seats {
    taken: BTreeMap<u64, Seat>,
    next: u64,
    /// Whether the server is stopping, and takes nobody any more.
    closing: bool,
}

struct Seat {
    stream: Arc<TcpStream>,
    /// Whose capability it last sent that was honoured, if any was.
    holder: Option<Digest>,
    /// Whether a request of its is being answered. Otherwise it is the
    /// client's turn, to take the answer or to send its next request.
    at_work: bool,
    /// Since when that has been so.
    since: Instant,
    /// The thread that waits outside with its request, to be told when the
    /// seat is gone.
    outside: Option<Thread>,
}

impl Room {
    fn lock(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Seats a connection and returns its number. In a full room somebody
    /// is shown out for it; `None` if everybody there is an agent at work, or
    /// the server is stopping.
    fn seat(&self, stream: &Arc<TcpStream>, most: usize) -> Option<u64> {
        let mut seats = self.lock();
        if seats.closing || seats.taken.len() >= most && !seats.show_out() {
            return None;
        }
        let number = seats.next;
        seats.next += 1;
        seats.taken.insert(
            number,
            Seat {
                stream: Arc::clone(stream),
                holder: None,
                at_work: false,
                since: Instant::now(),
                outside: None,
            },
        );
        Some(number)
    }

    /// Shows somebody out, if anybody can be.
    fn show_out(&self) -> bool {
        self.lock().show_out()
    }

    /// Notes that a request is being answered, or no longer is: from then on
    /// the client is to take the answer and ask again. Returns whether the
    /// seat is still this connection's.
    fn at_work(&self, number: u64, at_work: bool) -> bool {
        let mut seats = self.lock();
        let Some(seat) = seats.taken.get_mut(&number) else {
            return false;
        };
        (seat.at_work, seat.since) = (at_work, Instant::now());
        seat.outside = None;
        true
    }

    /// Notes that this thread waits with a request nobody is at work on yet.
    /// It is unparked if the seat is taken away. Returns whether it is still
    /// this connection's.
    fn outside(&self, number: u64) -> bool {
        let here = self.at_work(number, false);
        if let Some(seat) = self.lock().taken.get_mut(&number) {
            seat.outside = Some(thread::current());
        }
        here
    }

    /// Whether the seat is still this connection's.
    fn has(&self, number: u64) -> bool {
        self.lock().taken.contains_key(&number)
    }

    /// Notes whose capability the client has shown.
    fn proved(&self, number: u64, holder: Digest) {
        if let Some(seat) = self.lock().taken.get_mut(&number) {
            seat.holder = Some(holder);
        }
    }

    /// Whether this is the last request a connection may make.
    fn closing(&self) -> bool {
        self.lock().closing
    }

    /// Takes nobody any more and waits for everybody to go. What a client
    /// has sent by now is answered, and nothing it sends later. Returns how
    /// many were still there when the time was up.
    fn empty(&self, within: Duration) -> usize {
        let mut seats = self.lock();
        seats.closing = true;
        for seat in seats.taken.values() {
            // Its thread reads what has arrived, and then an end.
            let _ = seat.stream.shutdown(Shutdown::Read);
        }
        drop(seats);
        let until = Instant::now() + within;
        loop {
            let left = self.lock().taken.len();
            if left == 0 || Instant::now() >= until {
                return left;
            }
            thread::sleep(BREATH);
        }
    }

    fn leave(&self, number: u64) {
        self.lock().taken.remove(&number);
    }
}

impl Seats {
    /// Shows out one of the crowd with the most seats, so that whoever takes
    /// them all makes room itself, and not the agent that has kept a single
    /// seat all day. Those who have not proved a capability are one crowd
    /// however many they are, and the first to go between equals. They must
    /// have some seats: everybody begins as one of them.
    ///
    /// Of a crowd, whoever has kept the server waiting longest goes. An
    /// agent's call that is being answered is let finish. A stranger's is
    /// not, since nothing they can ask for matters.
    fn show_out(&mut self) -> bool {
        let mut seats_of = BTreeMap::new();
        for seat in self.taken.values() {
            *seats_of.entry(seat.holder).or_insert(0_usize) += 1;
        }
        let next = self
            .taken
            .iter()
            .filter(|(_, seat)| seat.holder.is_none() || !seat.at_work)
            .map(|(number, seat)| {
                let crowd = Reverse(seats_of.get(&seat.holder));
                let known = seat.holder.is_some();
                (crowd, known, seat.at_work, seat.since, *number)
            })
            .min();
        let Some(out) = next.and_then(|(.., number)| self.taken.remove(&number)) else {
            return false;
        };
        // Its thread wakes to a closed connection and ends.
        let _ = out.stream.shutdown(Shutdown::Both);
        if let Some(outside) = out.outside {
            outside.unpark();
        }
        true
    }
}

/// The host as the hub sees it between two syncs: it keeps what it is
/// given, and nothing has reached the disk until [`Held::flush`] returns.
struct Held<H> {
    host: H,
    archive: Vec<u8>,
    commands: Vec<Command>,
}

impl<H: Host> Host for Held<H> {
    fn now(&mut self) -> u64 {
        self.host.now()
    }

    fn mark(&self) -> Option<Mark> {
        self.host.mark()
    }

    fn standing(&mut self, grant: &Grant) -> Standing {
        self.host.standing(grant)
    }

    fn arrived(&mut self) -> Vec<(String, String)> {
        self.host.arrived()
    }

    fn filed(&mut self, name: &str, outcome: &Result<Taken, String>) {
        self.host.filed(name, outcome);
    }

    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> std::io::Result<()> {
        self.archive.extend_from_slice(archive);
        self.commands.extend_from_slice(commands);
        Ok(())
    }
}

impl<H: Host> Held<H> {
    fn flush(&mut self) -> std::io::Result<()> {
        self.host.persist(&self.archive, &self.commands)?;
        self.archive.clear();
        self.commands.clear();
        Ok(())
    }
}

/// An answer worked out and not yet let go.
struct Ready {
    what: &'static str,
    outcome: Outcome,
    /// When the request had been read, and how long it then waited.
    asked: Instant,
    waited: Duration,
    send: Box<dyn FnOnce(&Receipts)>,
}

impl Ready {
    fn new<T: 'static>(
        what: &'static str,
        outcome: Outcome,
        (asked, waited): (Instant, Duration),
        reply: Sender<T>,
        answer: T,
    ) -> Ready {
        Ready {
            what,
            outcome,
            asked,
            waited,
            send: Box::new(move |_| drop(reply.send(answer))),
        }
    }
}

/// The one thread that touches the books.
fn books(mut hub: Hub, host: impl Host, queue: &Queue<Job>, watchers: &Watchers, seen: &Seen) {
    let mut wait = Wait::new(watchers);
    let mut held = Held {
        host,
        archive: Vec::new(),
        commands: Vec::new(),
    };
    let mut ready = Vec::new();
    let mut last_sync = Duration::ZERO;
    while let Some(first) = queue.next(&mut wait) {
        let (began, somebody) = (Instant::now(), first.0);
        let mut several = false;
        let mut next = Some(first);
        while let Some((who, job)) = next {
            ready.push(work(job, &mut hub, &mut held).unwrap_or_else(|e| stop(&e)));
            several |= who != somebody;
            let enough = ready.len() >= BATCH || several && began.elapsed() > last_sync.max(SHARE);
            next = if enough { None } else { queue.try_next() };
        }
        let answered = Instant::now();
        // The log's word on the journal goes last, once for the whole flush.
        hub.gateway().vouch();
        let gateway = hub.gateway();
        // One signature for everything since the last flush.
        let receipts = gateway.receipts(|gateway| {
            held.persist(&gateway.take_archive(), &gateway.drain_commands())?;
            held.flush()
        });
        let receipts = receipts.unwrap_or_else(|e| stop(&e));
        if let Some(mark) = held.mark() {
            gateway
                .settle(mark)
                .unwrap_or_else(|e| stop(&std::io::Error::other(e)));
        }
        last_sync = answered.elapsed();
        seen.sessions.store(hub.sessions(), Ordering::Relaxed);
        // Counted first, and then let go: who has an answer finds it counted.
        let mut counts = seen.lock();
        for Ready {
            what,
            outcome,
            asked,
            waited,
            ..
        } in &ready
        {
            counts.observe(what, *outcome, micros(asked.elapsed()), micros(*waited));
        }
        drop(counts);
        for answer in ready.drain(..) {
            (answer.send)(&receipts);
        }
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// The next thing to come down a channel.
fn received<T>(mut from: &Receiver<T>, wait: &mut Wait<'_>) -> Result<T, RecvError> {
    let look = |from: &mut &Receiver<T>| match from.try_recv() {
        Ok(next) => Some(Ok(next)),
        Err(TryRecvError::Disconnected) => Some(Err(RecvError)),
        Err(TryRecvError::Empty) => None,
    };
    wait.until(&mut from, look, |from| from.recv())
}

/// Reads what a connection sends next.
fn read(stream: &mut &TcpStream, into: &mut [u8], wait: &mut Wait<'_>) -> std::io::Result<usize> {
    let mut on = (stream, into, false);
    wait.until(
        &mut on,
        |(stream, into, watched)| {
            if !*watched {
                *watched = true;
                if let Err(e) = stream.set_nonblocking(true) {
                    return Some(Err(e));
                }
            }
            match stream.read(into) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => None,
                read => Some(stream.set_nonblocking(false).and(read)),
            }
        },
        |(stream, into, watched)| {
            if *watched {
                stream.set_nonblocking(false)?;
            }
            stream.read(into)
        },
    )
}

/// Does one job, all but letting the answer go.
fn work(job: Job, hub: &mut Hub, held: &mut Held<impl Host>) -> std::io::Result<Ready> {
    let started = |asked: Instant| (asked, asked.elapsed());
    Ok(match job {
        Job::Learn {
            server,
            offered,
            reply,
        } => {
            let started = started(Instant::now());
            let turn = hub.learn(&server, offered, held)?;
            Ready::new("tools/learn", Outcome::Answered, started, reply, turn)
        }
        Job::Send { from, reply } => {
            let started = started(from.at);
            let step = hub.let_go(&from.who, &from.message, held)?;
            let outcome = match &step {
                Ok(Step::Done(reply)) => Outcome::of(reply.as_ref()),
                Ok(Step::Send(_)) => Outcome::Sent,
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            Ready::new(what, outcome, started, reply, step)
        }
        Job::Told {
            asked,
            said,
            at,
            reply,
        } => {
            let started = started(at);
            let answer = hub.told(*asked, said, held)?;
            let outcome = match &answer {
                Ok(reply) => Outcome::of(Some(reply)),
                Err(_) => Outcome::Denied,
            };
            Ready::new(metrics::ANOTHER_SERVER, outcome, started, reply, answer)
        }
        Job::Review {
            who,
            ask,
            at,
            reply,
        } => {
            let started = started(at);
            let answer = hub.decide(&who, ask, held)?;
            let outcome = match &answer {
                Ok(said) if said["status"] == "refused" => Outcome::Refused,
                Ok(_) => Outcome::Answered,
                Err(_) => Outcome::Denied,
            };
            Ready::new("review", outcome, started, reply, answer)
        }
        Job::Call { from, reply } => {
            let started = started(from.at);
            let answer = hub.reply(&from.who, &from.message, held);
            let outcome = match &answer {
                Ok(Some(reply)) => reply.outcome(),
                Ok(None) => Outcome::Answered,
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            let send = Box::new(move |receipts: &Receipts| {
                let answer = answer.map(|said| said.map(|said| said.seal(receipts)));
                drop(reply.send(answer));
            });
            Ready {
                what,
                outcome,
                asked: from.at,
                waited: started.1,
                send,
            }
        }
    })
}

/// The record could not be kept, so no answer may leave, now or later.
fn stop(e: &std::io::Error) -> ! {
    eprintln!("laicai: storage failed, stopping: {e}");
    std::process::exit(1);
}

/// Reads requests off one connection until it closes or misbehaves.
fn connection(
    mut stream: &TcpStream,
    doors: Doors<'_>,
    room: &Room,
    number: u64,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    stream.set_write_timeout(Some(DAWDLE))?;
    stream.set_nodelay(true)?;
    let mut buffer = Vec::new();
    let mut chunk = [0; 8192];
    let mut out = Vec::new();
    let mut wait = Wait::new(doors.watchers);
    let mut shown = Shown {
        room,
        number,
        token: String::new(),
        who: None,
        holder: None,
    };
    // Whether the last request came with a capability. The cores are not
    // kept busy for anybody else, who could send a byte at a time for ever.
    let mut known = false;
    // Whether the body now arriving was found worth reading.
    let mut worth = false;
    // The space it was given, if it is a large one.
    let mut held = None;
    loop {
        match http::parse(&buffer) {
            Parsed::Headed(mut request) if !worth => {
                worth = shown.may_send_a_body(&request, doors.door);
                let taken = worth && request.length > KEPT;
                if taken {
                    held = shown.space(doors.space, request.length);
                }
                if !worth || taken && held.is_none() {
                    // That it is refused is known already. The rest is not
                    // waited for, so nothing can follow it either.
                    request.close = true;
                    out.clear();
                    if worth {
                        doors.seen.lock().turned_away();
                        plain(&request, &mut out, 429, "too much at once\n");
                    } else {
                        route(&request, doors, &mut shown, &mut out);
                    }
                    stream.write_all(&out)?;
                    return linger(stream, &mut chunk);
                }
            }
            Parsed::Partial | Parsed::Headed(_) => {
                let n = if known {
                    read(&mut stream, &mut chunk, &mut wait)?
                } else {
                    stream.read(&mut chunk)?
                };
                if n == 0 {
                    return Ok(());
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            Parsed::Bad(status) => {
                http::respond(
                    &mut out,
                    status,
                    "text/plain",
                    b"not a request this server takes\n",
                    true,
                );
                return stream.write_all(&out);
            }
            Parsed::Whole(mut request, used) => {
                if !room.at_work(number, true) {
                    return Ok(());
                }
                request.close |= room.closing();
                let close = request.close;
                out.clear();
                known = route(&request, doors, &mut shown, &mut out);
                // Before it is written: who asks and does not read keeps
                // the server waiting.
                room.at_work(number, false);
                buffer.drain(..used);
                // One large request is no reason to hold on to the space.
                buffer.shrink_to(KEPT);
                drop(held.take());
                let mut leaving = None;
                if out.len() > KEPT {
                    leaving = shown.space(doors.space, out.len());
                    if leaving.is_none() {
                        out = Vec::new();
                        let busy = b"too many answers not yet taken\n";
                        http::respond(&mut out, 503, "text/plain", busy, close);
                    }
                }
                send(stream, &out, DAWDLE)?;
                if close {
                    return Ok(());
                }
                out.shrink_to(KEPT);
                drop(leaving);
                worth = false;
            }
        }
    }
}

/// Waits a moment for a client to finish sending what will not be read.
/// Closed at once, the connection would be reset, and the client might
/// never see why it was turned away.
fn linger(mut stream: &TcpStream, chunk: &mut [u8]) -> std::io::Result<()> {
    stream.shutdown(Shutdown::Write)?;
    stream.set_read_timeout(Some(LINGER))?;
    let until = Instant::now() + LINGER;
    while Instant::now() < until && stream.read(chunk)? > 0 {}
    Ok(())
}

/// The capability a connection last showed. A client shows the same one
/// with every request, and its signature is checked once.
struct Shown<'a> {
    room: &'a Room,
    number: u64,
    token: String,
    who: Option<Arc<Admitted>>,
    /// Whose the last good token was.
    holder: Option<Digest>,
}

impl Shown<'_> {
    /// Whose `token` it is.
    fn admit(
        &mut self,
        token: &str,
        cell: Option<CellId>,
        side: Side,
        door: &Door,
    ) -> Result<Arc<Admitted>, Denied> {
        if let Some(who) = self.who.as_ref().filter(|_| self.token == token) {
            if cell.is_some_and(|cell| cell != who.grant().cell) {
                return Err(Denied::NotEntitled);
            }
            return Ok(Arc::clone(who));
        }
        let caller = Caller { token, cell };
        let who = Arc::new(door.admit(caller, side, crate::args::now())?);
        self.room.proved(self.number, who.holder());
        self.holder = Some(who.holder());
        if !caller.by_company() {
            token.clone_into(&mut self.token);
            self.who = Some(Arc::clone(&who));
        }
        Ok(who)
    }

    /// A place among the requests of `holder` in the server. One that has to
    /// wait for it is nothing the server is at work on, and gives up its
    /// seat like anybody who waits: nothing has been done yet.
    fn place<'a>(&self, crowd: &'a Crowd, holder: Digest, body: &[u8]) -> Option<Place<'a>> {
        let size = 1 + body.len() / LARGE;
        crowd.join(holder, size).or_else(|| {
            let wanted = || self.room.has(self.number);
            if !self.room.outside(self.number) {
                return None;
            }
            let place = crowd.wait(holder, size, PATIENCE, wanted)?;
            self.room.at_work(self.number, true).then_some(place)
        })
    }

    /// So many bytes for a body or an answer of whoever this is, if they have
    /// not taken too many already.
    fn space<'a>(&self, space: &'a Crowd, bytes: usize) -> Option<Place<'a>> {
        space.join(self.holder?, bytes)
    }

    /// Whether whoever sent the head of `request` may go on to the body: it
    /// goes somewhere bodies go, and with a good token.
    fn may_send_a_body(&mut self, request: &Request<'_>, door: &Door) -> bool {
        let (side, cell) = match place(request.path) {
            Some(("/mcp", cell)) => (Side::Tools, cell),
            Some(("/review", cell)) if request.length <= LARGE => (Side::Review, cell),
            _ => return false,
        };
        request.method == "POST"
            && !request.from_a_browser
            && request
                .bearer
                .is_some_and(|token| self.admit(token, cell, side, door).is_ok())
    }
}

/// Where a path leads, and for which client: `/mcp/2` is `/mcp` for client
/// 2. `None` if the end of it should be a number and is not.
fn place(path: &str) -> Option<(&str, Option<CellId>)> {
    match path.rsplit_once('/') {
        Some((door @ ("/mcp" | "/review"), number)) => {
            Some((door, Some(CellId(number.parse().ok()?))))
        }
        _ => Some((path, None)),
    }
}

/// Answers one request into `out`. Returns whether it came with a capability
/// that was honoured.
fn route(
    request: &Request<'_>,
    doors: Doors<'_>,
    shown: &mut Shown<'_>,
    out: &mut Vec<u8>,
) -> bool {
    let front = &doors.door.front;
    if request.from_a_browser {
        return plain(request, out, 403, "browsers are not served here\n");
    }
    let Some((path, cell)) = place(request.path) else {
        return plain(request, out, 404, "nothing here\n");
    };
    match (request.method, path) {
        ("GET", "/healthz") => plain(request, out, 200, "ok\n"),
        ("GET", "/metrics") => {
            let seen = doors.seen;
            let text = seen.lock().render(seen.sessions.load(Ordering::Relaxed));
            let kind = "text/plain; version=0.0.4";
            http::respond(out, 200, kind, text.as_bytes(), request.close);
            false
        }
        ("GET", path) if Front::describes(path) => match &front.metadata {
            Some(text) => {
                let kind = "application/json";
                http::respond(out, 200, kind, text.as_bytes(), request.close);
                false
            }
            None => plain(request, out, 404, "nothing here\n"),
        },
        ("POST", "/mcp") => call(request, doors, cell, shown, out),
        ("GET" | "POST", "/review") => review(request, doors, cell, shown, out),
        (_, "/mcp" | "/review" | "/healthz" | "/metrics") => {
            plain(request, out, 405, "wrong method\n")
        }
        _ => plain(request, out, 404, "nothing here\n"),
    }
}

/// Answers in a line of text, to somebody who showed no capability.
fn plain(request: &Request<'_>, out: &mut Vec<u8>, status: u16, text: &str) -> bool {
    http::respond(out, status, "text/plain", text.as_bytes(), request.close);
    false
}

/// [`plain`], with what an OAuth client needs to go and get a token.
fn refuse(
    request: &Request<'_>,
    front: &Front,
    out: &mut Vec<u8>,
    status: u16,
    text: &str,
) -> bool {
    let challenge = front.challenge(status);
    http::respond_with(
        out,
        status,
        "text/plain",
        text.as_bytes(),
        request.close,
        challenge.as_deref(),
    );
    false
}

/// An agent's message, for the hub to answer.
fn call(
    request: &Request<'_>,
    doors: Doors<'_>,
    cell: Option<CellId>,
    shown: &mut Shown<'_>,
    out: &mut Vec<u8>,
) -> bool {
    let at = Instant::now();
    let Doors { door, lines, .. } = doors;
    let front = &door.front;
    let json = "application/json";
    let Some(token) = request.bearer else {
        doors.seen.lock().turned_away();
        return refuse(request, front, out, 401, "a capability is required\n");
    };
    let who = match shown.admit(token, cell, Side::Tools, door) {
        Ok(who) => who,
        Err(denied) => {
            doors.seen.lock().turned_away();
            return turn_away(request, front, out, denied);
        }
    };
    let holder = who.holder();
    let Some(_place) = shown.place(doors.crowd, holder, request.body) else {
        doors.seen.lock().turned_away();
        return plain(request, out, 429, "too many requests at once\n");
    };
    let Some(message) = message(request.body, doors.large) else {
        let error = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } });
        http::respond(out, 400, json, error.to_string().as_bytes(), request.close);
        return true;
    };
    let from = Asked { who, message, at };
    let answered = if !lines.is_empty() && hub::addressed(&from.message) {
        elsewhere(doors, from)
    } else {
        let (reply, answer) = mpsc::channel();
        ask_books(doors, holder, Job::Call { from, reply }, &answer)
            .map(|answered| answered.map(|said| said.map(Sealed::into_value)))
    };
    match answered {
        Some(Ok(Some(reply))) => {
            http::respond(out, 200, json, reply.to_string().as_bytes(), request.close);
            true
        }
        Some(Ok(None)) => {
            http::respond(out, 202, "text/plain", b"", request.close);
            true
        }
        Some(Err(denied)) => turn_away(request, front, out, denied),
        None => {
            doors.seen.lock().turned_away();
            plain(request, out, 503, "busy\n")
        }
    }
}

/// A call to another vendor's tool: let go by the books, put to the
/// vendor, and back through the books with the answer. `None` if there is
/// nobody at the books.
fn elsewhere(doors: Doors<'_>, from: Asked) -> Option<Result<Option<Value>, Denied>> {
    let who = from.who.holder();
    let (reply, answer) = mpsc::channel();
    let asked = match ask_books(doors, who, Job::Send { from, reply }, &answer)? {
        Ok(Step::Send(asked)) => asked,
        Ok(Step::Done(reply)) => return Some(Ok(reply)),
        Err(denied) => return Some(Err(denied)),
    };
    let said = doors.lines.ask(&asked);
    let at = Instant::now();
    let (reply, answer) = mpsc::channel();
    let job = Job::Told {
        asked,
        said,
        at,
        reply,
    };
    doors.jobs.push(who, job);
    Some(answer.recv().ok()?.map(Some))
}

/// A person at the review door: what waits, or a decision on it.
fn review(
    request: &Request<'_>,
    doors: Doors<'_>,
    cell: Option<CellId>,
    shown: &mut Shown<'_>,
    out: &mut Vec<u8>,
) -> bool {
    let at = Instant::now();
    let front = &doors.door.front;
    let Some(token) = request.bearer else {
        doors.seen.lock().turned_away();
        return refuse(
            request,
            front,
            out,
            401,
            "a reviewer's capability is required\n",
        );
    };
    let who = match shown.admit(token, cell, Side::Review, doors.door) {
        Ok(who) => who,
        Err(denied) => {
            doors.seen.lock().turned_away();
            return turn_away(request, front, out, denied);
        }
    };
    if request.length > LARGE {
        return plain(request, out, 413, "a decision is short\n");
    }
    let holder = who.holder();
    let Some(_place) = shown.place(doors.crowd, holder, request.body) else {
        doors.seen.lock().turned_away();
        return plain(request, out, 429, "too many requests at once\n");
    };
    let ask = if request.method == "GET" {
        Review::Waiting
    } else if let Some(decision) = decision(request.body) {
        decision
    } else {
        return plain(
            request,
            out,
            400,
            "send {\"reservation\": <number>, \"decision\": \"approve\" or \"decline\", \"reviewed\": true or false}, or {\"call\": <number>, \"decision\": \"release\" or \"decline\", \"reviewed\": true or false}\n",
        );
    };
    let (reply, answer) = mpsc::channel();
    let job = Job::Review {
        who,
        ask,
        at,
        reply,
    };
    match ask_books(doors, holder, job, &answer) {
        Some(Ok(said)) => {
            let status = if said["status"] == "refused" {
                409
            } else {
                200
            };
            let body = said.to_string();
            http::respond(
                out,
                status,
                "application/json",
                body.as_bytes(),
                request.close,
            );
            true
        }
        Some(Err(denied)) => turn_away(request, front, out, denied),
        None => {
            doors.seen.lock().turned_away();
            plain(request, out, 503, "busy\n")
        }
    }
}

/// Says why the hub would not hear a request.
fn turn_away(request: &Request<'_>, front: &Front, out: &mut Vec<u8>, denied: Denied) -> bool {
    let (status, why) = match denied {
        Denied::BadToken => (401, "that capability is not valid here\n"),
        Denied::NotAReviewer => (403, "an agent's capability decides nothing\n"),
        Denied::Full => (503, "busy\n"),
        Denied::NotEntitled => (403, "that login opens nothing here\n"),
        Denied::WhichClient => (
            400,
            "that login serves several clients: put the number of one at the end, as in /mcp/1\n",
        ),
        Denied::Unsure => (503, "whether that token is good cannot be told just now\n"),
    };
    refuse(request, front, out, status, why)
}

/// Reads a reviewer's decision. Every field must be there and be what it
/// says: a decision is not the place to guess at a default.
fn decision(body: &[u8]) -> Option<Review> {
    let said: Value = serde_json::from_slice(body).ok()?;
    let fields = said.as_object()?;
    if fields.len() != 3 {
        return None;
    }
    let said = |key: &str| fields.get(key)?.as_str();
    let reviewed = fields.get("reviewed")?.as_bool()?;
    if let Some(call) = fields.get("call") {
        return Some(Review::Release {
            call: call.as_u64()?,
            send: either(said("decision")?, "release")?,
            reviewed,
        });
    }
    Some(Review::Decide {
        reservation: fields.get("reservation")?.as_u64()?,
        post: either(said("decision")?, "approve")?,
        reviewed,
    })
}

/// Whether a decision is `yes` or `decline`; `None` if it is neither.
fn either(decision: &str, yes: &str) -> Option<bool> {
    match decision {
        "decline" => Some(false),
        said => (said == yes).then_some(true),
    }
}

/// Queues a job of `who` and waits for its answer. `None` if there is nobody
/// at the books, which is only so while the process ends.
fn ask_books<T>(doors: Doors<'_>, who: Digest, job: Job, answer: &Receiver<T>) -> Option<T> {
    doors.jobs.push(who, job);
    received(answer, &mut Wait::soon(doors.watchers)).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::RecvTimeoutError;

    use laicai_flow::{Grant, Issuer, Policy, Tool};
    use laicai_sim::fixture::{self, ADLER};
    use laicai_wire::Keys;

    use super::*;
    use crate::args::{DEMO_ISSUER, DEMO_NOTARY, DEMO_PSEUDONYMS};

    #[test]
    fn a_full_room_shows_out_the_largest_crowd_and_nobody_at_work() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap();
        let stream = Arc::new(TcpStream::connect(at).unwrap());
        let room = Room::default();
        let sit = |holder| {
            let number = room.seat(&stream, 6)?;
            if let Some(holder) = holder {
                room.proved(number, holder);
            }
            Some(number)
        };
        let here = || room.lock().taken.keys().copied().collect::<Vec<_>>();
        let [crowd, other] = [1, 2].map(|n| Some(Digest([n; 32])));

        // One agent's seat, which has waited longest, and five of another.
        assert_eq!(sit(other), Some(0));
        for number in 1..6 {
            assert_eq!(sit(crowd), Some(number));
        }
        // They make room for whoever comes, until the strangers are as many.
        // From then on strangers make room for each other.
        assert!(room.at_work(2, true));
        for number in 6..9 {
            assert_eq!(sit(None), Some(number));
        }
        assert_eq!(here(), [0, 2, 5, 6, 7, 8]);
        // A request in hand does not save one, if no other is without.
        for number in 6..9 {
            assert!(room.at_work(number, true));
        }
        assert_eq!(sit(None), Some(9));
        assert_eq!(sit(None), Some(10));
        assert_eq!(here(), [0, 2, 5, 7, 8, 10]);
        assert!(!room.at_work(6, true), "its seat is gone");

        // When everybody is an agent at work there is no seat, until one of
        // them only waits.
        for number in here() {
            room.proved(number, Digest([1; 32]));
            assert!(room.at_work(number, true));
        }
        assert_eq!(sit(None), None);
        let waits = here()[3];
        assert!(room.at_work(waits, false));
        assert_eq!(sit(None), Some(11));
        assert!(!room.has(waits));
    }

    #[test]
    fn whoever_waits_outside_can_be_shown_out() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap();
        let stream = Arc::new(TcpStream::connect(at).unwrap());
        let (room, crowd) = (&Room::default(), &Crowd::new(MOST_AT_ONCE, ALL_AT_ONCE));
        let holder = Digest([1; 32]);
        let number = room.seat(&stream, 1).unwrap();
        room.proved(number, holder);
        assert!(room.at_work(number, true));
        let inside: Vec<_> = (0..MOST_AT_ONCE)
            .map(|_| crowd.join(holder, 1).unwrap())
            .collect();
        thread::scope(|scope| {
            let shown = Shown {
                room,
                number,
                token: String::new(),
                who: None,
                holder: None,
            };
            let outside = scope.spawn(move || shown.place(crowd, holder, b"").is_some());
            let until = Instant::now() + PATIENCE / 2;
            while room.seat(&stream, 1).is_none() {
                assert!(Instant::now() < until, "it holds on to its seat");
                thread::yield_now();
            }
            assert!(!outside.join().unwrap(), "it has no seat to answer from");
            assert!(Instant::now() < until, "and leaves at once");
            drop(inside);
        });
    }

    #[test]
    fn a_large_request_counts_for_its_size() {
        let (room, crowd) = (&Room::default(), &Crowd::new(MOST_AT_ONCE, ALL_AT_ONCE));
        let holder = Digest([1; 32]);
        let shown = Shown {
            room,
            number: 0,
            token: String::new(),
            who: None,
            holder: None,
        };
        let small = shown.place(crowd, holder, b"{}").unwrap();
        let large = shown.place(crowd, holder, &vec![b' '; http::MAX_BODY]);
        assert!(large.is_some());
        assert!(crowd.join(holder, http::MAX_BODY / LARGE).is_none());
        drop(small);
        assert!(crowd.join(holder, MOST_AT_ONCE / 4).is_some());
    }

    #[test]
    fn a_client_that_takes_an_answer_by_drops_does_not_get_all_of_it() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let (server, _) = door.accept().unwrap();
        let patience = Duration::from_millis(20);
        server.set_write_timeout(Some(patience)).unwrap();
        let answer = vec![7; 24 << 20];
        thread::scope(|scope| {
            let sent = scope.spawn(|| {
                let sent = send(&server, &answer, patience);
                server.shutdown(Shutdown::Both).unwrap();
                sent
            });
            // Never idle for as long as it is waited for at a time.
            let mut drop = vec![0; 64 << 10];
            while matches!(client.read(&mut drop), Ok(1..)) {
                thread::sleep(patience / 10);
            }
            assert!(sent.join().unwrap().is_err());
        });
        // One that takes it gets it.
        let (mut client, answer) = (
            TcpStream::connect(door.local_addr().unwrap()).unwrap(),
            answer,
        );
        let (server, _) = door.accept().unwrap();
        thread::scope(|scope| {
            let sent = scope.spawn(|| send(&server, &answer, DAWDLE));
            let mut all = vec![0; answer.len()];
            client.read_exact(&mut all).unwrap();
            assert!(sent.join().unwrap().is_ok());
        });
    }

    /// A disk that says when a sync begins and ends it only when told to.
    struct Slow {
        begun: Sender<usize>,
        finish: Receiver<()>,
    }

    impl Host for Slow {
        fn mark(&self) -> Option<Mark> {
            None
        }

        fn now(&mut self) -> u64 {
            1
        }

        fn persist(&mut self, archive: &[u8], _: &[Command]) -> std::io::Result<()> {
            let _ = self.begun.send(archive.len());
            let _ = self.finish.recv();
            Ok(())
        }
    }

    #[test]
    fn no_answer_leaves_before_its_record_is_on_disk_and_waiting_answers_share_a_sync() {
        let issuer = Issuer::from_seed(&DEMO_ISSUER);
        let keys = Keys {
            notary: DEMO_NOTARY,
            pseudonyms: DEMO_PSEUDONYMS,
        };
        let hub = Hub::new(
            fixture::office().0,
            Policy::shipped(),
            &keys,
            issuer.public(),
        );
        let token = issuer.issue(&Grant::new("copilot", ADLER, &[Tool::Nav], u64::MAX, 1));
        let who = Arc::new(hub.admit(&token).unwrap());
        let nav = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "nav", "arguments": {} } });

        let jobs = Arc::new(Queue::default());
        let queue = Arc::clone(&jobs);
        let (begun, syncs) = mpsc::channel();
        let (finish, gate) = mpsc::channel();
        let disk = Slow {
            begun,
            finish: gate,
        };
        thread::spawn(move || {
            books(hub, disk, &queue, &Watchers::here(), &Seen::default());
        });
        let ask = || {
            let (reply, answer) = mpsc::channel();
            let from = Asked {
                who: Arc::clone(&who),
                message: nav.clone(),
                at: Instant::now(),
            };
            jobs.push(who.holder(), Job::Call { from, reply });
            answer
        };
        let brief = Duration::from_millis(50);

        // One request: answered in memory, and held while the disk works.
        let first = ask();
        let one = syncs.recv().unwrap();
        assert!(one > 0);
        assert_eq!(first.recv_timeout(brief), Err(RecvTimeoutError::Timeout));

        // Three more arrive during that sync.
        let more = [ask(), ask(), ask()];
        finish.send(()).unwrap();
        assert!(first.recv().unwrap().is_ok());

        // They are answered together and go to the disk as one write, under
        // one signature.
        let head = 149;
        assert_eq!(syncs.recv().unwrap(), 3 * (one - head) + head);
        for answer in &more {
            assert_eq!(answer.recv_timeout(brief), Err(RecvTimeoutError::Timeout));
        }
        finish.send(()).unwrap();
        for answer in &more {
            assert!(answer.recv().unwrap().is_ok());
        }
        assert_eq!(syncs.try_recv().ok(), None);
    }
}
