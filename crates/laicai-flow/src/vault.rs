//! Sealed handles for untrusted text.
//!
//! A bank memo may hold orders for the model, so the model gets a handle such
//! as `memo:1:7` and a human reviewer gets the text. This is the quarantine
//! of CaMeL without its second model: <https://arxiv.org/abs/2503.18813>.

use std::collections::BTreeMap;
use std::fmt;

use laicai_core::CellId;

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
    /// Has every handle from here on counted from `seq` or later. A handle
    /// that somebody remembers must not come to stand for another text.
    pub fn count_from(&mut self, seq: u64) {
        self.next = self.next.max(seq);
    }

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

    /// The text behind a handle, for a reader cleared for `reader`. Reading it
    /// does not make it any safer to obey: whoever takes figures from it says
    /// so in [`Circumstances::shaped_by`](crate::Circumstances).
    pub fn reveal(&self, handle: Handle, reader: CellId) -> Result<&str, VaultError> {
        let text = self.texts.get(&handle).ok_or(VaultError::Unknown)?;
        if handle.cell != reader {
            return Err(VaultError::WrongCell);
        }
        Ok(text)
    }

    /// Whether the handle exists and belongs to `cell`, without revealing it.
    pub fn owns(&self, handle: Handle, cell: CellId) -> bool {
        handle.cell == cell && self.texts.contains_key(&handle)
    }
}
