//! What an agent may do and see. Each part can only say no more often:
//!
//! - [`capability`]: is this agent who it says, for the cell it names, today?
//! - [`policy`]: do the house rules allow it?
//! - [`vault`]: how untrusted text travels without the model reading it.

pub mod capability;
pub mod company;
pub mod influence;
pub mod policy;
pub mod vault;

pub use capability::{CapabilityError, Grant, Issuer, Revoked, Tool};
pub use company::{Door, KeySet, LoginError, Trust};
pub use influence::Influence;
pub use policy::{Action, Actor, Circumstances, Policy, Verdict};
pub use vault::{Handle, Vault, VaultError};
