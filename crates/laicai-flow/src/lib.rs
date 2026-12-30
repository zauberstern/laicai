//! What an agent may do and see. Each part can only say no more often:
//!
//! - [`capability`]: is this agent who it says, for the cell it names, today?
//! - [`policy`]: do the house rules allow it?
//! - [`label`]: may this value be read here, and may it steer anything?
//! - [`vault`]: how untrusted text travels without the model reading it.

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
