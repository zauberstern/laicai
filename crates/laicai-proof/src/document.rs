//! Signed documents, whose keys count, and reading both strictly.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use laicai_core::{canon, hex};
use serde_json::{Map, Value, json};

use crate::Refused;

/// What stands before a document's canonical JSON when it is signed. The
/// signed bytes are plain text, so that a bank can produce the signature
/// with any Ed25519 tool and nothing of laicai's. The other things laicai
/// signs are 32-byte digests, which these bytes never are.
const PREFIX: &str = "laicai-signed-v1\n";

/// A document and one signature over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// What was signed.
    pub document: Value,
    /// The public key it is said to verify under.
    pub key: [u8; 32],
    /// The signature.
    pub signature: [u8; 64],
}

fn message(document: &Value) -> Result<Vec<u8>, Refused> {
    let text = canon::to_string(document).map_err(|e| Refused::Unreadable(e.to_string()))?;
    Ok(format!("{PREFIX}{text}").into_bytes())
}

impl Signed {
    /// Signs `document` with the key made from `seed`.
    ///
    /// # Errors
    ///
    /// If the document has no canonical form.
    pub fn new(document: Value, seed: &[u8; 32]) -> Result<Signed, Refused> {
        let key = SigningKey::from_bytes(seed);
        let signature = key.sign(&message(&document)?).to_bytes();
        Ok(Signed {
            document,
            key: key.verifying_key().to_bytes(),
            signature,
        })
    }

    /// The form it travels in.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "document": self.document,
            "key": hex::encode(&self.key),
            "signature": hex::encode(&self.signature),
        })
    }

    /// Reads what [`Signed::to_json`] wrote. The signature is not checked.
    ///
    /// # Errors
    ///
    /// If it is anything else.
    pub fn from_json(value: &Value) -> Result<Signed, Refused> {
        let at = Fields::of(
            value,
            "a signed document",
            &["document", "key", "signature"],
        )?;
        Ok(Signed {
            document: at.get("document")?.clone(),
            key: bytes(at.text("key")?)?,
            signature: bytes(at.text("signature")?)?,
        })
    }

    /// Whether the signature is good. Says nothing about whose key it is.
    pub(crate) fn holds(&self) -> Result<bool, Refused> {
        let message = message(&self.document)?;
        Ok(VerifyingKey::from_bytes(&self.key).is_ok_and(|key| {
            key.verify_strict(&message, &Signature::from_bytes(&self.signature))
                .is_ok()
        }))
    }
}

fn bytes<const N: usize>(text: &str) -> Result<[u8; N], Refused> {
    hex::decode(text)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Refused::Unreadable(format!("expected {N} bytes of hex")))
}

/// Whose key is whose, and what each may sign. The auditor writes this
/// file, from keys they got from their owners and not from the pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trust {
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    key: [u8; 32],
    name: String,
    signs: String,
}

impl Trust {
    /// Reads `{"laicai_trust": 1, "keys": [{"key", "name", "signs"}]}`.
    ///
    /// # Errors
    ///
    /// If it is anything else.
    pub fn from_json(value: &Value) -> Result<Trust, Refused> {
        let at = Fields::of(value, "the trust file", &["laicai_trust", "keys"])?;
        at.version("laicai_trust")?;
        let mut entries = Vec::new();
        for entry in at.list("keys")? {
            let at = Fields::of(entry, "a trusted key", &["key", "name", "signs"])?;
            let signs = at.text("signs")?;
            if !["register", "statement", "prices", "rates"].contains(&signs) {
                return Err(Refused::Unreadable(format!(
                    "nobody can be trusted to sign `{signs}`"
                )));
            }
            entries.push(Entry {
                key: bytes(at.text("key")?)?,
                name: at.text("name")?.to_owned(),
                signs: signs.to_owned(),
            });
        }
        Ok(Trust { entries })
    }

    /// The names under which `key` may sign documents of `kind`.
    pub(crate) fn names<'a>(
        &'a self,
        key: &'a [u8; 32],
        kind: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        self.entries
            .iter()
            .filter(move |e| e.key == *key && e.signs == kind)
            .map(|e| e.name.as_str())
    }
}

/// An object with exactly the members it should have.
pub(crate) struct Fields<'a> {
    members: &'a Map<String, Value>,
    what: &'a str,
}

impl<'a> Fields<'a> {
    pub(crate) fn of(value: &'a Value, what: &'a str, known: &[&str]) -> Result<Self, Refused> {
        let members = value
            .as_object()
            .ok_or_else(|| Refused::Unreadable(format!("{what} is not an object")))?;
        // A member nobody reads is something its signer said and the
        // auditor is not told.
        if let Some(stray) = members.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(Refused::Unreadable(format!(
                "{what} has a member `{stray}` that means nothing here"
            )));
        }
        Ok(Fields { members, what })
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.members.contains_key(name)
    }

    pub(crate) fn get(&self, name: &str) -> Result<&'a Value, Refused> {
        self.members
            .get(name)
            .ok_or_else(|| Refused::Unreadable(format!("{} has no `{name}`", self.what)))
    }

    pub(crate) fn text(&self, name: &str) -> Result<&'a str, Refused> {
        self.get(name)?
            .as_str()
            .ok_or_else(|| Refused::Unreadable(format!("`{name}` in {} is not text", self.what)))
    }

    pub(crate) fn list(&self, name: &str) -> Result<&'a [Value], Refused> {
        self.get(name)?
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| Refused::Unreadable(format!("`{name}` in {} is not a list", self.what)))
    }

    pub(crate) fn object(&self, name: &str) -> Result<&'a Map<String, Value>, Refused> {
        self.get(name)?.as_object().ok_or_else(|| {
            Refused::Unreadable(format!("`{name}` in {} is not an object", self.what))
        })
    }

    pub(crate) fn version(&self, name: &str) -> Result<(), Refused> {
        if self.get(name)?.as_u64() == Some(1) {
            Ok(())
        } else {
            Err(Refused::Unreadable(format!(
                "`{name}` is not 1, the only version there is"
            )))
        }
    }
}
