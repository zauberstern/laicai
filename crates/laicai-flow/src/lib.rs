//! # laicai-flow
//!
//! The gateway's sense of propriety. Four small parts, each answering one
//! question an agent's request raises:
//!
//! - [`label`]: may this value be read here, and may it steer anything?
//! - [`vault`]: how does untrusted text travel without being read by the model?
//! - [`capability`]: is this agent who it says, for the cell it names, today?
//! - [`policy`]: given all that, do the house rules allow it?
//!
//! The answers compose in that order, and every one of them can only say no
//! more often, never less.

pub mod capability;
pub mod company;
pub mod label;
pub mod policy;
pub mod vault;

pub use capability::{CapabilityError, Grant, Issuer, Revoked, Tool};
pub use company::{Door, KeySet, LoginError, Trust};
pub use label::{Confidentiality, Integrity, Label, Labeled};
pub use policy::{Action, Actor, Circumstances, Policy, Verdict};
pub use vault::{Handle, Vault, VaultError};
