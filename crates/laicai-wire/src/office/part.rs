//! One part of the file, and saying what is wrong with it and where.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use laicai_core::{Currency, IssuerId, Money, Ppb};
use serde_json::{Map, Value};

/// What is wrong with an office file, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficeError {
    /// The place, as a path into the document: `clients[0].holdings[2].units`.
    pub at: String,
    /// What is wrong there.
    pub why: String,
}

impl fmt::Display for OfficeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.why)
    }
}

impl std::error::Error for OfficeError {}

pub(super) type Read<T> = Result<T, OfficeError>;

pub(super) fn wrong<T>(at: &str, why: impl fmt::Display) -> Read<T> {
    Err(OfficeError {
        at: at.to_owned(),
        why: why.to_string(),
    })
}

/// One object of the file, and where it stands.
pub(super) struct Part<'a> {
    pub(super) at: String,
    pub(super) fields: &'a Map<String, Value>,
}

impl<'a> Part<'a> {
    /// `value` as an object holding nothing but `known` keys.
    pub(super) fn of(value: &'a Value, at: String, known: &[&str]) -> Read<Part<'a>> {
        let Value::Object(fields) = value else {
            return wrong(&at, "expected an object");
        };
        if let Some(stray) = fields.keys().find(|k| !known.contains(&k.as_str())) {
            return wrong(&format!("{at}.{stray}"), "not a key this format has");
        }
        Ok(Part { at, fields })
    }

    pub(super) fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.at)
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    pub(super) fn text(&self, key: &str) -> Read<&'a str> {
        match self.fields.get(key) {
            Some(Value::String(s)) => Ok(s),
            Some(_) => wrong(&self.path(key), "expected a string"),
            None => wrong(&self.path(key), "missing"),
        }
    }

    pub(super) fn text_or(&self, key: &str, otherwise: &'a str) -> Read<&'a str> {
        if self.has(key) {
            self.text(key)
        } else {
            Ok(otherwise)
        }
    }

    pub(super) fn id(&self, key: &str) -> Read<u32> {
        let found = self.fields.get(key).and_then(Value::as_u64);
        match found.map(u32::try_from) {
            Some(Ok(id)) if id > 0 => Ok(id),
            _ => wrong(&self.path(key), "expected a whole number above zero"),
        }
    }

    /// An id that fits sixteen bits, as a custodian's does.
    pub(super) fn small_id(&self, key: &str) -> Read<u16> {
        u16::try_from(self.id(key)?).or_else(|_| wrong(&self.path(key), "at most 65535"))
    }

    /// The elements of a list, each with its place. A missing list is empty.
    pub(super) fn list(&self, key: &str) -> Read<Vec<(String, &'a Value)>> {
        match self.fields.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => Ok(items
                .iter()
                .enumerate()
                .map(|(n, item)| (format!("{}[{n}]", self.path(key)), item))
                .collect()),
            Some(_) => wrong(&self.path(key), "expected a list"),
        }
    }

    pub(super) fn currency(&self, key: &str) -> Read<Currency> {
        currency(self.text(key)?, &self.path(key))
    }

    pub(super) fn money(&self, key: &str, currency: Currency) -> Read<Money> {
        Money::parse(self.text(key)?, currency).or_else(|e| wrong(&self.path(key), e))
    }

    /// A share of a whole, written as a fraction: `"0.35"`.
    pub(super) fn share(&self, key: &str) -> Read<Ppb> {
        share(self.text(key)?, &self.path(key))
    }

    pub(super) fn date(&self, key: &str) -> Read<u32> {
        date(self.text(key)?, &self.path(key))
    }
}

pub(super) fn currency(code: &str, at: &str) -> Read<Currency> {
    Currency::from_code(code).map_or_else(|| wrong(at, "not a currency laicai knows"), Ok)
}

pub(super) fn share(text: &str, at: &str) -> Read<Ppb> {
    match Ppb::parse(text) {
        Ok(p) if p >= Ppb::ZERO && p <= Ppb::ONE => Ok(p),
        Ok(_) => wrong(at, "a share lies between 0 and 1"),
        Err(e) => wrong(at, e),
    }
}

/// `2025-01-02` as the `yyyymmdd` number the book dates with.
pub(super) fn date(text: &str, at: &str) -> Read<u32> {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |s: &str, len: usize| {
        (s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    if let [y, m, d] = parts[..]
        && let (Some(y), Some(m), Some(d)) = (number(y, 4), number(m, 2), number(d, 2))
        && laicai_seal::claims::exists(y, m, d)
    {
        return Ok(y * 10_000 + m * 100 + d);
    }
    wrong(at, "expected a date as yyyy-mm-dd")
}

pub(super) fn issuer_set(
    part: &Part<'_>,
    key: &str,
    issuers: &BTreeMap<IssuerId, String>,
) -> Read<BTreeSet<IssuerId>> {
    let mut set = BTreeSet::new();
    for (at, value) in part.list(key)? {
        let id = value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(IssuerId);
        match id {
            Some(id) if issuers.contains_key(&id) => set.insert(id),
            _ => return wrong(&at, "not the id of an issuer in this file"),
        };
    }
    if set.is_empty() {
        return wrong(&part.path(key), "names no issuers");
    }
    Ok(set)
}

/// A number with a fraction or an exponent, anywhere, is a float in
/// waiting: the file says amounts are strings, and this holds it to that.
pub(super) fn no_fractions(value: &Value, at: &str) -> Read<()> {
    match value {
        Value::Number(n) if !n.is_u64() => wrong(
            at,
            "numbers here are whole and not negative; write amounts as strings",
        ),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(n, item)| no_fractions(item, &format!("{at}[{n}]"))),
        Value::Object(fields) => fields
            .iter()
            .try_for_each(|(key, item)| no_fractions(item, &format!("{at}.{key}"))),
        _ => Ok(()),
    }
}
