//! Other vendors' servers behind the same door, under names such as
//! `prices__quote`. An operator's file says which servers there are, for
//! which clients and agents, and whether each approved tool may be called at
//! once or only after a person has seen the call. A tool the file does not
//! name does not exist.
//!
//! A vendor may take a minute, and everybody waits for the one writer. So a
//! call is two visits to the hub with the waiting in between left to the
//! connection: [`Hub::send`] decides and logs what is about to be sent,
//! [`Hub::told`] reads and logs what came back.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use laicai_core::{CellId, Digest, canon};
use laicai_flow::Grant;
use serde_json::{Map, Value, json};

use super::{Caller, Denied, Hub};
use crate::door::Admitted;
use crate::proxy::{self, Said, refusal, withheld};
use crate::reply::{Reply, Shown};
use crate::rpc::{self, Host, Standing};

/// What stands between a server's name and its tool's. A server's name has
/// no underscore, so the first one ends it.
const BETWEEN: &str = "__";
/// Calls one agent may have waiting for a person.
const MAX_HELD: usize = 16;
/// How long a held call waits, and a released one may be used, in the unit
/// of the host's clock: a day.
const LAPSE: u64 = 24 * 60 * 60;
/// How long a client may keep a listing that has other people's tools in
/// it, in milliseconds.
const LISTING_TTL: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Allow,
    Review,
}

#[derive(Debug)]
enum Who<T> {
    Any,
    Only(BTreeSet<T>),
}

impl<T: Ord> Who<T> {
    fn has(&self, one: &T) -> bool {
        match self {
            Who::Any => true,
            Who::Only(some) => some.contains(one),
        }
    }
}

#[derive(Debug)]
struct Server {
    clients: Who<CellId>,
    agents: Who<String>,
    tools: BTreeMap<String, (Digest, Rule)>,
    /// How many bytes go there in a day for one client before a person has
    /// to see the next call.
    bytes_a_day: Option<u64>,
    /// The approved definitions it offered when last asked.
    offers: Vec<Value>,
    /// Counts the changes of `offers`. A call let go under one count is
    /// not sent under the next.
    turn: u64,
    /// What its changed definitions looked like when last logged.
    strayed: BTreeMap<String, Digest>,
}

impl Server {
    fn serves(&self, grant: &Grant) -> bool {
        grant.reaches_servers() && self.clients.has(&grant.cell) && self.agents.has(&grant.agent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Waiting,
    Released,
    Declined,
}

/// A call that needs a person.
#[derive(Debug)]
struct Held {
    agent: String,
    tool: String,
    question: String,
    arguments: Value,
    /// Whether it waits only because so much was sent already.
    over: bool,
    since: u64,
    fate: Fate,
}

/// The servers, their rules, and the calls waiting for a person.
#[derive(Debug, Default)]
pub struct Servers {
    known: BTreeMap<String, Server>,
    /// By client and by the place in the log where the call was held: a
    /// number that never comes back, not even after a restart.
    held: BTreeMap<(CellId, u64), Held>,
}

/// A call that may go out.
#[derive(Debug)]
pub struct Call {
    id: Value,
    grant: Grant,
    name: String,
    server: String,
    tool: String,
    arguments: Value,
    question: String,
    number: u64,
    turn: u64,
    /// The release it uses up, if it needed one, and its number.
    released: Option<(u64, Held)>,
}

/// Why a call has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// It was never sent. A person's leave for it still stands.
    NotSent(String),
    /// It was sent, and nobody knows what came of it.
    Silent(String),
}

impl Call {
    /// What [`Hub::learn`] returned when the server's tools were last
    /// checked. If it has returned something else since, do not send this.
    pub fn turn(&self) -> u64 {
        self.turn
    }

    /// The server to put it to.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The `params` of the `tools/call` to send there.
    pub fn params(&self) -> Value {
        json!({ "name": self.tool, "arguments": self.arguments })
    }
}

/// What comes of a request to call another server's tool.
#[derive(Debug)]
pub enum Step {
    /// It ends here, with this reply. A notification gets none.
    Done(Option<Value>),
    /// Put it to the server and bring back what it says.
    Send(Box<Call>),
}

/// Whether `message` calls a tool on another server, by its name.
pub fn addressed(message: &Value) -> bool {
    message["method"] == "tools/call"
        && message["params"]["name"]
            .as_str()
            .is_some_and(|name| name.contains(BETWEEN))
}

impl Servers {
    /// Reads the operator's file. Returns the servers and the command that
    /// starts each.
    ///
    /// # Errors
    ///
    /// Names the first thing in the file that is missing, unknown or not
    /// what it should be.
    pub fn parse(text: &str) -> Result<(Servers, BTreeMap<String, Vec<String>>), String> {
        let file: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let file = object(&file, "the file", &["servers"])?;
        let listed = file.get("servers").unwrap_or(&Value::Null);
        let listed = listed.as_object().ok_or("servers: expected an object")?;
        let (mut servers, mut commands) = (Servers::default(), BTreeMap::new());
        for (name, server) in listed {
            let at = format!("servers.{name}");
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if name.is_empty() || name.len() > 32 || !name.chars().all(plain) {
                return Err(format!(
                    "{at}: a server's name is up to 32 of a-z, 0-9 and `-`"
                ));
            }
            let keys = ["command", "clients", "agents", "tools", "bytes_a_day"];
            let server = object(server, &at, &keys)?;
            let command = list(server, "command", &at, |v| v.as_str().map(str::to_owned))?;
            if command.is_empty() {
                return Err(format!("{at}.command: expected the program to run"));
            }
            commands.insert(name.clone(), command);
            let mut tools = BTreeMap::new();
            let offered = server.get("tools").and_then(Value::as_object);
            for (tool, says) in offered.ok_or(format!("{at}.tools: expected an object"))? {
                let at = format!("{at}.tools.{tool}");
                let says = object(says, &at, &["pin", "rule"])?;
                let pin = says.get("pin").and_then(Value::as_str);
                let pin = pin
                    .and_then(Digest::from_hex)
                    .ok_or(format!("{at}.pin: expected 64 hex digits"))?;
                let rule = match says.get("rule").and_then(Value::as_str) {
                    Some("allow") => Rule::Allow,
                    Some("review") => Rule::Review,
                    _ => return Err(format!("{at}.rule: expected \"allow\" or \"review\"")),
                };
                tools.insert(tool.clone(), (pin, rule));
            }
            let bytes_a_day = match server.get("bytes_a_day") {
                None => None,
                Some(some) => Some(some.as_u64().ok_or(format!(
                    "{at}.bytes_a_day: expected a whole number, not negative"
                ))?),
            };
            let server = Server {
                clients: who(server, "clients", &at, |v| {
                    Some(CellId(u32::try_from(v.as_u64()?).ok()?))
                })?,
                agents: who(server, "agents", &at, |v| v.as_str().map(str::to_owned))?,
                tools,
                bytes_a_day,
                offers: Vec::new(),
                turn: 0,
                strayed: BTreeMap::new(),
            };
            servers.known.insert(name.clone(), server);
        }
        Ok((servers, commands))
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// Adds to a tool listing what `grant` opens here.
    pub(super) fn list(&self, grant: &Grant, reply: &mut Value) {
        if self.is_empty() {
            return;
        }
        let Some(tools) = reply["result"]["tools"].as_array_mut() else {
            return;
        };
        for (name, server) in self.known.iter().filter(|(_, s)| s.serves(grant)) {
            for offer in &server.offers {
                let mut offer = offer.clone();
                let tool = offer["name"].as_str().unwrap_or_default();
                offer["name"] = json!(format!("{name}{BETWEEN}{tool}"));
                tools.push(offer);
            }
        }
        reply["result"]["ttlMs"] = json!(LISTING_TTL);
    }

    /// The calls of `cell` that wait for a person.
    pub(super) fn waiting(&mut self, cell: CellId, now: u64) -> Vec<Value> {
        self.lapse(now);
        self.held
            .range((cell, 0)..=(cell, u64::MAX))
            .filter(|(_, held)| held.fate == Fate::Waiting)
            .map(|((_, number), held)| {
                let mut shown = json!({
                    "call": number, "asked_by": held.agent, "tool": held.tool,
                    "arguments": held.arguments, "since": held.since,
                    "lapses": held.since.saturating_add(LAPSE),
                });
                if held.over {
                    shown["over_bytes_a_day"] = json!(true);
                }
                shown
            })
            .collect()
    }

    /// Whether this very call was put in front of a person, whatever they
    /// said.
    fn holds(&mut self, grant: &Grant, name: &str, question: &str, now: u64) -> bool {
        self.lapse(now);
        self.held
            .range((grant.cell, 0)..=(grant.cell, u64::MAX))
            .any(|(_, h)| h.agent == grant.agent && h.tool == name && h.question == question)
    }

    fn lapse(&mut self, now: u64) {
        self.held
            .retain(|_, held| now <= held.since.saturating_add(LAPSE));
    }

    /// The server and tool that `name` means to the bearer of `grant`, if
    /// it means anything.
    fn find(&self, grant: &Grant, name: &str) -> Option<(String, String, Rule, u64)> {
        let (server, tool) = name.split_once(BETWEEN)?;
        let known = self.known.get(server).filter(|s| s.serves(grant))?;
        let (_, rule) = known.tools.get(tool)?;
        let offered = known.offers.iter().any(|offer| offer["name"] == tool);
        offered.then(|| (server.to_owned(), tool.to_owned(), *rule, known.turn))
    }
}

impl Hub {
    /// Takes note of the tools `server` offers now; none, if it cannot be
    /// asked, or before this is first called for it. Returns a number that
    /// stays the same for as long as the tools do; see [`Call::turn`].
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn learn(
        &mut self,
        server: &str,
        offered: Vec<Value>,
        host: &mut impl Host,
    ) -> io::Result<u64> {
        let Some(known) = self.servers.known.get_mut(server) else {
            return Ok(0);
        };
        self.gateway.advance(host.now());
        let pins = &known.tools;
        let (offers, changed) = proxy::approved(offered, |name| pins.get(name).map(|(pin, _)| pin));
        if known.offers != offers {
            known.offers = offers;
            known.turn += 1;
        }
        let turn = known.turn;
        for (tool, pin) in &changed {
            // It is asked every minute, and once is enough to say it.
            if known.strayed.get(tool) != Some(pin) {
                let name = format!("{server}{BETWEEN}{tool}");
                self.gateway.note_changed(&name, &pin.to_hex());
            }
        }
        known.strayed = changed.into_iter().collect();
        host.store(&mut self.gateway)?;
        Ok(turn)
    }

    /// Decides on a call to another server's tool, one that [`addressed`]
    /// recognises. What is about to be sent is on the record before the call
    /// is handed out.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn send<'a>(
        &mut self,
        caller: impl Into<Caller<'a>>,
        message: &Value,
        host: &mut impl Host,
    ) -> io::Result<Result<Step, Denied>> {
        match self.admit(caller) {
            Ok(who) => self.let_go(&who, message, host),
            Err(denied) => Ok(Err(denied)),
        }
    }

    /// [`Hub::send`] for somebody whose token was checked at the door.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn let_go(
        &mut self,
        who: &Admitted,
        message: &Value,
        host: &mut impl Host,
    ) -> io::Result<Result<Step, Denied>> {
        let now = host.now();
        if let Err(denied) = self.seat(who, now) {
            return Ok(Err(denied));
        }
        self.gateway.advance(now);
        let standing = host.standing(self.gateway.grant());
        self.gateway.judge(standing);
        let Some(id) = message.get("id").cloned() else {
            return Ok(Ok(Step::Done(None)));
        };
        let params = &message["params"];
        if let Some(refused) = rpc::unsupported(&id, params) {
            return Ok(Ok(Step::Done(Some(refused))));
        }
        let name = params["name"].as_str().unwrap_or_default();
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let step = if self.gateway.stands() {
            Ok(match self.weigh(name, arguments, now) {
                Ok(call) => Step::Send(Box::new(Call { id, ..call })),
                Err(why) => Step::Done(Some(refusal(&id, &why))),
            })
        } else {
            let grant = self.gateway.grant().clone();
            let question = canon::foreign(&arguments);
            let question = if self.gateway.scrubber().clean(&question) {
                &question
            } else {
                ""
            };
            self.gateway.refuse_outside(
                &grant,
                name,
                question,
                None,
                "this capability no longer stands",
            );
            Err(ended(standing))
        };
        host.store(&mut self.gateway)?;
        Ok(step)
    }

    /// The call, if it may go now, or what to tell the agent instead.
    fn weigh(&mut self, name: &str, arguments: Value, now: u64) -> Result<Call, String> {
        let grant = self.gateway.grant().clone();
        let question = canon::foreign(&arguments);
        if !self.gateway.scrubber().clean(&question) {
            // It would be on the log if the question were.
            let why = "the arguments hold something marked sensitive, which does not leave";
            self.gateway.refuse_outside(&grant, name, "", None, why);
            return Err(why.into());
        }
        let Some((server, tool, rule, turn)) = self.servers.find(&grant, name) else {
            // Whether it exists for somebody else is not this agent's
            // business.
            let why = "there is no such tool here";
            self.gateway
                .refuse_outside(&grant, name, &question, None, why);
            return Err(why.into());
        };
        let mut more = json!({});
        let mut released = None;
        // The name of the tool says something as well, and no call is free.
        let bytes = (name.len() + question.len()) as u64;
        let budget = self.servers.known.get(&server).and_then(|s| s.bytes_a_day);
        let over = budget.is_some_and(|budget| {
            let sent = self.gateway.sent_outside(grant.cell, &server, now);
            sent.saturating_add(bytes) > budget
        });
        if rule == Rule::Review || over || self.servers.holds(&grant, name, &question, now) {
            let over = over && rule == Rule::Allow;
            let asked = (name, question.as_str(), &arguments);
            let (number, held) = self.released(&grant, asked, over, now)?;
            more["released"] = json!(number);
            released = Some((number, held));
        } else if budget.is_some() {
            self.gateway.count_outside(grant.cell, &server, now, bytes);
        }
        let began = released.as_ref().map(|(number, _)| *number);
        let number = self
            .gateway
            .note_outside("sent", &grant, name, &question, began, more);
        Ok(Call {
            id: Value::Null,
            grant,
            name: name.to_owned(),
            server,
            tool,
            arguments,
            question,
            number,
            turn,
            released,
        })
    }

    /// The leave a person gave for exactly this call, with its number. It is
    /// used up by asking. Without one, the call is put in front of a
    /// person, and the agent is told so.
    fn released(
        &mut self,
        grant: &Grant,
        (name, question, arguments): (&str, &str, &Value),
        over: bool,
        now: u64,
    ) -> Result<(u64, Held), String> {
        self.servers.lapse(now);
        let mut mine = 0;
        let mut same = None;
        let place = |number| (grant.cell, number);
        for ((_, number), held) in self
            .servers
            .held
            .range((grant.cell, 0)..=(grant.cell, u64::MAX))
            .filter(|(_, held)| held.agent == grant.agent)
        {
            mine += 1;
            if held.tool == name && held.question == question {
                same = Some((*number, held.fate));
            }
        }
        match same {
            Some((number, Fate::Waiting)) => {
                let why = format!(
                    "call {number} is still waiting for a person; repeat it unchanged once they have decided"
                );
                self.gateway
                    .refuse_outside(grant, name, question, Some(number), &why);
                Err(why)
            }
            Some((number, Fate::Released)) => self
                .servers
                .held
                .remove(&place(number))
                .map(|held| (number, held))
                .ok_or_else(|| "that call is no longer held".into()),
            Some((number, Fate::Declined)) => {
                self.servers.held.remove(&place(number));
                let why = format!("a person declined call {number}");
                self.gateway
                    .refuse_outside(grant, name, question, Some(number), &why);
                Err(why)
            }
            None if mine >= MAX_HELD => {
                let why = format!("{MAX_HELD} of your calls are waiting for a person already");
                self.gateway
                    .refuse_outside(grant, name, question, None, &why);
                Err(why)
            }
            None => {
                let more = if over {
                    json!({ "over_bytes_a_day": true })
                } else {
                    json!({})
                };
                let number = self
                    .gateway
                    .note_outside("held", grant, name, question, None, more);
                let held = Held {
                    agent: grant.agent.clone(),
                    tool: name.to_owned(),
                    question: question.to_owned(),
                    arguments: arguments.clone(),
                    over,
                    since: now,
                    fate: Fate::Waiting,
                };
                self.servers.held.insert(place(number), held);
                Err(format!(
                    "nothing was sent: a person has to see this first. It waits as call {number}; repeat it unchanged once they have decided"
                ))
            }
        }
    }

    /// A person's decision on a held call of their client.
    pub(super) fn release(
        &mut self,
        by: &Grant,
        call: u64,
        send: bool,
        reviewed: bool,
        now: u64,
    ) -> Value {
        self.servers.lapse(now);
        let held = self.servers.held.get_mut(&(by.cell, call));
        let Some(held) = held.filter(|held| held.fate == Fate::Waiting) else {
            return json!({ "status": "refused", "reason": format!("no call {call} is waiting") });
        };
        let (decision, answer) = if send && !reviewed {
            let why = "a call is let go by somebody who has read it";
            ("denied", json!({ "status": "refused", "reason": why }))
        } else if send {
            held.fate = Fate::Released;
            // The day in which to use it begins now.
            held.since = now;
            ("released", json!({ "status": "released" }))
        } else {
            held.fate = Fate::Declined;
            ("declined", json!({ "status": "declined" }))
        };
        let (tool, question) = (held.tool.clone(), held.question.clone());
        let more =
            json!({ "call": call, "reviewed": reviewed, "decision": decision, "by": by.agent });
        self.gateway
            .note_outside("decision", by, &tool, &question, Some(call), more);
        answer
    }

    /// Reads what a server said to `call`, or why it said nothing, and
    /// returns the reply for the agent, once it is on the record.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn told(
        &mut self,
        call: Call,
        said: Result<Value, Unanswered>,
        host: &mut impl Host,
    ) -> io::Result<Result<Value, Denied>> {
        let reply = self.heard(call, said, host);
        let receipts = self.gateway.receipts(|gateway| host.store(gateway))?;
        Ok(reply.map(|reply| reply.seal(&receipts).into_value()))
    }

    /// [`Hub::told`] for a host that has more to answer before it stores any
    /// of it, as [`Hub::reply`] is to [`Hub::answer`].
    ///
    /// # Errors
    ///
    /// Why the agent is told nothing. That is on the record, and is to be
    /// stored like the rest.
    pub fn heard(
        &mut self,
        call: Call,
        said: Result<Value, Unanswered>,
        host: &mut impl Host,
    ) -> Result<Reply, Denied> {
        self.gateway.advance(host.now());
        let Call {
            id,
            grant,
            name,
            question,
            number,
            released,
            ..
        } = call;
        let standing = host.standing(&grant);
        let gone = standing != Standing::Good || host.now() > grant.not_after;
        let said = match said {
            Ok(_) if gone => Err(Unanswered::Silent(
                "the capability ended before the answer came".to_owned(),
            )),
            Ok(reply) => Ok(proxy::read(&reply, self.gateway.scrubber())),
            Err(why) => Err(why),
        };
        let began = released.as_ref().map_or(number, |(held, _)| *held);
        let mut unanswered = |event: &str, why: &str| {
            let more = json!({ "call": number, "reason": why });
            self.gateway
                .note_outside(event, &grant, &name, &question, Some(began), more);
        };
        let mut owed = None;
        let value = match said {
            Err(Unanswered::NotSent(why)) => {
                unanswered("not sent", &why);
                if let Some((number, held)) = released {
                    self.servers.held.insert((grant.cell, number), held);
                }
                refusal(&id, &format!("nothing was sent: {why}. Try it again"))
            }
            Err(Unanswered::Silent(why)) => {
                unanswered("failed", &why);
                refusal(
                    &id,
                    &format!(
                        "no answer came ({why}). What was asked may have been done all the same"
                    ),
                )
            }
            Ok(Said::Nothing) => {
                unanswered("failed", "neither a result nor an error came back");
                refusal(&id, "the server answered with nothing that can be read")
            }
            Ok(Said::Sensitive) => {
                unanswered("scrubbed", "the answer held something marked sensitive");
                withheld(&id)
            }
            Ok(Said::Error(error, payload)) => {
                self.gateway
                    .seal_outside(&grant, &name, &question, (began, number), &payload);
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
            Ok(Said::Answer(result, payload)) => {
                owed = Some(self.gateway.seal_outside(
                    &grant,
                    &name,
                    &question,
                    (began, number),
                    &payload,
                ));
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
        };
        if gone {
            return Err(ended(standing));
        }
        Ok(Reply {
            value,
            owed: owed.map(|place| (place, Shown::Meta)),
        })
    }
}

fn ended(standing: Standing) -> Denied {
    match standing {
        Standing::Unknown => Denied::Unsure,
        Standing::Good | Standing::Revoked => Denied::BadToken,
    }
}

fn object<'a>(
    value: &'a Value,
    at: &str,
    known: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object"))?;
    match object.keys().find(|k| !known.contains(&k.as_str())) {
        Some(stray) => Err(format!("{at}.{stray}: not a key this file has")),
        None => Ok(object),
    }
}

fn list<T>(
    object: &Map<String, Value>,
    key: &str,
    at: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<Vec<T>, String> {
    object
        .get(key)
        .and_then(Value::as_array)
        .and_then(|items| items.iter().map(read).collect())
        .ok_or_else(|| format!("{at}.{key}: not the list it should be"))
}

/// Who may: a list, or `"any"`. Leaving it out is an error, so that nobody
/// is let in by an oversight.
fn who<T: Ord>(
    object: &Map<String, Value>,
    key: &str,
    at: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<Who<T>, String> {
    if object.get(key).and_then(Value::as_str) == Some("any") {
        return Ok(Who::Any);
    }
    list(object, key, at, read)
        .map(|some| Who::Only(some.into_iter().collect()))
        .map_err(|e| format!("{e}, nor \"any\""))
}
