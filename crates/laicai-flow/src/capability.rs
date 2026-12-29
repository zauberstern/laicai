//! Capability tokens: what one agent may do, for one cell, until when.
//!
//! An agent never holds a database credential. It holds a short-lived token
//! naming the cell it works for and the tools it may call, signed by the
//! deployment. The gateway checks the signature and the clock on every call
//! and never consults anything the agent could have edited. The shape follows
//! credential vending in Apache Polaris and, further back, the object
//! capabilities of Miller's thesis: <http://www.erights.org/talks/thesis/>.
//!
//! Wire form: `lcap1.<body hex>.<signature hex>`. Hex rather than base64 to
//! keep a dependency out and because tokens are read by humans debugging
//! logs more often than they are sent over slow links.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::collections::BTreeSet;

use laicai_core::{CellId, Digest, Domain, hex};

/// The tools a token can unlock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Tool {
    /// Net asset value of the cell.
    Nav = 0,
    /// Look-through issuer exposures.
    Exposure = 1,
    /// Recent transactions, memos sealed.
    Transactions = 2,
    /// Propose a booking for human review.
    ProposeBooking = 3,
    /// Check numbers in prose against receipted facts.
    VerifyClaims = 4,
    /// Exposure by country, sector or currency.
    Breakdown = 5,
    /// Measured returns, and what a restatement did to them.
    Performance = 6,
    /// A proposed trade against the client's investment guidelines.
    CheckTrade = 7,
    /// Exact arithmetic on figures already served.
    Calculate = 8,
    /// Have a sealed document read, without being shown it.
    ReadDocument = 9,
    /// Several tool calls as one, values passing between them unseen.
    RunPlan = 10,
    /// What is kept where: the client's worth, custodian by custodian.
    Custody = 11,
    /// A custodian's statement held against the book.
    Reconcile = 12,
    /// Holdings without a price: promised, called, returned, and worth.
    PrivateAssets = 13,
    /// The first screen of a client portal, in one call.
    Overview = 14,
}

impl Tool {
    /// Every tool, in wire order.
    pub const ALL: [Tool; 15] = [
        Tool::Nav,
        Tool::Exposure,
        Tool::Transactions,
        Tool::ProposeBooking,
        Tool::VerifyClaims,
        Tool::Breakdown,
        Tool::Performance,
        Tool::CheckTrade,
        Tool::Calculate,
        Tool::ReadDocument,
        Tool::RunPlan,
        Tool::Custody,
        Tool::Reconcile,
        Tool::PrivateAssets,
        Tool::Overview,
    ];

    /// The MCP tool name.
    pub const fn name(self) -> &'static str {
        match self {
            Tool::Nav => "nav",
            Tool::Exposure => "exposure",
            Tool::Transactions => "transactions",
            Tool::ProposeBooking => "propose_booking",
            Tool::VerifyClaims => "verify_claims",
            Tool::Breakdown => "breakdown",
            Tool::Performance => "performance",
            Tool::CheckTrade => "check_trade",
            Tool::Calculate => "calculate",
            Tool::ReadDocument => "read_document",
            Tool::RunPlan => "run_plan",
            Tool::Custody => "custody",
            Tool::Reconcile => "reconcile",
            Tool::PrivateAssets => "private_assets",
            Tool::Overview => "overview",
        }
    }

    /// The tool with this MCP name.
    pub fn from_name(name: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.name() == name)
    }

    const fn bit(self) -> u32 {
        1 << self as u8
    }
}

/// What a token says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    /// Which agent, as the operator names it.
    pub agent: String,
    /// The one cell the agent may touch.
    pub cell: CellId,
    /// Bitset of [`Tool`]s.
    pub tools: u32,
    /// Last instant (caller's clock) the token is good for.
    pub not_after: u64,
    /// Distinguishes otherwise identical grants, so one can be revoked alone.
    pub nonce: u64,
}

/// Why a token was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityError {
    /// Not a token at all.
    Malformed,
    /// Signed by someone else, or edited.
    BadSignature,
    /// Past `not_after`.
    Expired,
    /// The token does not include this tool.
    NotGranted,
}

impl core::fmt::Display for CapabilityError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            CapabilityError::Malformed => "not a capability",
            CapabilityError::BadSignature => {
                "not signed by the issuer whose key is known here, or changed since"
            }
            CapabilityError::Expired => "its time is over",
            CapabilityError::NotGranted => "it does not open this tool",
        })
    }
}

impl std::error::Error for CapabilityError {}

/// The bit that marks a reviewer's grant. No [`Tool`] has it, so no list
/// of tools can produce it.
const REVIEWS: u32 = 1 << 31;

/// The bit that lets a grant reach other vendors' servers, as far as the
/// operator's rules for those go.
const SERVERS: u32 = 1 << 30;

/// What a list of tools calls [`Grant::with_servers`].
pub const OTHER_SERVERS: &str = "servers";

impl Grant {
    /// The same grant, which also reaches other vendors' servers. A grant
    /// that does not say so opens laicai's own tools and nothing else.
    #[must_use]
    pub fn with_servers(mut self) -> Grant {
        self.tools |= SERVERS;
        self
    }

    /// Whether it reaches other vendors' servers. A reviewer's does not.
    pub fn reaches_servers(&self) -> bool {
        self.tools & SERVERS != 0 && self.tools & REVIEWS == 0
    }

    /// A grant for a person who decides what agents proposed in `cell`.
    /// It opens no tool; a grant made by [`Grant::new`] decides nothing.
    pub fn reviewer(login: impl Into<String>, cell: CellId, not_after: u64, nonce: u64) -> Grant {
        Grant {
            agent: login.into(),
            cell,
            tools: REVIEWS,
            not_after,
            nonce,
        }
    }

    /// Whether this is a reviewer's grant.
    pub fn reviews(&self) -> bool {
        self.tools == REVIEWS
    }

    /// A grant for the listed tools.
    pub fn new(
        agent: impl Into<String>,
        cell: CellId,
        tools: &[Tool],
        not_after: u64,
        nonce: u64,
    ) -> Grant {
        Grant {
            agent: agent.into(),
            cell,
            tools: tools.iter().fold(0, |acc, t| acc | t.bit()),
            not_after,
            nonce,
        }
    }

    /// Whether `tool` is included.
    pub fn allows(&self, tool: Tool) -> bool {
        self.tools & tool.bit() != 0
    }

    /// What this grant is revoked by: a digest of what it says. Two tokens
    /// for the same grant, however they are spelled, have one id.
    pub fn id(&self) -> Digest {
        Domain::Capability.hash(&self.encode())
    }

    fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(32 + self.agent.len());
        b.extend_from_slice(&self.cell.0.to_le_bytes());
        b.extend_from_slice(&self.tools.to_le_bytes());
        b.extend_from_slice(&self.not_after.to_le_bytes());
        b.extend_from_slice(&self.nonce.to_le_bytes());
        b.extend_from_slice(self.agent.as_bytes());
        b
    }

    fn decode(b: &[u8]) -> Option<Grant> {
        Some(Grant {
            cell: CellId(u32::from_le_bytes(b.get(0..4)?.try_into().ok()?)),
            tools: u32::from_le_bytes(b.get(4..8)?.try_into().ok()?),
            not_after: u64::from_le_bytes(b.get(8..16)?.try_into().ok()?),
            nonce: u64::from_le_bytes(b.get(16..24)?.try_into().ok()?),
            agent: String::from_utf8(b.get(24..)?.to_vec()).ok()?,
        })
    }
}

/// Signs grants.
pub struct Issuer {
    key: SigningKey,
}

impl core::fmt::Debug for Issuer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Issuer").finish_non_exhaustive()
    }
}

impl Issuer {
    /// An issuer from a 32-byte secret seed.
    pub fn from_seed(seed: &[u8; 32]) -> Issuer {
        Issuer {
            key: SigningKey::from_bytes(seed),
        }
    }

    /// The key the gateway verifies tokens with.
    pub fn public(&self) -> VerifyingKey {
        self.key.verifying_key()
    }

    /// Signs a grant into its wire form.
    pub fn issue(&self, grant: &Grant) -> String {
        let body = grant.encode();
        let sig = self.key.sign(&grant.id().0);
        format!(
            "lcap1.{}.{}",
            hex::encode(&body),
            hex::encode(&sig.to_bytes())
        )
    }
}

/// Checks a token and returns its grant.
pub fn verify(token: &str, issuer: &VerifyingKey, now: u64) -> Result<Grant, CapabilityError> {
    let grant = signed(token, issuer)?;
    if now > grant.not_after {
        return Err(CapabilityError::Expired);
    }
    Ok(grant)
}

/// The grant in a token this issuer signed, in date or not. For whoever has
/// a use for knowing who came with an expired one; everybody else wants
/// [`verify`].
pub fn signed(token: &str, issuer: &VerifyingKey) -> Result<Grant, CapabilityError> {
    let mut parts = token
        .strip_prefix("lcap1.")
        .ok_or(CapabilityError::Malformed)?
        .split('.');
    let (Some(body), Some(sig), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(CapabilityError::Malformed);
    };
    let body = hex::decode(body).ok_or(CapabilityError::Malformed)?;
    let sig: [u8; 64] = hex::decode(sig)
        .and_then(|s| s.try_into().ok())
        .ok_or(CapabilityError::Malformed)?;
    issuer
        .verify_strict(
            &Domain::Capability.hash(&body).0,
            &Signature::from_bytes(&sig),
        )
        .map_err(|_| CapabilityError::BadSignature)?;
    Grant::decode(&body).ok_or(CapabilityError::Malformed)
}

/// The id of the grant in `token`, whoever signed it. For naming a token to
/// revoke; it says nothing of whether the token is good.
pub fn id_of(token: &str) -> Option<Digest> {
    let (body, _) = token.trim().strip_prefix("lcap1.")?.split_once('.')?;
    Some(Grant::decode(&hex::decode(body)?)?.id())
}

/// Grants taken back before they expired.
///
/// The list is text, one entry a line: `token <id>` for one grant,
/// `holder <name>` for every grant made out to an agent or a person, past
/// and future, until the line is removed. `#` begins a comment line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Revoked {
    tokens: BTreeSet<Digest>,
    holders: BTreeSet<String>,
}

impl Revoked {
    /// Reads a list.
    ///
    /// # Errors
    ///
    /// Names the first line that is not an entry. The rest is not used
    /// either: the line that cannot be read may be the one that mattered.
    pub fn parse(text: &str) -> Result<Revoked, String> {
        let mut revoked = Revoked::default();
        for (number, line) in (1..).zip(text.lines()) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let read = match line.split_once(char::is_whitespace) {
                Some(("token", id)) => Digest::from_hex(id.trim()).map(|id| {
                    revoked.tokens.insert(id);
                }),
                Some(("holder", name)) => {
                    revoked.holders.insert(name.trim().to_owned());
                    Some(())
                }
                _ => None,
            };
            if read.is_none() {
                return Err(format!(
                    "line {number} is neither `token <64 hex digits>` nor `holder <name>`"
                ));
            }
        }
        Ok(revoked)
    }

    /// Whether `grant` has been taken back.
    pub fn covers(&self, grant: &Grant) -> bool {
        self.holders.contains(grant.agent.trim())
            || !self.tokens.is_empty() && self.tokens.contains(&grant.id())
    }
}
