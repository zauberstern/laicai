//! The last three things every answer passes through on its way out.
//!
//! 1. **Minimise**: drop every field the tool did not declare. A tool that
//!    starts returning more than it promised is caught here, not in an
//!    incident review. (`AirGapAgent`, Bagdasarian et al., CCS 2024.)
//! 2. **Pseudonymise**: replace identifiers that are only meaningful to the
//!    client with keyed hashes, stable within a cell and unlinkable across
//!    cells.
//! 3. **Scrub**: search the final bytes for every string marked sensitive
//!    and refuse to send the answer if one is there. This should never fire;
//!    it is the seatbelt, not the brakes. All the strings are compiled
//!    into one automaton, so the answer is read once however many clients
//!    the office has: searching for each string in turn cost a third of a
//!    millisecond per answer at a thousand clients.

use std::collections::BTreeSet;

use aho_corasick::AhoCorasick;
use laicai_core::{CellId, Digest, Domain};
use serde_json::Value;

/// Removes, at every depth, object keys not in `allowed`.
pub fn minimise(value: &mut Value, allowed: &BTreeSet<String>) {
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

/// Something nobody without the secret can guess, for the log entry at
/// `index`; the same whenever the log is written again.
pub fn salt(secret: &[u8; 32], cell: CellId, index: u64) -> String {
    let parts = [&secret[..], &cell.0.to_le_bytes(), &index.to_le_bytes()];
    Digest(Domain::Pseudonym.derive_key(&parts.concat())).to_hex()[..32].to_owned()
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
