//! Sealed handles for untrusted text.
//!
//! The cheapest way to stop a prompt injection hidden in a bank memo is to
//! never show the memo to the model. The vault keeps such strings and hands
//! the agent an opaque handle instead, like `memo:1:7`. The agent can pass the
//! handle along ("attach memo:1:7 to the booking"), and a human reviewer sees
//! the text, but the words never enter the model's context, so they cannot
//! give it orders. This is the quarantine half of CaMeL's dual-LLM pattern,
//! done without a second model: <https://arxiv.org/abs/2503.18813>.

use std::collections::BTreeMap;
use std::fmt;

use laicai_core::CellId;

use crate::label::{Label, Labeled};

/// An opaque reference to a string in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle {
    /// The cell the text belongs to.
    pub cell: CellId,
    /// Position in the vault.
    pub seq: u64,
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "memo:{}:{}", self.cell.0, self.seq)
    }
}

impl Handle {
    /// Parses the form [`Handle`]'s `Display` writes, and no other: a
    /// handle has one spelling, so `memo:01:7` and `memo:+1:7` are not
    /// handles.
    pub fn parse(s: &str) -> Option<Handle> {
        let rest = s.strip_prefix("memo:")?;
        let (cell, seq) = rest.split_once(':')?;
        let handle = Handle {
            cell: CellId(cell.parse().ok()?),
            seq: seq.parse().ok()?,
        };
        (handle.to_string() == s).then_some(handle)
    }
}

/// Holds untrusted strings, revealed only to readers of the right cell.
#[derive(Clone, Debug, Default)]
pub struct Vault {
    texts: BTreeMap<Handle, String>,
    next: u64,
}

/// Why a handle would not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultError {
    /// No such handle. Possibly invented by the agent.
    Unknown,
    /// The handle belongs to another cell.
    WrongCell,
}

impl Vault {
    /// Stores `text` for `cell` and returns its handle.
    pub fn hide(&mut self, cell: CellId, text: impl Into<String>) -> Handle {
        let handle = Handle {
            cell,
            seq: self.next,
        };
        self.next += 1;
        self.texts.insert(handle, text.into());
        handle
    }

    /// The text behind a handle, for a reader cleared for `reader`. The result
    /// is labelled untrusted: reading it does not make it any safer to obey.
    pub fn reveal(&self, handle: Handle, reader: CellId) -> Result<Labeled<&str>, VaultError> {
        let text = self.texts.get(&handle).ok_or(VaultError::Unknown)?;
        if handle.cell != reader {
            return Err(VaultError::WrongCell);
        }
        Ok(Labeled::new(text.as_str(), Label::untrusted(handle.cell)))
    }

    /// Whether the handle exists and belongs to `cell`, without revealing it.
    pub fn owns(&self, handle: Handle, cell: CellId) -> bool {
        handle.cell == cell && self.texts.contains_key(&handle)
    }
}
