//! The last three things every answer passes through on its way out:
//!
//! 1. **Minimise**: drop every field the tool did not declare (`AirGapAgent`,
//!    Bagdasarian et al., CCS 2024).
//! 2. **Pseudonymise**: replace identifiers with keyed hashes, stable within
//!    a cell and unlinkable across cells.
//! 3. **Scrub**: refuse the answer if any string marked sensitive is in its
//!    final bytes. This should never fire. All strings are in one automaton,
//!    so an answer is read once however many clients there are.

use std::collections::BTreeSet;

use aho_corasick::AhoCorasick;
use laicai_core::{CellId, Digest, Domain};
use serde_json::Value;

/// Removes, at every depth, object keys not in `allowed`.
pub(crate) fn minimise(value: &mut Value, allowed: &BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| allowed.contains(k.as_str()));
            map.values_mut().for_each(|v| minimise(v, allowed));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| minimise(v, allowed)),
        _ => {}
    }
}

/// A short, stable stand-in for a sensitive identifier.
pub fn pseudonym(secret: &[u8; 32], cell: CellId, kind: &str, raw: &str) -> String {
    let key = Domain::Pseudonym.derive_key(&[&secret[..], &cell.0.to_le_bytes()].concat());
    let tag = blake3::keyed_hash(&key, raw.as_bytes());
    format!("{kind}:{}", &Digest(*tag.as_bytes()).to_hex()[..16])
}

/// What a sealed document is known by, so that the same text is known again
/// after a restart. It goes in the log, and an agent holds hashes of the log:
/// without the secret nobody can try a guessed text against it.
pub fn document_digest(secret: &[u8; 32], cell: CellId, text: &str) -> String {
    let parts = [&secret[..], &cell.0.to_le_bytes(), b"a document"];
    let key = Domain::Pseudonym.derive_key(&parts.concat());
    Digest(*blake3::keyed_hash(&key, text.as_bytes()).as_bytes()).to_hex()
}

/// Something nobody without the secret can guess, for the log entry at
/// `index`; the same whenever the log is written again.
pub fn salt(secret: &[u8; 32], cell: CellId, index: u64) -> String {
    let parts = [&secret[..], &cell.0.to_le_bytes(), &index.to_le_bytes()];
    Digest(Domain::Pseudonym.derive_key(&parts.concat())).to_hex()[..32].to_owned()
}

/// Something nobody without the secret can guess, for whatever `cell` asks;
/// always the same, so that a later answer to a question supersedes it.
pub(crate) fn client_salt(secret: &[u8; 32], cell: CellId) -> String {
    // No log grows to an entry at this place.
    salt(secret, cell, u64::MAX)
}

/// Refuses bytes that contain any registered sensitive string.
pub struct Scrubber {
    any: AhoCorasick,
}

impl core::fmt::Debug for Scrubber {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Scrubber({} patterns)", self.any.patterns_len())
    }
}

impl Scrubber {
    /// A scrubber for these strings. Empty strings are ignored.
    pub fn new<'a>(sensitive: impl IntoIterator<Item = &'a str>) -> Scrubber {
        let mut needles = BTreeSet::new();
        for s in sensitive.into_iter().filter(|s| !s.is_empty()) {
            let folded = s.to_lowercase();
            // Answers are JSON, where a quote or a newline inside the string
            // is written escaped; look for that spelling as well.
            if let Ok(quoted) = serde_json::to_string(&folded) {
                needles.insert(quoted[1..quoted.len() - 1].to_owned());
            }
            needles.insert(folded);
        }
        // Building fails only past limits no list of names comes near; a
        // scrubber that cannot be built must not look like one that found
        // nothing.
        let any = AhoCorasick::new(&needles).expect("sensitive strings fit one automaton");
        Scrubber { any }
    }

    /// Whether `text` is clean, ignoring letter case.
    pub fn clean(&self, text: &str) -> bool {
        !self.any.is_match(&text.to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_salt_takes_the_secret_the_client_and_the_place() {
        let salt_of = |secret, cell, index| salt(&[secret; 32], CellId(cell), index);
        let one = salt_of(1, 1, 1);
        assert_eq!((one.len(), &one), (32, &salt_of(1, 1, 1)));
        for other in [salt_of(2, 1, 1), salt_of(1, 2, 1), salt_of(1, 1, 2)] {
            assert_ne!(one, other);
        }
    }
}
