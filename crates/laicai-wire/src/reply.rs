//! An answer on its way out.
//!
//! A [`Reply`] is logged but not signed for, and cannot be read. The notary
//! signs once for all that wait and the record is stored, which gives the
//! [`Receipts`]; with its receipt a reply is [`Sealed`] and can be sent. The
//! types allow no other way:
//!
//! ```
//! # use {laicai_wire::{Host, Hub, door::Admitted}, serde_json::Value, std::io};
//! fn answer(hub: &mut Hub, who: &Admitted, host: &mut impl Host) -> io::Result<Value> {
//!     let reply = hub.reply(who, &Value::Null, host).unwrap().unwrap();
//!     let receipts = hub.gateway().receipts(|g| host.store(g))?;
//!     Ok(reply.seal(&receipts).into_value())
//! }
//! ```
//!
//! An answer nobody signed for cannot be read:
//!
//! ```compile_fail,E0599
//! # use {laicai_wire::{Host, Hub, door::Admitted}, serde_json::Value, std::io};
//! fn answer(hub: &mut Hub, who: &Admitted, host: &mut impl Host) -> io::Result<Value> {
//!     let reply = hub.reply(who, &Value::Null, host).unwrap().unwrap();
//!     Ok(reply.into_value())
//! }
//! ```
//!
//! nor one whose record may not have been stored:
//!
//! ```compile_fail,E0308
//! # use {laicai_wire::{Host, Hub, door::Admitted}, serde_json::Value, std::io};
//! fn answer(hub: &mut Hub, who: &Admitted, host: &mut impl Host) -> io::Result<Value> {
//!     let reply = hub.reply(who, &Value::Null, host).unwrap().unwrap();
//!     let receipts = hub.gateway().receipts(|g| host.store(g));
//!     Ok(reply.seal(&receipts).into_value())
//! }
//! ```
//!
//! nor one whose record is still on its way to the disk:
//!
//! ```compile_fail,E0308
//! # use {laicai_wire::{Host, Hub, door::Admitted}, serde_json::Value, std::io};
//! fn answer(hub: &mut Hub, who: &Admitted, host: &mut impl Host) -> io::Result<Value> {
//!     let reply = hub.reply(who, &Value::Null, host).unwrap().unwrap();
//!     let pledge = hub.gateway().pledge();
//!     Ok(reply.seal(&pledge).into_value())
//! }
//! ```
//!
//! and nobody is answered whose token was not checked:
//!
//! ```compile_fail,E0308
//! # use {laicai_wire::{Host, Hub}, serde_json::Value, std::io};
//! fn answer(hub: &mut Hub, token: &str, host: &mut impl Host) -> io::Result<Value> {
//!     let reply = hub.reply(token, &Value::Null, host).unwrap().unwrap();
//!     let receipts = hub.gateway().receipts(|g| host.store(g))?;
//!     Ok(reply.seal(&receipts).into_value())
//! }
//! ```

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;
use laicai_seal::Receipt;
use serde_json::Value;

use crate::gateway::receipt_json;
use crate::metrics::Outcome;
use crate::proxy::RECEIPT;

/// An answer that is logged, before the notary has signed for it.
#[derive(Debug)]
#[must_use = "an answer nobody signs for is not given"]
pub struct Reply {
    pub(crate) value: Value,
    /// The place in the log of what a receipt is owed for, and where in the
    /// answer it goes.
    pub(crate) owed: Option<(u64, Shown)>,
}

/// Where in an answer its receipt stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Beside the data: the answer is laicai's own.
    Beside,
    /// In `_meta`: another vendor's answer, handed on as it came.
    Meta,
}

/// The receipts for what was logged up to one signed head.
#[derive(Debug)]
pub struct Receipts {
    pub(crate) by_place: BTreeMap<u64, Receipt>,
    pub(crate) notary: VerifyingKey,
}

/// Receipts for a record that is not stored yet.
#[derive(Debug)]
#[must_use = "answers wait for these receipts"]
pub struct Pledge(pub(crate) Receipts);

impl Pledge {
    /// Has `store` keep the record, and only then gives the receipts, with
    /// whatever `store` says.
    ///
    /// # Errors
    ///
    /// Whatever `store` reports. The answers are then lost with it.
    pub fn redeem<T>(
        self,
        store: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<(Receipts, T)> {
        let said = store()?;
        Ok((self.0, said))
    }
}

/// An answer with everything it needs to be believed.
#[derive(Clone, Debug, PartialEq)]
pub struct Sealed {
    value: Value,
    receipt: Option<(Receipt, VerifyingKey, Shown)>,
}

impl From<Value> for Reply {
    /// An answer that quotes nothing and needs no receipt.
    fn from(value: Value) -> Reply {
        Reply { value, owed: None }
    }
}

impl Reply {
    /// How the request ended.
    pub fn outcome(&self) -> Outcome {
        Outcome::of(Some(&self.value))
    }

    /// Puts its receipt with it.
    ///
    /// # Panics
    ///
    /// If `receipts` are not those that were made after it was logged.
    pub fn seal(self, receipts: &Receipts) -> Sealed {
        let receipt = self.owed.map(|(place, shown)| {
            let receipt = receipts.by_place.get(&place);
            let receipt = receipt.expect("the notary signed for every answer that was logged");
            (receipt.clone(), receipts.notary, shown)
        });
        Sealed {
            value: self.value,
            receipt,
        }
    }
}

impl Sealed {
    /// The message to send. Spelling out a receipt takes no books, so this
    /// can be left to whoever sends it.
    pub fn into_value(self) -> Value {
        let mut value = self.value;
        if let Some((receipt, notary, shown)) = &self.receipt {
            let receipt = receipt_json(receipt, notary);
            match shown {
                Shown::Meta => value["result"]["_meta"][RECEIPT] = receipt,
                Shown::Beside => {
                    if let Some(told) = value["result"]["structuredContent"].as_object_mut() {
                        told.insert("receipt".into(), receipt);
                    }
                }
            }
        }
        value
    }
}
