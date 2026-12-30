//! Files that people write, read without guessing.
//!
//! An object names each field once, every field is asked for, and what is
//! left over is a mistake. The house, the market and the clearing circle
//! all read their files this way.

use std::collections::BTreeSet;

use laicai_core::{Currency, Money};
use serde::de::{Deserialize, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// What was read, or what is wrong with it in words for whoever wrote it.
pub type Read<T> = Result<T, String>;

/// JSON in which no object names a field twice. A parser that keeps the
/// last of two is a parser that lets a file say one thing to its reader
/// and another to the market.
///
/// # Errors
///
/// It is no such JSON.
pub fn json(text: &str) -> Read<Value> {
    let not_json = |e: serde_json::Error| format!("not JSON: {e}");
    serde_json::from_str::<NoRepeats>(text).map_err(not_json)?;
    serde_json::from_str(text).map_err(not_json)
}

/// Reads any JSON, keeps none of it, and fails on a repeated field.
struct NoRepeats;

impl<'de> Deserialize<'de> for NoRepeats {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<NoRepeats, D::Error> {
        from.deserialize_any(NoRepeats)
    }
}

impl<'de> Visitor<'de> for NoRepeats {
    type Value = NoRepeats;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E>(self, _: bool) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_u64<E>(self, _: u64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_i64<E>(self, _: i64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    // Passed over here so that it is refused where it stands, by the
    // field that wanted a whole number or an amount as text.
    fn visit_f64<E>(self, _: f64) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_str<E>(self, _: &str) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_unit<E>(self) -> Result<NoRepeats, E> {
        Ok(NoRepeats)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<NoRepeats, A::Error> {
        while seq.next_element::<NoRepeats>()?.is_some() {}
        Ok(NoRepeats)
    }

    // A number arrives here too, as a map of one field.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<NoRepeats, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            map.next_value::<NoRepeats>()?;
            if let Some(twice) = seen.replace(key) {
                return Err(A::Error::custom(format!("`{twice}` is there twice")));
            }
        }
        Ok(NoRepeats)
    }
}

/// One JSON object being taken apart. Every field must be asked for:
/// what is left over at the end is a mistake in the file.
pub struct Fields<'a> {
    what: &'a str,
    left: Map<String, Value>,
}

impl<'a> Fields<'a> {
    /// Takes `value` apart, which goes by the name `what` in what is said
    /// about it.
    ///
    /// # Errors
    ///
    /// It is no object.
    pub fn of(what: &'a str, value: Value) -> Read<Fields<'a>> {
        match value {
            Value::Object(left) => Ok(Fields { what, left }),
            _ => Err(format!("{what} must be an object")),
        }
    }

    /// Whether a field that may be left out is there.
    pub fn has(&self, key: &str) -> bool {
        self.left.contains_key(key)
    }

    /// Any field.
    ///
    /// # Errors
    ///
    /// It is not there.
    pub fn take(&mut self, key: &str) -> Read<Value> {
        self.left
            .shift_remove(key)
            .ok_or_else(|| format!("{} has no `{key}`", self.what))
    }

    /// A field that may be left out.
    pub fn maybe(&mut self, key: &str) -> Option<Value> {
        self.left.shift_remove(key)
    }

    /// A whole number.
    ///
    /// # Errors
    ///
    /// It is not there, or no such number.
    pub fn number(&mut self, key: &str) -> Read<u64> {
        let what = self.what;
        let wrong = || format!("`{key}` of {what} must be a whole number, not negative");
        self.take(key)?.as_u64().ok_or_else(wrong)
    }

    /// Text.
    ///
    /// # Errors
    ///
    /// It is not there, or not text.
    pub fn text(&mut self, key: &str) -> Read<String> {
        match self.take(key)? {
            Value::String(text) => Ok(text),
            _ => Err(format!("`{key}` of {} must be text", self.what)),
        }
    }

    /// An amount of money written as text, `"101.25"`, in minor units.
    ///
    /// # Errors
    ///
    /// It is not there, or no such amount.
    pub fn money(&mut self, key: &str, currency: Currency) -> Read<u128> {
        let text = self.text(key)?;
        let wrong = || {
            format!(
                "`{key}` of {} must be an amount in {currency} as text, such as \"101.25\", \
                 got `{text}`",
                self.what
            )
        };
        let money = Money::parse(&text, currency).map_err(|_| wrong())?;
        u128::try_from(money.minor()).map_err(|_| wrong())
    }

    /// Nothing is left over.
    ///
    /// # Errors
    ///
    /// Names a field that nobody asked for.
    pub fn done(self) -> Read<()> {
        match self.left.keys().next() {
            None => Ok(()),
            Some(key) => Err(format!(
                "{} has a field `{key}` that means nothing here",
                self.what
            )),
        }
    }
}

/// A date that exists, `yyyy-mm-dd`, as `yyyymmdd`.
pub fn day(text: &str) -> Option<u32> {
    match laicai_seal::claims::dates(text).as_slice() {
        [(span, date)] if *span == (0..text.len()) && text.contains('-') => Some(*date),
        _ => None,
    }
}
