//! `laicai serve --listen`: MCP over HTTP, for many agents at once.
//!
//! One thread owns the books. Connections are threads that only read and
//! write, and every request crosses to it through [`crate::queue`], where
//! agents take turns. A sync takes milliseconds and an answer microseconds,
//! so another thread has the disk. It syncs once for all answers that are
//! ready, and only then lets them go, and meanwhile the first works out the
//! next.
//!
//! Seats and space are shared out by agent. When every connection is taken,
//! the next gets the seat of whoever has kept the server waiting longest, in
//! the largest crowd. Bodies arriving and answers leaving may take so much
//! for one agent and so much for all. What one agent has beyond half the
//! connections waits, and in the end gets a 429.
//!
//! A token is checked by its connection, once the head of the request is
//! there. A stranger's body is not read and costs the books nothing.
//!
//! A call to another vendor's server crosses the queue twice, and its
//! connection waits in between. Told to stop, the server answers what it was
//! asked and ends; one that is killed loses only questions.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

use laicai_core::Digest;
use laicai_wire::Host;
use laicai_wire::door::Admitted;
use laicai_wire::http::{self, Parsed};
use laicai_wire::hub::{Call, Denied, Hub, Review, Step, Unanswered};
use laicai_wire::reply::Sealed;
use laicai_wire::wait::{Wait, Watchers};
use serde_json::Value;

use crate::disk::Files;
use crate::queue::{Crowd, Queue};
use crate::servers::Lines;
use crate::sso::Door;
use crate::threads::sync::mpsc::{self, Receiver, RecvError, Sender, TryRecvError};

mod answering;
mod books;
mod keeping;
mod room;

use answering::{Shown, plain, route};
use books::{books, keeper};
use room::{Room, Seen};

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
        reply: Sender<Result<Sealed, Denied>>,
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
    (host, files): (impl Host + Send + 'static, Files),
    door: Door,
    commands: BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    let jobs = Arc::new(Queue::default());
    let queue = Arc::clone(&jobs);
    let watchers = Arc::new(Watchers::here());
    let seen = Arc::new(Seen::default());
    let (among, counts) = (Arc::clone(&watchers), Arc::clone(&seen));
    let failed = |e| format!("could not start the books' threads: {e}");
    let keeper = keeper(files, &jobs, &watchers, &seen).map_err(failed)?;
    thread::Builder::new()
        .name("books".into())
        .spawn(move || books(hub, host, &queue, keeper, &among, &counts))
        .map_err(failed)?;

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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use laicai_flow::{Grant, Issuer, Policy, Tool};
    use laicai_seal::archive;
    use laicai_sim::fixture::{self, ADLER};
    use laicai_wire::{Keys, Standing};

    use laicai_book::store::{Sizes, disk::MemDisk};
    use laicai_book::{Command, Journal, MemStorage, journal::Mark};
    use laicai_wire::restart::{History, restart};
    use serde_json::json;

    use super::books::Keeps;
    use super::*;
    use crate::args::{DEMO_ISSUER, DEMO_NOTARY, DEMO_PSEUDONYMS};
    use crate::threads::{in_many_orders, thread as drawn};

    #[test]
    fn a_full_room_shows_out_the_largest_crowd_and_nobody_at_work() {
        in_many_orders(1, || {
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
        });
    }

    #[test]
    fn whoever_waits_outside_can_be_shown_out() {
        in_many_orders(300, || {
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
            drawn::scope(|scope| {
                let shown = Shown {
                    room,
                    number,
                    token: String::new(),
                    who: None,
                    holder: None,
                };
                let outside = scope.spawn(move || shown.place(crowd, holder, b"").is_some());
                // Held on to, the seat would never be free.
                while room.seat(&stream, 1).is_none() {
                    drawn::yield_now();
                }
                assert!(!outside.join().unwrap(), "it has no seat to answer from");
                drop(inside);
            });
        });
    }

    #[test]
    fn a_large_request_counts_for_its_size() {
        in_many_orders(1, || {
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
        });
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

    /// A host that does something whenever somebody is being answered.
    struct Door<F>(F);

    impl<F: FnMut()> Host for Door<F> {
        fn mark(&self) -> Option<Mark> {
            None
        }

        fn now(&mut self) -> u64 {
            1
        }

        fn standing(&mut self, _: &Grant) -> Standing {
            (self.0)();
            Standing::Good
        }

        fn persist(&mut self, _: &[u8], _: &[Command]) -> std::io::Result<()> {
            unreachable!("the books' thread leaves this to the other")
        }
    }

    /// A disk whose syncs take until so many more are being answered.
    struct Slow {
        answering: Receiver<()>,
        until: VecDeque<usize>,
        stored: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl Keeps for Slow {
        fn keep(&mut self, archive: &[u8], _: &[Command]) -> std::io::Result<Option<Mark>> {
            for _ in 0..self.until.pop_front().unwrap_or(0) {
                self.answering.recv().unwrap();
            }
            drawn::yield_now();
            self.stored.lock().unwrap().push(archive.to_vec());
            Ok(None)
        }
    }

    fn nav(id: u64) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "nav", "arguments": {} } })
    }

    #[test]
    fn answers_are_worked_out_during_a_sync_and_none_leaves_before_its_own() {
        let issuer = Issuer::from_seed(&DEMO_ISSUER);
        let token = issuer.issue(&Grant::new("copilot", ADLER, &[Tool::Nav], u64::MAX, 1));
        in_many_orders(400, move || {
            let keys = Keys {
                notary: DEMO_NOTARY,
                pseudonyms: DEMO_PSEUDONYMS,
            };
            let world = fixture::office().0;
            let hub = Hub::new(world, Policy::shipped(), &keys, issuer.public());
            let who = Arc::new(hub.admit(&token).unwrap());

            let jobs = Arc::new(Queue::default());
            let (asked, answering) = mpsc::channel();
            let stored = Arc::new(Mutex::new(Vec::new()));
            // The first sync ends when the first and four more are being
            // answered. If the books stood still for it, nothing would end.
            // Four are a full flush, and it has to wait for the disk.
            let disk = Slow {
                answering,
                until: [5].into(),
                stored: Arc::clone(&stored),
            };
            let (queue, seen) = (Arc::clone(&jobs), Arc::new(Seen::default()));
            let watchers = Arc::new(Watchers::new(1));
            let keeper = keeper(disk, &jobs, &watchers, &seen).unwrap();
            let door = Door(move || {
                let _ = asked.send(());
            });
            let books = drawn::spawn(move || {
                // The policy engine asks how much stack is left, and would be
                // told about the test's.
                stacker::grow(4 << 20, || {
                    books(hub, door, &queue, keeper, &watchers, &seen);
                });
            });
            let ask = |id| {
                let (reply, answer) = mpsc::channel();
                let from = Asked {
                    who: Arc::clone(&who),
                    message: nav(id),
                    at: Instant::now(),
                };
                jobs.push(who.holder(), Job::Call { from, reply });
                answer
            };
            // An answer is here only if a flush that has it is on the disk.
            let answers = [1, 2, 3, 4, 5].map(&ask);
            for answer in answers {
                let answer = answer.recv().unwrap().unwrap().unwrap().into_value();
                let receipt = &answer["result"]["structuredContent"]["receipt"];
                let log = stored.lock().unwrap().concat();
                let size = receipt["tree_size"].as_u64().unwrap();
                let entries = archive::frames(&log).filter(|frame| {
                    let frame = &frame.as_ref().unwrap().1;
                    matches!(frame, archive::Frame::Entry { .. })
                });
                assert!(size <= entries.count() as u64, "{receipt}");
            }
            jobs.close();
            books.join().unwrap();
        });
    }

    /// A journal in memory, and no log. No checkpoint may appear while a flush
    /// is on its way: it is the one there was when its answer was worked out.
    struct Journaled {
        journal: Journal<MemStorage>,
        pages: MemDisk,
        seen: Arc<Mutex<Option<Vec<u8>>>>,
    }

    fn checkpoint(pages: &MemDisk) -> Option<Vec<u8>> {
        pages.files().files.get("checkpoint").cloned()
    }

    impl Keeps for Journaled {
        fn keep(&mut self, _: &[u8], commands: &[Command]) -> std::io::Result<Option<Mark>> {
            drawn::yield_now();
            assert_eq!(checkpoint(&self.pages), *self.seen.lock().unwrap());
            self.journal.append_all(commands).unwrap();
            Ok(Some(self.journal.mark()))
        }
    }

    #[test]
    fn the_books_move_their_history_to_the_disk_between_two_flushes() {
        let issuer = Issuer::from_seed(&DEMO_ISSUER);
        let token = issuer.issue(&Grant::new("copilot", ADLER, &Tool::ALL, u64::MAX, 1));
        in_many_orders(20, move || {
            let keys = Keys {
                notary: DEMO_NOTARY,
                pseudonyms: DEMO_PSEUDONYMS,
            };
            let (world, setup) = fixture::office();
            let mut hub = Hub::new(world, Policy::shipped(), &keys, issuer.public());
            let who = Arc::new(hub.admit(&token).unwrap());
            let pages = MemDisk::default();
            let history = History {
                disk: Arc::new(pages.clone()),
                sizes: Sizes {
                    stretch: 2,
                    fanout: 2,
                    cache: 8,
                    threads: false,
                },
            };
            let journal = Some(MemStorage::default());
            let resumed = restart(hub.gateway(), &setup, None, journal, Some(history), false);
            let last = Arc::new(Mutex::new(None));
            let disk = Journaled {
                journal: resumed.unwrap().journal.unwrap(),
                pages: pages.clone(),
                seen: Arc::clone(&last),
            };
            let look = pages.clone();
            let door = Door(move || *last.lock().unwrap() = checkpoint(&look));
            let begun = checkpoint(&pages);

            let jobs = Arc::new(Queue::default());
            let (queue, seen) = (Arc::clone(&jobs), Arc::new(Seen::default()));
            let watchers = Arc::new(Watchers::new(1));
            let keeper = keeper(disk, &jobs, &watchers, &seen).unwrap();
            let books = drawn::spawn(move || {
                stacker::grow(4 << 20, || {
                    books(hub, door, &queue, keeper, &watchers, &seen);
                });
            });
            let mut before = begun.clone();
            for id in 7..27 {
                let fee = json!({ "kind": "fee", "currency": "EUR", "amount": "1.00",
                                  "effective": "2026-06-02" });
                let message = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                    "params": { "name": "propose_booking", "arguments":
                        { "id": id, "reading": fee, "second_reading": fee } } });
                let (reply, answer) = mpsc::channel();
                let from = Asked {
                    who: Arc::clone(&who),
                    message,
                    at: Instant::now(),
                };
                jobs.push(who.holder(), Job::Call { from, reply });
                let answer = answer.recv().unwrap().unwrap().unwrap().into_value();
                assert!(answer.to_string().contains("reserved"), "{answer}");
                if id == 16 {
                    before = checkpoint(&pages);
                    assert_ne!(before, begun);
                }
            }
            jobs.close();
            books.join().unwrap();
            assert_ne!(checkpoint(&pages), before);
        });
    }
}
