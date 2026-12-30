//! Receipts as JSON, there and back.

use ed25519_dalek::VerifyingKey;
use laicai_core::{Digest, canon};
use laicai_seal::Receipt;
use serde_json::{Value, json};

use super::say::hex;

/// A receipt as JSON, for the wire.
pub(crate) fn receipt_json(r: &Receipt, notary: &VerifyingKey) -> Value {
    let h = &r.head.head;
    json!({
        "key": hex(&r.key), "index": r.index,
        "tree_size": h.size, "root": hex(&h.root), "fresh_root": hex(&h.fresh), "issued_at": h.issued_at,
        "signature": laicai_core::hex::encode(&r.head.signature),
        "notary": laicai_core::hex::encode(notary.as_bytes()),
        "inclusion": r.inclusion.iter().map(hex).collect::<Vec<_>>(),
        "fresh": {
            "bits": r.fresh.path.iter().map(|(bit, _)| *bit).collect::<Vec<_>>(),
            "path": r.fresh.path.iter().map(|(_, other)| hex(other)).collect::<Vec<_>>(),
        },
    })
}

/// Reads a receipt back out of an answer's JSON.
pub fn receipt_from(r: &Value) -> Option<Receipt> {
    let digest = |v: &Value| v.as_str().and_then(Digest::from_hex);
    let digests = |v: &Value| -> Option<Vec<Digest>> { v.as_array()?.iter().map(digest).collect() };
    let forks = |fresh: &Value| -> Option<Vec<(u8, Digest)>> {
        let bits = fresh["bits"].as_array()?;
        let path = digests(&fresh["path"])?;
        if bits.len() != path.len() {
            return None;
        }
        bits.iter()
            .zip(path)
            .map(|(bit, other)| Some((u8::try_from(bit.as_u64()?).ok()?, other)))
            .collect()
    };
    let signature: [u8; 64] = laicai_core::hex::decode(r["signature"].as_str()?)?
        .try_into()
        .ok()?;
    Some(Receipt {
        key: digest(&r["key"])?,
        index: r["index"].as_u64()?,
        head: laicai_seal::SignedHead {
            head: laicai_seal::TreeHead {
                size: r["tree_size"].as_u64()?,
                root: digest(&r["root"])?,
                fresh: digest(&r["fresh_root"])?,
                issued_at: r["issued_at"].as_u64()?,
            },
            signature,
        },
        inclusion: digests(&r["inclusion"])?,
        fresh: laicai_seal::fresh::FreshProof {
            path: forks(&r["fresh"])?,
        },
    })
}

/// Checks a tool result the way a client would: canonicalise `data`, rebuild
/// the receipt from JSON, verify it against a pinned notary key.
pub fn verify_result(result: &Value, notary: &VerifyingKey) -> bool {
    let Ok(payload) = canon::to_string(&result["data"]) else {
        return false;
    };
    result
        .get("receipt")
        .and_then(receipt_from)
        .is_some_and(|receipt| receipt.verify(payload.as_bytes(), notary).is_ok())
}
