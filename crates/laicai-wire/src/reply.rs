//! An answer on its way out.
//!
//! What an agent is told is in the log before it is told, under a head the
//! notary signed. Signing costs more than all else in most answers, and one
//! head covers however many entries came before it. So an answer is first a
//! [`Reply`], which is logged and not yet signed for and cannot be read;
//! then the notary signs once for all of them, which makes the
//! [`Receipts`]; and with its receipt a reply is [`Sealed`] and can be
//! sent. There is no other way from the one to the other.

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;
use laicai_seal::Receipt;
use serde_json::Value;

use crate::gateway::receipt_json;
use crate::metrics::Outcome;

/// An answer that is logged, before the notary has signed for it.
#[derive(Debug)]
#[must_use = "an answer nobody signs for is not given"]
pub struct Reply {
    pub(crate) value: Value,
    /// The place in the log of what a receipt is owed for.
    pub(crate) owed: Option<u64>,
}

/// The receipts for what was logged up to one signed head.
#[derive(Debug)]
pub struct Receipts {
    pub(crate) by_place: BTreeMap<u64, Receipt>,
    pub(crate) notary: VerifyingKey,
}

/// An answer with everything it needs to be believed.
#[derive(Clone, Debug, PartialEq)]
pub struct Sealed {
    value: Value,
    receipt: Option<(Receipt, VerifyingKey)>,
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
        let receipt = self.owed.map(|place| {
            let receipt = receipts.by_place.get(&place);
            let receipt = receipt.expect("the notary signed for every answer that was logged");
            (receipt.clone(), receipts.notary)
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
        if let Some((receipt, notary)) = &self.receipt
            && let Some(Value::Object(told)) = value.pointer_mut("/result/structuredContent")
        {
            told.insert("receipt".into(), receipt_json(receipt, notary));
        }
        value
    }
}
