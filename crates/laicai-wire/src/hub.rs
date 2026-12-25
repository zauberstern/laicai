//! Many agents, one set of books.
//!
//! A [`Gateway`] answers one session. A hub keeps a session per agent and
//! puts the right one in front of the gateway before each request, so a
//! hundred agents share one ledger, one log and one vault, and none of
//! them shares what it has been told with another.
//!
//! There is one writer. Requests are answered one at a time, in the order
//! they arrive, which is what lets the log be a single history and the
//! simulator replay it. At forty microseconds a call that is some
//! twenty-five thousand calls a second before the question of a second
//! core comes up.

use std::collections::BTreeMap;
use std::io;

use ed25519_dalek::VerifyingKey;
use laicai_core::{CellId, Digest, Domain};
use laicai_flow::{Actor, Door, Grant, LoginError, Policy, capability};
use serde_json::{Value, json};

use crate::gateway::{Gateway, Keys, Session};
use crate::rpc::{Host, Logins, Standing};
use crate::world::World;

mod servers;

pub use servers::{Call, Servers, Step, Unanswered, addressed};

/// Sessions a hub will hold at once. Past this, a new agent is turned
/// away until an old capability expires.
pub const MAX_SESSIONS: usize = 4096;

/// Why a request was not put to the gateway at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    /// The token is not one this issuer signed, or it has expired or been
    /// revoked.
    BadToken,
    /// [`MAX_SESSIONS`] agents are already being served.
    Full,
    /// The token is good, and it is an agent's. Agents do not review.
    NotAReviewer,
    /// Whether the token is good cannot be told just now: the list of
    /// revoked ones, or the company's keys, cannot be read.
    Unsure,
    /// The company signed the token, and no rule gives its bearer anything
    /// here.
    NotEntitled,
    /// The bearer may serve several clients and did not say which.
    WhichClient,
}

/// Who a request says it is from, and for which client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller<'a> {
    /// A capability, or a token the company's login issued.
    pub token: &'a str,
    /// The client, where the request names one. A capability is for one
    /// client and need not.
    pub cell: Option<CellId>,
}

impl<'a> From<&'a str> for Caller<'a> {
    fn from(token: &'a str) -> Caller<'a> {
        Caller { token, cell: None }
    }
}

impl<'a> From<&'a String> for Caller<'a> {
    fn from(token: &'a String) -> Caller<'a> {
        Caller::from(token.as_str())
    }
}

/// What a reviewer asks of the hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review {
    /// What is waiting in my cell?
    Waiting,
    /// Post or decline one of them.
    Decide {
        /// The reservation, by the number its proposer gave it.
        reservation: u64,
        /// Post it, or let it go.
        post: bool,
        /// The reviewer's statement that they read the findings.
        reviewed: bool,
    },
    /// Let a call to another vendor's server go, or not.
    Release {
        /// The number the call waits under.
        call: u64,
        /// Let it go, once, or turn it down.
        send: bool,
        /// The reviewer's statement that they read what would be sent.
        reviewed: bool,
    },
}

/// The gateway and everyone it is serving.
#[derive(Debug)]
pub struct Hub {
    gateway: Gateway,
    issuer: VerifyingKey,
    /// Whose session the gateway holds, by the digest of their token.
    active: Option<Digest>,
    /// Everyone else's.
    parked: BTreeMap<Digest, Session>,
    /// The other vendors' servers these agents may reach.
    servers: Servers,
}

impl Hub {
    /// A hub over `world` that admits tokens signed by `issuer`.
    pub fn new(world: World, policy: Policy, keys: &Keys, issuer: VerifyingKey) -> Hub {
        // Until the first agent arrives the gateway holds a grant for
        // nothing, in no cell, that expired at the beginning of time.
        let nobody = Grant::new("", CellId(u32::MAX), &[], 0, 0);
        Hub {
            gateway: Gateway::new(world, nobody, policy, keys),
            issuer,
            active: None,
            parked: BTreeMap::new(),
            servers: Servers::default(),
        }
    }

    /// The same hub, with other vendors' servers behind it.
    #[must_use]
    pub fn with_servers(mut self, servers: Servers) -> Hub {
        self.servers = servers;
        self
    }

    /// The gateway, for what the host does around the agents: resuming
    /// the log and replaying the journal.
    pub fn gateway(&mut self) -> &mut Gateway {
        &mut self.gateway
    }

    /// How many agents hold a session.
    pub fn sessions(&self) -> usize {
        self.parked.len() + usize::from(self.active.is_some())
    }

    /// Answers one JSON-RPC message on behalf of `caller`.
    /// What the request wrote is with the host before the reply exists.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports. The reply is then lost with
    /// it, as it should be: an answer the record lacks was never given.
    pub fn handle<'a>(
        &mut self,
        caller: impl Into<Caller<'a>>,
        message: &Value,
        host: &mut impl Host,
    ) -> io::Result<Result<Option<Value>, Denied>> {
        let now = host.now();
        if let Err(denied) = self.seat(caller.into(), now, host) {
            return Ok(Err(denied));
        }
        self.gateway.advance(now);
        self.gateway.take_in(host);
        let standing = host.standing(self.gateway.grant());
        self.gateway.judge(standing);
        // A session whose grant ran out or was taken back still goes
        // through the gateway, which puts what it tried on the record.
        // What comes of it is dropped: the client is told at the door that
        // it needs another token.
        let stands = self.gateway.stands();
        let mut reply = self.gateway.handle(message);
        if message["method"] == "tools/list"
            && let Some(reply) = &mut reply
        {
            self.servers.list(self.gateway.grant(), reply);
        }
        host.persist(&self.gateway.take_archive(), &self.gateway.drain_commands())?;
        Ok(match standing {
            Standing::Unknown => Err(Denied::Unsure),
            _ if !stands => Err(Denied::BadToken),
            _ => Ok(reply),
        })
    }

    /// Answers a person, who came with a reviewer's token: what waits in their
    /// cell, or their decision on one reservation. A decision is on the
    /// record, and what it posted is with the host, before the reply.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn review<'a>(
        &mut self,
        caller: impl Into<Caller<'a>>,
        ask: Review,
        host: &mut impl Host,
    ) -> io::Result<Result<Value, Denied>> {
        let now = host.now();
        // A reviewer holds no session: there is nothing to remember
        // between two decisions, so the token is checked every time.
        let grant = match self.verify(caller.into(), Door::Review, now, host) {
            Ok(grant) => grant,
            Err(denied) => return Ok(Err(denied)),
        };
        if !grant.reviews() {
            return Ok(Err(Denied::NotAReviewer));
        }
        self.gateway.advance(now);
        self.gateway.take_in(host);
        let turned_away = match host.standing(&grant) {
            Standing::Good => None,
            Standing::Revoked => Some(("this capability was revoked", Denied::BadToken)),
            Standing::Unknown => Some((
                "whether this capability was revoked cannot be read",
                Denied::Unsure,
            )),
        };
        if let Some((reason, denied)) = turned_away {
            self.gateway.turn_away(&grant, reason);
            host.persist(&self.gateway.take_archive(), &self.gateway.drain_commands())?;
            return Ok(Err(denied));
        }
        let answer = match ask {
            Review::Waiting => {
                let mut answer = json!({ "waiting": self.gateway.show(grant.cell, &grant.agent) });
                if !self.servers.is_empty() {
                    answer["calls"] = json!(self.servers.waiting(grant.cell, now));
                }
                answer
            }
            Review::Release {
                call,
                send,
                reviewed,
            } => self.release(&grant, call, send, reviewed, now),
            Review::Decide {
                reservation,
                post,
                reviewed,
            } => {
                let person = Actor::Human {
                    id: grant.agent,
                    cells: vec![grant.cell],
                };
                match self
                    .gateway
                    .decide_in(grant.cell, reservation, &person, reviewed, post)
                {
                    Ok(()) if self.gateway.awaits_second(grant.cell, reservation) => {
                        json!({ "status": "waits_for_a_second_person" })
                    }
                    Ok(()) => json!({ "status": if post { "posted" } else { "declined" } }),
                    Err(refusal) => json!({ "status": "refused", "reason": refusal.0 }),
                }
            }
        };
        host.persist(&self.gateway.take_archive(), &self.gateway.drain_commands())?;
        Ok(Ok(answer))
    }

    /// What `caller` was granted, if their token is good at `door`.
    fn verify(
        &self,
        caller: Caller<'_>,
        door: Door,
        now: u64,
        host: &mut impl Host,
    ) -> Result<Grant, Denied> {
        if company(caller.token) {
            let known = match host.logins() {
                Logins::None => return Err(Denied::BadToken),
                Logins::Unreadable => return Err(Denied::Unsure),
                Logins::Known(known) => known,
            };
            let (trust, keys) = &*known;
            return trust
                .admit(keys, caller.token, door, caller.cell, now)
                .map_err(|e| match e {
                    LoginError::BadToken => Denied::BadToken,
                    LoginError::NotEntitled => Denied::NotEntitled,
                    LoginError::WhichClient => Denied::WhichClient,
                });
        }
        let grant =
            capability::verify(caller.token, &self.issuer, now).map_err(|_| Denied::BadToken)?;
        if caller.cell.is_some_and(|cell| cell != grant.cell) {
            return Err(Denied::NotEntitled);
        }
        Ok(grant)
    }

    /// Puts the session for `caller` in front of the gateway.
    fn seat(&mut self, caller: Caller<'_>, now: u64, host: &mut impl Host) -> Result<(), Denied> {
        // One company token may serve several clients, a session each.
        let cell = caller.cell.map_or(0, |cell| cell.0);
        // A capability reads the same in capitals, and is one session
        // however it is spelled. In a company token case has a meaning.
        // It is for one client, named in the request or not.
        let (token, cell) = if company(caller.token) {
            (caller.token.to_owned(), cell)
        } else {
            (caller.token.to_ascii_lowercase(), 0)
        };
        let key = Domain::Capability.hash_parts(&[token.as_bytes(), &cell.to_le_bytes()]);
        if !company(caller.token)
            && let Some(asked) = caller.cell
        {
            let known = if self.active == Some(key) {
                Some(self.gateway.session())
            } else {
                self.parked.get(&key)
            };
            if known.is_some_and(|session| session.grant().cell != asked) {
                return Err(Denied::NotEntitled);
            }
        }
        // A capability is checked once: the key it was checked with does
        // not change while the server runs. The company's keys and rules
        // may, so its tokens are checked every time, and a session goes on
        // only while they still come to the same grant.
        let checked = if company(caller.token) {
            Some(self.verify(caller, Door::Tools, now, host)?)
        } else {
            None
        };
        let same = |session: &Session| checked.as_ref().is_none_or(|g| g == session.grant());
        if self.active == Some(key) && same(self.gateway.session()) {
            return Ok(());
        }
        let session = if let Some(known) = self.parked.remove(&key).filter(same) {
            known
        } else {
            let grant = match checked {
                Some(grant) => grant,
                None => self.verify(caller, Door::Tools, now, host)?,
            };
            if grant.reviews() {
                // A person's token at the agents' door. It opens no tool
                // anyway; turning it away here says so sooner.
                return Err(Denied::BadToken);
            }
            if self.sessions() >= MAX_SESSIONS {
                self.parked
                    .retain(|_, session| session.grant().not_after >= now);
            }
            if self.sessions() >= MAX_SESSIONS {
                return Err(Denied::Full);
            }
            Session::new(grant)
        };
        let previous = self.gateway.switch(session);
        if let Some(previous_key) = self.active.replace(key)
            && previous_key != key
        {
            self.parked.insert(previous_key, previous);
        }
        Ok(())
    }
}

/// Whether `token` is for the company's login to vouch for. A capability
/// says what it is in its first letters.
fn company(token: &str) -> bool {
    !token.starts_with("lcap1.")
}
