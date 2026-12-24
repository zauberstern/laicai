//! `laicai serve --listen`: MCP over HTTP, for many agents at once.
//!
//! Connections are cheap threads that read and write; they hold no state
//! worth protecting. Every request crosses one bounded queue to the one
//! thread that owns the books, which answers them in order and has each
//! answer on disk before it leaves. When the queue is full the next
//! request is told so at once, with a 503, instead of waiting in a line
//! that only grows.
//!
//! The disk is the slow part: a sync takes milliseconds and an answer
//! takes microseconds. So the books thread answers whatever is already
//! waiting, syncs once for all of it, and only then lets the replies go.
//! One agent alone waits for one sync, as before. A hundred wait for one
//! between them.
//!
//! Seats are for those with something to say. When every connection is
//! taken, the next one gets the seat of whoever has kept the server
//! waiting longest, those who never proved a capability first. Opening
//! connections and saying nothing therefore shuts nobody out.
//!
//! A call to another vendor's server crosses the queue twice, once to be
//! let go and once with the answer. The vendor is waited for in between, by
//! the connection that asked, while the books go on serving everyone else.
//!
//! There is no shutdown procedure. Everything promised is already synced,
//! so stopping the process is the procedure.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, RecvError, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laicai_book::{Command, Mark};
use laicai_core::CellId;
use laicai_flow::Grant;
use laicai_wire::http::{self, Parsed, Request};
use laicai_wire::hub::{self, Call, Caller, Denied, Hub, Review, Step, Unanswered};
use laicai_wire::metrics::{self, Metrics, Outcome};
use laicai_wire::wait::{Wait, Watchers};
use laicai_wire::{Host, Logins, Received, Standing};

use crate::servers::Lines;
use crate::sso::Front;
use serde_json::{Value, json};

/// Connections served at once. The next one takes the seat of one that is
/// only waiting, and is refused if there is none.
const MAX_CONNECTIONS: usize = 512;
/// Requests that may wait for the books; the next one is refused.
const QUEUE: usize = 1024;
/// Answers that may share one sync. It bounds how long the first of them
/// waits for the last.
const BATCH: usize = 256;
/// How long a connection may sit silent before it is dropped.
const IDLE: Duration = Duration::from_secs(60);

/// What a connection asks of the thread that owns the books.
pub(crate) enum Job {
    Call {
        from: Asked,
        reply: Sender<Result<Option<Value>, Denied>>,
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
        reply: Sender<Result<Value, Denied>>,
    },
    /// The tools another server offers now.
    Learn {
        server: String,
        offered: Vec<Value>,
        reply: Sender<u64>,
    },
    Review {
        token: String,
        cell: Option<CellId>,
        ask: Review,
        reply: Sender<Result<Value, Denied>>,
    },
    Metrics {
        reply: Sender<String>,
    },
}

/// An agent's message, and what it came with.
pub(crate) struct Asked {
    token: String,
    cell: Option<CellId>,
    message: Value,
}

impl Asked {
    fn caller(&self) -> Caller<'_> {
        Caller {
            token: &self.token,
            cell: self.cell,
        }
    }
}

/// Serves until the process is stopped.
pub(crate) fn run(
    listener: &TcpListener,
    hub: Hub,
    host: impl Host + Send + 'static,
    front: Front,
    commands: BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    let (jobs, queue) = mpsc::sync_channel(QUEUE);
    let watchers = Arc::new(Watchers::here());
    let among = Arc::clone(&watchers);
    std::thread::Builder::new()
        .name("books".into())
        .spawn(move || books(hub, host, &queue, &among))
        .map_err(|e| format!("could not start the books thread: {e}"))?;

    let lines = Arc::new(Lines::open(commands, &jobs)?);

    let (room, front) = (Arc::new(Room::default()), Arc::new(front));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let stream = Arc::new(stream);
        let Some(number) = room.seat(&stream, MAX_CONNECTIONS) else {
            let mut out = Vec::new();
            http::respond(&mut out, 503, "text/plain", b"too many connections\n", true);
            let _ = (&*stream).write_all(&out);
            continue;
        };
        let (jobs, seats) = (jobs.clone(), Arc::clone(&room));
        let (front, lines) = (Arc::clone(&front), Arc::clone(&lines));
        let watchers = Arc::clone(&watchers);
        let spawned = std::thread::Builder::new()
            .name("connection".into())
            .spawn(move || {
                // A connection that fails has failed for its client only.
                let doors = Doors {
                    jobs: &jobs,
                    front: &front,
                    lines: &lines,
                    watchers: &watchers,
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
    jobs: &'a SyncSender<Job>,
    front: &'a Front,
    lines: &'a Lines,
    watchers: &'a Watchers,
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
}

struct Seat {
    stream: Arc<TcpStream>,
    /// Whether a capability it sent was ever honoured.
    known: bool,
    /// Since when the server has waited for its next whole request; `None`
    /// while the server is the one working.
    waiting: Option<Instant>,
}

impl Room {
    fn lock(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Seats a connection and returns its number. In a full room somebody
    /// who is only waiting is shown out for it; `None` if nobody is.
    fn seat(&self, stream: &Arc<TcpStream>, most: usize) -> Option<u64> {
        let mut seats = self.lock();
        if seats.taken.len() >= most {
            let idlest = seats
                .taken
                .iter()
                .filter_map(|(number, seat)| Some((seat.known, seat.waiting?, *number)))
                .min()?;
            if let Some(out) = seats.taken.remove(&idlest.2) {
                // Its thread wakes to a closed connection and ends.
                let _ = out.stream.shutdown(Shutdown::Both);
            }
        }
        let number = seats.next;
        seats.next += 1;
        seats.taken.insert(
            number,
            Seat {
                stream: Arc::clone(stream),
                known: false,
                waiting: Some(Instant::now()),
            },
        );
        Some(number)
    }

    /// Notes that a whole request has arrived and is being answered.
    /// Returns whether the seat is still this connection's.
    fn heard(&self, number: u64) -> bool {
        self.lock()
            .taken
            .get_mut(&number)
            .map(|seat| seat.waiting = None)
            .is_some()
    }

    /// Notes that the answer is sent and the next request is awaited.
    fn answered(&self, number: u64, known: bool) {
        if let Some(seat) = self.lock().taken.get_mut(&number) {
            seat.known |= known;
            seat.waiting = Some(Instant::now());
        }
    }

    fn leave(&self, number: u64) {
        self.lock().taken.remove(&number);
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

    fn logins(&mut self) -> Logins {
        self.host.logins()
    }

    fn arrived(&mut self) -> Vec<(String, String)> {
        self.host.arrived()
    }

    fn filed(&mut self, name: &str, outcome: &Result<Received, String>) {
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
    started: Instant,
    send: Box<dyn FnOnce()>,
}

impl Ready {
    fn new<T: 'static>(
        what: &'static str,
        outcome: Outcome,
        started: Instant,
        reply: Sender<T>,
        answer: T,
    ) -> Ready {
        Ready {
            what,
            outcome,
            started,
            send: Box::new(move || drop(reply.send(answer))),
        }
    }
}

/// The one thread that touches the books.
fn books(mut hub: Hub, host: impl Host, queue: &Receiver<Job>, watchers: &Watchers) {
    let mut wait = Wait::new(watchers);
    let mut seen = Metrics::default();
    let mut held = Held {
        host,
        archive: Vec::new(),
        commands: Vec::new(),
    };
    let mut ready = Vec::new();
    while let Ok(first) = received(queue, &mut wait) {
        let mut next = Some(first);
        while let Some(job) = next {
            if let Job::Metrics { reply } = job {
                let _ = reply.send(seen.render(hub.sessions()));
            } else {
                let done = work(job, &mut hub, &mut held).unwrap_or_else(|e| stop(&e));
                ready.push(done);
            }
            next = (ready.len() < BATCH)
                .then(|| queue.try_recv().ok())
                .flatten();
        }
        // The log's word on the journal goes last, once for the whole flush.
        hub.gateway().vouch();
        let gateway = hub.gateway();
        held.persist(&gateway.take_archive(), &gateway.drain_commands())
            .and_then(|()| held.flush())
            .unwrap_or_else(|e| stop(&e));
        if let Some(mark) = held.mark() {
            gateway
                .settle(mark)
                .unwrap_or_else(|e| stop(&std::io::Error::other(e)));
        }
        for answer in ready.drain(..) {
            let micros = u64::try_from(answer.started.elapsed().as_micros()).unwrap_or(u64::MAX);
            seen.observe(answer.what, answer.outcome, micros);
            (answer.send)();
        }
    }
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
    let started = Instant::now();
    Ok(match job {
        Job::Metrics { .. } => unreachable!("the counters are not the hub's to answer"),
        Job::Learn {
            server,
            offered,
            reply,
        } => {
            let turn = hub.learn(&server, offered, held)?;
            Ready::new("tools/learn", Outcome::Answered, started, reply, turn)
        }
        Job::Send { from, reply } => {
            let step = hub.send(from.caller(), &from.message, held)?;
            let outcome = match &step {
                Ok(Step::Done(reply)) => Outcome::of(reply.as_ref()),
                Ok(Step::Send(_)) => Outcome::Sent,
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            Ready::new(what, outcome, started, reply, step)
        }
        Job::Told { asked, said, reply } => {
            let answer = hub.told(*asked, said, held)?;
            let outcome = match &answer {
                Ok(reply) => Outcome::of(Some(reply)),
                Err(_) => Outcome::Denied,
            };
            Ready::new(metrics::ANOTHER_SERVER, outcome, started, reply, answer)
        }
        Job::Review {
            token,
            cell,
            ask,
            reply,
        } => {
            let token = &token;
            let answer = hub.review(Caller { token, cell }, ask, held)?;
            let outcome = match &answer {
                Ok(said) if said["status"] == "refused" => Outcome::Refused,
                Ok(_) => Outcome::Answered,
                Err(_) => Outcome::Denied,
            };
            Ready::new("review", outcome, started, reply, answer)
        }
        Job::Call { from, reply } => {
            let answer = hub.handle(from.caller(), &from.message, held)?;
            let outcome = match &answer {
                Ok(reply) => Outcome::of(reply.as_ref()),
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            Ready::new(what, outcome, started, reply, answer)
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
    stream.set_nodelay(true)?;
    let mut buffer = Vec::new();
    let mut chunk = [0; 8192];
    let mut out = Vec::new();
    let mut wait = Wait::new(doors.watchers);
    // Whether the last request came with a capability. The cores are not
    // kept busy for anybody else, who could send a byte at a time for ever.
    let mut known = false;
    loop {
        match http::parse(&buffer) {
            Parsed::Partial => {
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
            Parsed::Whole(request, used) => {
                let close = request.close;
                if !room.heard(number) {
                    return Ok(());
                }
                out.clear();
                known = route(&request, doors, &mut out);
                stream.write_all(&out)?;
                room.answered(number, known);
                if close {
                    return Ok(());
                }
                buffer.drain(..used);
            }
        }
    }
}

/// Answers one request into `out`. Returns whether it came with a
/// capability that was honoured.
fn route(request: &Request<'_>, doors: Doors<'_>, out: &mut Vec<u8>) -> bool {
    let front = doors.front;
    if request.from_a_browser {
        return plain(request, out, 403, "browsers are not served here\n");
    }
    // `/mcp/2` is `/mcp` for client 2.
    let (path, cell) = match request.path.rsplit_once('/') {
        Some((door @ ("/mcp" | "/review"), number)) => match number.parse() {
            Ok(number) => (door, Some(CellId(number))),
            Err(_) => return plain(request, out, 404, "nothing here\n"),
        },
        _ => (request.path, None),
    };
    match (request.method, path) {
        ("GET", "/healthz") => plain(request, out, 200, "ok\n"),
        ("GET", "/metrics") => {
            let (reply, answer) = mpsc::channel();
            match ask_books(doors, Job::Metrics { reply }, &answer) {
                Some(text) => {
                    let kind = "text/plain; version=0.0.4";
                    http::respond(out, 200, kind, text.as_bytes(), request.close);
                    false
                }
                None => plain(request, out, 503, "busy\n"),
            }
        }
        ("GET", path) if Front::describes(path) => match &front.metadata {
            Some(text) => {
                let kind = "application/json";
                http::respond(out, 200, kind, text.as_bytes(), request.close);
                false
            }
            None => plain(request, out, 404, "nothing here\n"),
        },
        ("POST", "/mcp") => call(request, doors, cell, out),
        ("GET" | "POST", "/review") => review(request, doors, cell, out),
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
fn call(request: &Request<'_>, doors: Doors<'_>, cell: Option<CellId>, out: &mut Vec<u8>) -> bool {
    let Doors { front, lines, .. } = doors;
    let json = "application/json";
    let Some(token) = request.bearer else {
        return refuse(request, front, out, 401, "a capability is required\n");
    };
    let Ok(message) = serde_json::from_slice::<Value>(request.body) else {
        let error = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } });
        http::respond(out, 400, json, error.to_string().as_bytes(), request.close);
        return false;
    };
    let from = Asked {
        token: token.to_owned(),
        cell,
        message,
    };
    let answered = if !lines.is_empty() && hub::addressed(&from.message) {
        elsewhere(doors, from)
    } else {
        let (reply, answer) = mpsc::channel();
        ask_books(doors, Job::Call { from, reply }, &answer)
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
        None => plain(request, out, 503, "busy\n"),
    }
}

/// A call to another vendor's tool: let go by the books, put to the
/// vendor, and back through the books with the answer. `None` if the books
/// are too busy to begin.
fn elsewhere(doors: Doors<'_>, from: Asked) -> Option<Result<Option<Value>, Denied>> {
    let (reply, answer) = mpsc::channel();
    let asked = match ask_books(doors, Job::Send { from, reply }, &answer)? {
        Ok(Step::Send(asked)) => asked,
        Ok(Step::Done(reply)) => return Some(Ok(reply)),
        Err(denied) => return Some(Err(denied)),
    };
    let said = doors.lines.ask(&asked);
    let (reply, answer) = mpsc::channel();
    // The vendor has been asked. That is not dropped for a full queue: this
    // one waits its turn.
    doors.jobs.send(Job::Told { asked, said, reply }).ok()?;
    Some(answer.recv().ok()?.map(Some))
}

/// A person at the review door: what waits, or a decision on it.
fn review(
    request: &Request<'_>,
    doors: Doors<'_>,
    cell: Option<CellId>,
    out: &mut Vec<u8>,
) -> bool {
    let front = doors.front;
    let Some(token) = request.bearer else {
        return refuse(
            request,
            front,
            out,
            401,
            "a reviewer's capability is required\n",
        );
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
        token: token.to_owned(),
        cell,
        ask,
        reply,
    };
    match ask_books(doors, job, &answer) {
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
        None => plain(request, out, 503, "busy\n"),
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

/// Queues a job and waits for its answer. `None` if the queue is full.
fn ask_books<T>(doors: Doors<'_>, job: Job, answer: &Receiver<T>) -> Option<T> {
    match doors.jobs.try_send(job) {
        Ok(()) => received(answer, &mut Wait::soon(doors.watchers)).ok(),
        Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::RecvTimeoutError;

    use laicai_flow::{Grant, Issuer, Policy, Tool};
    use laicai_sim::fixture::{self, ADLER};
    use laicai_wire::Keys;

    use super::*;
    use crate::{DEMO_ISSUER, DEMO_NOTARY, DEMO_PSEUDONYMS};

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
        let nav = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "nav", "arguments": {} } });

        let (jobs, queue) = mpsc::sync_channel(QUEUE);
        let (begun, syncs) = mpsc::channel();
        let (finish, gate) = mpsc::channel();
        let disk = Slow {
            begun,
            finish: gate,
        };
        std::thread::spawn(move || books(hub, disk, &queue, &Watchers::here()));
        let ask = || {
            let (reply, answer) = mpsc::channel();
            let from = Asked {
                token: token.clone(),
                cell: None,
                message: nav.clone(),
            };
            jobs.send(Job::Call { from, reply }).unwrap();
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

        // They are answered together and go to the disk as one write.
        assert_eq!(syncs.recv().unwrap(), 3 * one);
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
