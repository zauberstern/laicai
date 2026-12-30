//! JSON-RPC over stdio, as MCP frames it: one message per line.
//!
//! The gateway speaks the 2026-07-28 revision of the Model Context Protocol,
//! which dropped the `initialize` handshake: every request carries its own
//! protocol version in `_meta`, and clients probe with `server/discover`.
//! Older clients that still open with `initialize` get the 2025-11-25
//! behaviour they expect. Specification:
//! <https://modelcontextprotocol.io/specification/2026-07-28>.
//!
//! Lines are read with a hard length limit. A client that sends a 2 GiB line
//! gets an error after the first mebibyte, not an out-of-memory kill: in
//! Nygard's terms, the frame bound is the bulkhead between a misbehaving
//! client and everyone else's session.

use std::io::{self, BufRead, Read, Write};
use std::sync::Arc;

use laicai_book::{Command, Mark};
use laicai_flow::{Grant, KeySet, Tool, Trust};
use serde_json::{Value, json};

use crate::gateway::{Gateway, Taken};
use crate::reply::Reply;
use crate::tools;

/// The revision this server is written against.
pub const PROTOCOL: &str = "2026-07-28";
/// The handshake-era revision still accepted from `initialize`.
pub const LEGACY: &str = "2025-11-25";
/// Longest request line accepted.
pub const MAX_LINE: usize = 1 << 20;

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const INSTRUCTIONS: &str = "You are connected to one client's books through laicai. Every figure you receive comes with a receipt; quote figures as given, and run verify_claims on any draft with numbers before it leaves you. You can propose bookings; you cannot post them.";

fn server_info() -> Value {
    json!({ "name": "laicai", "version": env!("CARGO_PKG_VERSION") })
}

pub(crate) fn error(id: &Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut e = json!({ "code": code, "message": message });
    if let Some(d) = data {
        e["data"] = d;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": e })
}

pub(crate) fn ok(id: &Value, mut result: Value) -> Value {
    result["resultType"] = json!("complete");
    result["_meta"]["io.modelcontextprotocol/serverInfo"] = server_info();
    object([
        ("jsonrpc", "2.0".into()),
        ("id", id.clone()),
        ("result", result),
    ])
}

/// An object with these members. `json!` copies a value put into it by
/// writing it out and reading it back; this one moves it, which is a third
/// of the work of an answer.
pub(crate) fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// The answer to a request in a protocol revision this server does not
/// speak, if `params` names one.
pub(crate) fn unsupported(id: &Value, params: &Value) -> Option<Value> {
    let asked = params
        .pointer(&format!("/_meta/{}", VERSION_KEY.replace('/', "~1")))
        .and_then(Value::as_str)
        .filter(|v| *v != PROTOCOL && *v != LEGACY)?;
    let data = json!({ "supported": [PROTOCOL, LEGACY], "requested": asked });
    Some(error(
        id,
        -32022,
        "Unsupported protocol version",
        Some(data),
    ))
}

/// The answer to the three methods that are about the server and not
/// about any tool, with `instructions` for the model that connects.
pub(crate) fn greeting(id: &Value, method: &str, instructions: &str) -> Option<Value> {
    Some(match method {
        "server/discover" => ok(
            id,
            json!({
                "supportedVersions": [PROTOCOL, LEGACY],
                "capabilities": { "tools": { "listChanged": false } },
                "instructions": instructions,
                "ttlMs": 3_600_000, "cacheScope": "private",
            }),
        ),
        "initialize" => json!({ "jsonrpc": "2.0", "id": id, "result": {
            "protocolVersion": LEGACY,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": server_info(),
            "instructions": instructions,
        }}),
        "ping" => ok(id, json!({})),
        _ => return None,
    })
}

/// Reads requests a line at a time until the input ends and writes what
/// `answer` makes of each. Every line in gets at most one line out, and
/// nothing else is ever written to `output`.
pub(crate) fn serve_lines(
    mut input: impl BufRead,
    mut output: impl Write,
    mut answer: impl FnMut(&Value) -> io::Result<Option<Value>>,
) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        let reply = if line.len() > MAX_LINE && line.last() != Some(&b'\n') {
            skip_line(&mut input)?;
            Some(error(
                &Value::Null,
                -32600,
                "Request too large",
                Some(json!({ "limit": MAX_LINE })),
            ))
        } else if line.iter().all(u8::is_ascii_whitespace) {
            None
        } else {
            match serde_json::from_slice::<Value>(&line) {
                Ok(message) => answer(&message)?,
                Err(_) => Some(error(&Value::Null, -32700, "Parse error", None)),
            }
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

impl Gateway {
    /// Answers one JSON-RPC message. Notifications get no answer.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let reply = self.reply(message)?;
        Some(reply.seal(&self.unstored()).into_value())
    }

    /// [`Self::handle`], with the receipt still owed.
    pub fn reply(&mut self, message: &Value) -> Option<Reply> {
        let id = message.get("id")?.clone();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return Some(error(&id, -32600, "Invalid Request", None).into());
        };
        let none = Value::Object(serde_json::Map::new());
        let params = message.get("params").unwrap_or(&none);
        if let Some(refused) = unsupported(&id, params) {
            return Some(refused.into());
        }
        if let Some(hello) = greeting(&id, method, INSTRUCTIONS) {
            return Some(hello.into());
        }
        let mut owed = None;
        let value = match method {
            "tools/list" => {
                let listing = tools::listing(self.tools());
                ok(
                    &id,
                    json!({
                        "tools": listing,
                        "ttlMs": 3_600_000, "cacheScope": "private",
                        "_meta": { "laicai/pin": self.pin().to_hex() },
                    }),
                )
            }
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let Some(tool) = Tool::from_name(name) else {
                    return Some(error(&id, -32602, &format!("Unknown tool: {name}"), None).into());
                };
                match self.tell(tool, params.get("arguments").unwrap_or(&none)) {
                    Ok(told) => {
                        owed = Some(told.place);
                        let text = object([("type", "text".into()), ("text", told.text.into())]);
                        let structured = object([("data", told.data)]);
                        ok(
                            &id,
                            object([
                                ("content", Value::Array(vec![text])),
                                ("structuredContent", structured),
                                ("isError", false.into()),
                            ]),
                        )
                    }
                    Err(refusal) => ok(
                        &id,
                        json!({
                            "content": [{ "type": "text", "text": refusal.0 }],
                            "isError": true,
                        }),
                    ),
                }
            }
            _ => error(&id, -32601, "Method not found", None),
        };
        Some(Reply { value, owed })
    }

    /// Serves until the input ends.
    ///
    /// Before each request the host's clock is consulted, so a capability
    /// expires mid-session. Before each reply the host stores what the
    /// request added to the archive and the journal, so an agent never holds
    /// an answer the record lacks, and cannot lose the record by hanging up.
    ///
    /// # Errors
    ///
    /// Whatever the input, the output or the host's storage reports.
    pub fn serve(
        &mut self,
        input: impl BufRead,
        output: impl Write,
        host: &mut impl Host,
    ) -> io::Result<()> {
        serve_lines(input, output, |message| {
            self.advance(host.now());
            self.take_in(host);
            let standing = host.standing(self.grant());
            self.judge(standing);
            let reply = self.handle(message);
            self.vouch();
            host.persist(&self.take_archive(), &self.drain_commands())?;
            if let Some(mark) = host.mark() {
                self.settle(mark).map_err(io::Error::other)?;
            }
            Ok(reply)
        })
    }
}

/// Whether a grant that is signed and in date is still good.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Nobody has taken it back.
    #[default]
    Good,
    /// It was taken back.
    Revoked,
    /// Nobody can say: the list of what was taken back cannot be read. It
    /// opens nothing until somebody can.
    Unknown,
}

/// The deployment's identity provider, as the host knows it just now.
#[derive(Clone, Debug, Default)]
pub enum Logins {
    /// There is none; only capabilities open anything.
    #[default]
    None,
    /// There is one, and its keys cannot be read. Its tokens open nothing
    /// until they can.
    Unreadable,
    /// Whom to trust for what, and the keys that show it is them.
    Known(Arc<(Trust, KeySet)>),
}

/// What the gateway needs from the process around it.
pub trait Host {
    /// Whether `grant` still stands. Asked before every request, so that
    /// taking a grant back ends the session it is being used in.
    fn standing(&mut self, grant: &Grant) -> Standing {
        let _ = grant;
        Standing::Good
    }

    /// Wall time, in the unit capabilities expire in.
    fn now(&mut self) -> u64;

    /// Makes one request's records durable: the archive frames it produced
    /// and the commands it applied to the book.
    ///
    /// # Errors
    ///
    /// Any failure to store them; the session ends without replying.
    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> io::Result<()>;

    /// The banks' files and files of prices that have come and not been
    /// handed over yet, each with a name to speak of it by. Asked before
    /// every request; see [`Gateway::take_in`]. A host that finds looking
    /// costly may hand a file over at a later request than the next.
    fn arrived(&mut self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Hears what became of a file [`Host::arrived`] handed over.
    fn filed(&mut self, name: &str, outcome: &Result<Taken, String>) {
        let _ = (name, outcome);
    }

    /// Where the journal has got to, for a host that keeps one. Settled
    /// history leaves memory only up to here, so a host with a journal that
    /// says `None` keeps all of it there.
    fn mark(&self) -> Option<Mark>;
}

fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Ok(());
        }
        if let Some(i) = memchr::memchr(b'\n', buf) {
            input.consume(i + 1);
            return Ok(());
        }
        let len = buf.len();
        input.consume(len);
    }
}
