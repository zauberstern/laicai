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
use laicai_core::{CellId, Digest};
use laicai_flow::{Actor, Grant, Policy};
use serde_json::{Value, json};

use crate::door::{Admitted, Door};
use crate::gateway::{Gateway, Keys, Session};
use crate::reply::Reply;
use crate::rpc::{Host, Logins, Standing};
use crate::world::World;

mod servers;

pub use crate::door::Caller;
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

    /// [`Hub::answer`] for whoever comes with `caller`'s token.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn handle<'a>(
        &mut self,
        caller: impl Into<Caller<'a>>,
        message: &Value,
        host: &mut impl Host,
    ) -> io::Result<Result<Option<Value>, Denied>> {
        match self.admit(caller) {
            Ok(who) => self.answer(&who, message, host),
            Err(denied) => Ok(Err(denied)),
        }
    }

    /// Answers one JSON-RPC message on behalf of `who`.
    /// What the request wrote is with the host before the reply exists.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports. The reply is then lost with
    /// it, as it should be: an answer the record lacks was never given.
    pub fn answer(
        &mut self,
        who: &Admitted,
        message: &Value,
        host: &mut impl Host,
    ) -> io::Result<Result<Option<Value>, Denied>> {
        let reply = self.reply(who, message, host);
        let receipts = self.gateway.receipts();
        host.persist(&self.gateway.take_archive(), &self.gateway.drain_commands())?;
        Ok(reply.map(|reply| Some(reply?.seal(&receipts).into_value())))
    }

    /// [`Hub::answer`] for a host that has more to answer before it stores
    /// any of it. The reply is worth nothing without its receipt: whoever
    /// calls this then takes the [`Gateway::receipts`], stores what the
    /// gateway wrote, and only then lets the reply go.
    ///
    /// # Errors
    ///
    /// Why nobody is told anything. That may be on the record, and is to be
    /// stored like the rest.
    pub fn reply(
        &mut self,
        who: &Admitted,
        message: &Value,
        host: &mut impl Host,
    ) -> Result<Option<Reply>, Denied> {
        let now = host.now();
        self.seat(who, now)?;
        self.gateway.advance(now);
        self.gateway.take_in(host);
        let standing = host.standing(self.gateway.grant());
        self.gateway.judge(standing);
        // A session whose grant ran out or was taken back still goes
        // through the gateway, which puts what it tried on the record.
        // What comes of it is dropped: the client is told at the door that
        // it needs another token.
        let stands = self.gateway.stands();
        let mut reply = self.gateway.reply(message);
        if message["method"] == "tools/list"
            && let Some(reply) = &mut reply
        {
            self.servers.list(self.gateway.grant(), &mut reply.value);
        }
        match standing {
            Standing::Unknown => Err(Denied::Unsure),
            _ if !stands => Err(Denied::BadToken),
            _ => Ok(reply),
        }
    }

    /// [`Hub::decide`] for whoever comes with `caller`'s token.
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
        match self.admit(caller) {
            Ok(who) => self.decide(&who, ask, host),
            Err(denied) => Ok(Err(denied)),
        }
    }

    /// Answers a person, who came with a reviewer's token: what waits in their
    /// cell, or their decision on one reservation. A decision is on the
    /// record, and what it posted is with the host, before the reply.
    ///
    /// # Errors
    ///
    /// Whatever the host's storage reports.
    pub fn decide(
        &mut self,
        who: &Admitted,
        ask: Review,
        host: &mut impl Host,
    ) -> io::Result<Result<Value, Denied>> {
        let now = host.now();
        // A reviewer holds no session: there is nothing to remember
        // between two decisions.
        let grant = who.grant.clone();
        if now > grant.not_after {
            return Ok(Err(Denied::BadToken));
        }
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

    /// Puts the session of `who` in front of the gateway.
    fn seat(&mut self, who: &Admitted, now: u64) -> Result<(), Denied> {
        // The company may have changed what a token comes to. A session goes
        // on only while it comes to the same grant.
        let same = |session: &Session| *session.grant() == who.grant;
        if self.active == Some(who.session) && same(self.gateway.session()) {
            return Ok(());
        }
        let session = if let Some(known) = self.parked.remove(&who.session).filter(same) {
            known
        } else {
            if who.grant.reviews() || now > who.grant.not_after {
                // A person's token at the agents' door opens no tool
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
            Session::new(who.grant.clone())
        };
        let previous = self.gateway.switch(session);
        if let Some(previous_key) = self.active.replace(who.session)
            && previous_key != who.session
        {
            self.parked.insert(previous_key, previous);
        }
        Ok(())
    }

    /// Checks a token as a server without a company's login does at its
    /// door. For whoever has a hub and no door in front of it.
    ///
    /// # Errors
    ///
    /// Why the token opens nothing.
    pub fn admit<'a>(&self, caller: impl Into<Caller<'a>>) -> Result<Admitted, Denied> {
        // Neither the door nor the time has a part in checking a capability.
        Admitted::check(caller.into(), Door::Tools, &self.issuer, &Logins::None, 0)
    }
}
