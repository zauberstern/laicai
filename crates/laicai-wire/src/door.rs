//! Who is let in, before anything they sent is read.
//!
//! Checking a token takes no books, so it is not done by the thread that
//! has them, and it is done first: what a stranger sent after a bad token
//! is never read. What comes of the check is an [`Admitted`], which
//! nothing else can make, and a [`Hub`](crate::Hub) answers nobody without
//! one.
//!
//! Whether a grant was taken back is not asked here. That can change
//! between two requests, and the hub asks the host before each.

use ed25519_dalek::VerifyingKey;
use laicai_core::{CellId, Digest, Domain};
use laicai_flow::{Grant, LoginError, capability};

use crate::hub::Denied;
use crate::rpc::Logins;

pub use laicai_flow::Door;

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

impl Caller<'_> {
    /// Whether the token is for the company's login to vouch for. A
    /// capability says what it is in its first letters.
    ///
    /// The issuer's key does not change while a server runs, and who
    /// showed a capability once has shown it. The company's keys and rules
    /// may change, so its tokens are checked every time.
    pub fn by_company(&self) -> bool {
        !self.token.starts_with("lcap1.")
    }
}

/// Somebody whose token was checked, and what it grants them.
///
/// The token was signed by whoever may sign one. A capability may be out of
/// date all the same: the hub turns it away, and puts on the record what a
/// session it already knew went on to try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub(crate) session: Digest,
    pub(crate) grant: Grant,
    holder: Digest,
}

impl Admitted {
    /// Checks the token of `caller`, who came to `door`.
    ///
    /// # Errors
    ///
    /// Why the token opens nothing.
    pub fn check(
        caller: Caller<'_>,
        door: Door,
        issuer: &VerifyingKey,
        logins: &Logins,
        now: u64,
    ) -> Result<Admitted, Denied> {
        if caller.by_company() {
            let (trust, keys) = match logins {
                Logins::None => return Err(Denied::BadToken),
                Logins::Unreadable => return Err(Denied::Unsure),
                Logins::Known(known) => &**known,
            };
            let grant = trust
                .admit(keys, caller.token, door, caller.cell, now)
                .map_err(|e| match e {
                    LoginError::BadToken => Denied::BadToken,
                    LoginError::NotEntitled => Denied::NotEntitled,
                    LoginError::WhichClient => Denied::WhichClient,
                })?;
            // One company token may serve several clients, a session each.
            let cell = caller.cell.map_or(0, |cell| cell.0);
            let session = session(caller.token, cell);
            let holder = [b"login".as_slice(), grant.agent.as_bytes()];
            return Ok(Admitted {
                session,
                holder: Domain::Capability.hash_parts(&holder),
                grant,
            });
        }
        let grant = capability::signed(caller.token, issuer).map_err(|_| Denied::BadToken)?;
        if caller.cell.is_some_and(|cell| cell != grant.cell) {
            return Err(Denied::NotEntitled);
        }
        // A capability reads the same in capitals, and is one session
        // however it is spelled. In a company token case has a meaning. It
        // is for one client, named in the request or not.
        let session = session(&caller.token.to_ascii_lowercase(), 0);
        let cell = grant.cell.0.to_le_bytes();
        let holder = [b"holder".as_slice(), &cell, grant.agent.as_bytes()];
        Ok(Admitted {
            session,
            holder: Domain::Capability.hash_parts(&holder),
            grant,
        })
    }

    /// What was granted.
    pub fn grant(&self) -> &Grant {
        &self.grant
    }

    /// Who this is, whichever of their tokens they came with. The company's
    /// login gives a name to one agent only, who may serve several clients.
    /// A capability's name need not be anybody's in particular, so there it
    /// is one agent at one client.
    pub fn holder(&self) -> Digest {
        self.holder
    }
}

fn session(token: &str, cell: u32) -> Digest {
    Domain::Capability.hash_parts(&[token.as_bytes(), &cell.to_le_bytes()])
}
