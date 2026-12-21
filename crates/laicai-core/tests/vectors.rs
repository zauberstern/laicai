//! The hashes the browser's verifier is held to.
//!
//! `site/verify.js` carries its own BLAKE3. `site/test/blake3-vectors.json`
//! lists inputs of awkward lengths with the digests this crate gives
//! them; this test keeps the file true to the Rust side, and
//! `site/test/verify.test.mjs` holds the JavaScript to the same file.

use laicai_core::{Domain, hex};
use serde_json::Value;

#[test]
fn the_vectors_the_site_is_tested_against_are_this_crates_hashes() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../site/test/blake3-vectors.json"
    );
    let vectors: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let vectors = vectors.as_array().unwrap();
    // Around every boundary: a block, a chunk, and trees of two to
    // thirty-one chunks.
    assert!(vectors.len() >= 16);
    for vector in vectors {
        let length = usize::try_from(vector["length"].as_u64().unwrap()).unwrap();
        // Byte i is i mod 251, as in BLAKE3's own test vectors.
        let input: Vec<u8> = (0..length)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        assert_eq!(
            vector["plain"],
            hex::encode(blake3::hash(&input).as_bytes()),
            "{length} bytes"
        );
        assert_eq!(
            vector["leaf_domain"],
            Domain::SealLeaf.hash(&input).to_hex(),
            "{length} bytes"
        );
    }
}
