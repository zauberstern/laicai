//! From a request to an answer.

use std::sync::{Arc, atomic::Ordering};
use std::time::Instant;

use laicai_core::{CellId, Digest};
use laicai_wire::door::{Admitted, Caller, Door as Side};
use laicai_wire::http::{self, Request};
use laicai_wire::hub::{self, Denied, Review, Step};
use laicai_wire::reply::Sealed;
use laicai_wire::wait::Wait;
use serde_json::{Value, json};

use super::room::Room;
use super::{Asked, Doors, Job, LARGE, PATIENCE, message, received};
use crate::queue::{Crowd, Place};
use crate::sso::{Door, Front};
use crate::threads::sync::mpsc::{self, Receiver};

/// The capability a connection last showed. A client shows the same one
/// with every request, and its signature is checked once.
pub(super) struct Shown<'a> {
    pub(super) room: &'a Room,
    pub(super) number: u64,
    pub(super) token: String,
    pub(super) who: Option<Arc<Admitted>>,
    /// Whose the last good token was.
    pub(super) holder: Option<Digest>,
}

impl Shown<'_> {
    /// Whose `token` it is.
    pub(super) fn admit(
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
    pub(super) fn place<'a>(
        &self,
        crowd: &'a Crowd,
        holder: Digest,
        body: &[u8],
    ) -> Option<Place<'a>> {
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
    pub(super) fn space<'a>(&self, space: &'a Crowd, bytes: usize) -> Option<Place<'a>> {
        space.join(self.holder?, bytes)
    }

    /// Whether whoever sent the head of `request` may go on to the body: it
    /// goes somewhere bodies go, and with a good token.
    pub(super) fn may_send_a_body(&mut self, request: &Request<'_>, door: &Door) -> bool {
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
pub(super) fn place(path: &str) -> Option<(&str, Option<CellId>)> {
    match path.rsplit_once('/') {
        Some((door @ ("/mcp" | "/review"), number)) => {
            Some((door, Some(CellId(number.parse().ok()?))))
        }
        _ => Some((path, None)),
    }
}

/// Answers one request into `out`. Returns whether it came with a capability
/// that was honoured.
pub(super) fn route(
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
pub(super) fn plain(request: &Request<'_>, out: &mut Vec<u8>, status: u16, text: &str) -> bool {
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
    Some(answer.recv().ok()?.map(|said| Some(said.into_value())))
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
