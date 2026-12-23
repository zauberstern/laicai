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
//! There is no shutdown procedure. Everything promised is already synced,
//! so stopping the process is the procedure.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use laicai_book::{Command, Mark};
use laicai_wire::Host;
use laicai_wire::http::{self, Parsed, Request};
use laicai_wire::hub::{Denied, Hub, Review};
use laicai_wire::metrics::{self, Metrics, Outcome};
use serde_json::{Value, json};

/// Connections served at once; the next one is refused.
const MAX_CONNECTIONS: usize = 512;
/// Requests that may wait for the books; the next one is refused.
const QUEUE: usize = 1024;
/// Answers that may share one sync. It bounds how long the first of them
/// waits for the last.
const BATCH: usize = 256;
/// How long a connection may sit silent before it is dropped.
const IDLE: Duration = Duration::from_secs(60);

/// What a connection asks of the thread that owns the books.
enum Job {
    Call {
        token: String,
        message: Value,
        reply: Sender<Result<Option<Value>, Denied>>,
    },
    Review {
        token: String,
        ask: Review,
        reply: Sender<Result<Value, Denied>>,
    },
    Metrics {
        reply: Sender<String>,
    },
}

/// Serves until the process is stopped.
pub(crate) fn run(
    listener: &TcpListener,
    hub: Hub,
    host: impl Host + Send + 'static,
) -> Result<(), String> {
    let (jobs, queue) = mpsc::sync_channel(QUEUE);
    std::thread::Builder::new()
        .name("books".into())
        .spawn(move || books(hub, host, &queue))
        .map_err(|e| format!("could not start the books thread: {e}"))?;

    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if open.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::Relaxed);
            let mut out = Vec::new();
            http::respond(&mut out, 503, "text/plain", b"too many connections\n", true);
            let _ = stream.write_all(&out);
            continue;
        }
        let (jobs, seat) = (jobs.clone(), Arc::clone(&open));
        let spawned = std::thread::Builder::new()
            .name("connection".into())
            .spawn(move || {
                // A connection that fails has failed for its client only.
                let _ = connection(stream, &jobs);
                seat.fetch_sub(1, Ordering::Relaxed);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::Relaxed);
        }
    }
    Ok(())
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

/// The one thread that touches the books.
fn books(mut hub: Hub, host: impl Host, queue: &Receiver<Job>) {
    let mut seen = Metrics::default();
    let mut held = Held {
        host,
        archive: Vec::new(),
        commands: Vec::new(),
    };
    let mut ready = Vec::new();
    while let Ok(first) = queue.recv() {
        let mut next = Some(first);
        while let Some(job) = next {
            let started = Instant::now();
            match job {
                Job::Metrics { reply } => {
                    let _ = reply.send(seen.render(hub.sessions()));
                }
                Job::Review { token, ask, reply } => {
                    let answer = hub
                        .review(&token, ask, &mut held)
                        .unwrap_or_else(|e| stop(&e));
                    let outcome = match &answer {
                        Ok(said) if said["status"] == "refused" => Outcome::Refused,
                        Ok(_) => Outcome::Answered,
                        Err(_) => Outcome::Denied,
                    };
                    ready.push(Ready {
                        what: "review",
                        outcome,
                        started,
                        send: Box::new(move || drop(reply.send(answer))),
                    });
                }
                Job::Call {
                    token,
                    message,
                    reply,
                } => {
                    let answer = hub
                        .handle(&token, &message, &mut held)
                        .unwrap_or_else(|e| stop(&e));
                    let outcome = match &answer {
                        Ok(reply) => Outcome::of(reply.as_ref()),
                        Err(_) => Outcome::Denied,
                    };
                    ready.push(Ready {
                        what: metrics::what(&message),
                        outcome,
                        started,
                        send: Box::new(move || drop(reply.send(answer))),
                    });
                }
            }
            next = (ready.len() < BATCH)
                .then(|| queue.try_recv().ok())
                .flatten();
        }
        // The log's word on the journal goes last, once for the whole flush.
        hub.gateway().vouch();
        held.archive.extend(hub.gateway().take_archive());
        held.flush().unwrap_or_else(|e| stop(&e));
        if let Some(mark) = held.host.mark() {
            hub.gateway()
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

/// The record could not be kept, so no answer may leave, now or later.
fn stop(e: &std::io::Error) -> ! {
    eprintln!("laicai: storage failed, stopping: {e}");
    std::process::exit(1);
}

/// Reads requests off one connection until it closes or misbehaves.
fn connection(mut stream: TcpStream, jobs: &SyncSender<Job>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    stream.set_nodelay(true)?;
    let mut buffer = Vec::new();
    let mut chunk = [0; 8192];
    let mut out = Vec::new();
    loop {
        match http::parse(&buffer) {
            Parsed::Partial => {
                let n = stream.read(&mut chunk)?;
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
                out.clear();
                route(&request, jobs, &mut out);
                stream.write_all(&out)?;
                if close {
                    return Ok(());
                }
                buffer.drain(..used);
            }
        }
    }
}

/// Answers one request into `out`.
fn route(request: &Request<'_>, jobs: &SyncSender<Job>, out: &mut Vec<u8>) {
    let plain = |out: &mut Vec<u8>, status, text: &str| {
        http::respond(out, status, "text/plain", text.as_bytes(), request.close);
    };
    if request.from_a_browser {
        return plain(out, 403, "browsers are not served here\n");
    }
    match (request.method, request.path) {
        ("GET", "/healthz") => plain(out, 200, "ok\n"),
        ("GET", "/metrics") => {
            let (reply, answer) = mpsc::channel();
            match ask_books(jobs, Job::Metrics { reply }, &answer) {
                Some(text) => http::respond(
                    out,
                    200,
                    "text/plain; version=0.0.4",
                    text.as_bytes(),
                    request.close,
                ),
                None => plain(out, 503, "busy\n"),
            }
        }
        ("POST", "/mcp") => {
            let Some(token) = request.bearer else {
                return plain(out, 401, "a capability is required\n");
            };
            let Ok(message) = serde_json::from_slice::<Value>(request.body) else {
                let error = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } });
                return http::respond(
                    out,
                    400,
                    "application/json",
                    error.to_string().as_bytes(),
                    request.close,
                );
            };
            let (reply, answer) = mpsc::channel();
            let job = Job::Call {
                token: token.to_owned(),
                message,
                reply,
            };
            match ask_books(jobs, job, &answer) {
                Some(Ok(Some(reply))) => {
                    http::respond(
                        out,
                        200,
                        "application/json",
                        reply.to_string().as_bytes(),
                        request.close,
                    );
                }
                Some(Ok(None)) => http::respond(out, 202, "text/plain", b"", request.close),
                Some(Err(denied)) => turn_away(out, denied, request.close),
                None => plain(out, 503, "busy\n"),
            }
        }
        ("GET" | "POST", "/review") => {
            let Some(token) = request.bearer else {
                return plain(out, 401, "a reviewer's capability is required\n");
            };
            let ask = if request.method == "GET" {
                Review::Waiting
            } else if let Some(decision) = decision(request.body) {
                decision
            } else {
                return plain(
                    out,
                    400,
                    "send {\"reservation\": <number>, \"decision\": \"approve\" or \"decline\", \"reviewed\": true or false}\n",
                );
            };
            let (reply, answer) = mpsc::channel();
            let job = Job::Review {
                token: token.to_owned(),
                ask,
                reply,
            };
            match ask_books(jobs, job, &answer) {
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
                }
                Some(Err(denied)) => turn_away(out, denied, request.close),
                None => plain(out, 503, "busy\n"),
            }
        }
        (_, "/mcp" | "/review" | "/healthz" | "/metrics") => plain(out, 405, "wrong method\n"),
        _ => plain(out, 404, "nothing here\n"),
    }
}

/// Says why the hub would not hear a request.
fn turn_away(out: &mut Vec<u8>, denied: Denied, close: bool) {
    let (status, why) = match denied {
        Denied::BadToken => (401, "that capability is not valid here\n"),
        Denied::NotAReviewer => (403, "an agent's capability decides nothing\n"),
        Denied::Full => (503, "busy\n"),
    };
    http::respond(out, status, "text/plain", why.as_bytes(), close);
}

/// Reads a reviewer's decision. Every field must be there and be what it
/// says: a decision is not the place to guess at a default.
fn decision(body: &[u8]) -> Option<Review> {
    let said: Value = serde_json::from_slice(body).ok()?;
    let fields = said.as_object()?;
    if fields.len() != 3 {
        return None;
    }
    Some(Review::Decide {
        reservation: fields.get("reservation")?.as_u64()?,
        post: match fields.get("decision")?.as_str()? {
            "approve" => true,
            "decline" => false,
            _ => return None,
        },
        reviewed: fields.get("reviewed")?.as_bool()?,
    })
}

/// Queues a job and waits for its answer. `None` if the queue is full.
fn ask_books<T>(jobs: &SyncSender<Job>, job: Job, answer: &Receiver<T>) -> Option<T> {
    match jobs.try_send(job) {
        Ok(()) => answer.recv().ok(),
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
        std::thread::spawn(move || books(hub, disk, &queue));
        let ask = || {
            let (reply, answer) = mpsc::channel();
            jobs.send(Job::Call {
                token: token.clone(),
                message: nav.clone(),
                reply,
            })
            .unwrap();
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
