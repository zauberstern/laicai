//! Canonical JSON, after RFC 8785 (the JSON Canonicalization Scheme).
//!
//! Hashing JSON is only meaningful if equal documents always serialise to
//! equal bytes. JCS gets there with three rules: no insignificant whitespace,
//! object members sorted by the UTF-16 code units of their names, and one
//! fixed spelling for every string and number.
//!
//! We implement JCS with one deliberate restriction: numbers must be
//! integers. JCS spells fractional numbers the way ECMAScript prints a
//! double, which would smuggle binary floating point back into every digest
//! we compute. laicai never puts a fractional number on the wire (money
//! travels as minor units or as decimal strings), so a fractional number
//! reaching the canonicaliser is a bug upstream and is reported as one.
//!
//! Reference: <https://www.rfc-editor.org/rfc/rfc8785>.

use core::fmt::Write as _;
use serde_json::Value;

/// Why a value has no canonical form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanonError {
    /// A number with a fraction or exponent, given as written.
    NonIntegerNumber(String),
}

impl core::fmt::Display for CanonError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CanonError::NonIntegerNumber(n) => {
                write!(
                    f,
                    "number {n} is not an integer; send amounts as minor units or strings"
                )
            }
        }
    }
}

impl std::error::Error for CanonError {}

/// The canonical serialisation of `value`.
pub fn to_string(value: &Value) -> Result<String, CanonError> {
    let mut out = String::new();
    write(value, &mut out, false)?;
    Ok(out)
}

/// One spelling for a document somebody else wrote, fractions and all.
/// Members are sorted and strings respelled as in [`to_string`]; a number
/// that is not an integer keeps the digits its author wrote, so `1.50` and
/// `1.5` are different documents. That is too strict for comparing
/// values and right for noticing that a document changed.
pub fn foreign(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out, true).expect("as-written numbers are never refused");
    out
}

fn write(value: &Value, out: &mut String, as_written: bool) -> Result<(), CanonError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match integer(&n.to_string()) {
            Ok(whole) => out.push_str(&whole),
            Err(_) if as_written => out.push_str(&n.to_string()),
            Err(fraction) => return Err(fraction),
        },
        Value::String(s) => string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out, as_written)?;
            }
            out.push(']');
        }
        Value::Object(members) => {
            let mut sorted: Vec<(&String, &Value)> = members.iter().collect();
            sorted.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            out.push('{');
            for (i, (k, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(k, out);
                out.push(':');
                write(v, out, as_written)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Normalises an integer literal: no leading zeros, no `-0`, no `+`.
fn integer(text: &str) -> Result<String, CanonError> {
    let (neg, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CanonError::NonIntegerNumber(text.to_owned()));
    }
    let trimmed = digits.trim_start_matches('0');
    Ok(match (neg, trimmed.is_empty()) {
        (_, true) => "0".to_owned(),
        (true, false) => format!("-{trimmed}"),
        (false, false) => trimmed.to_owned(),
    })
}

/// Writes a string the way ECMAScript's `JSON.stringify` does, which is what
/// JCS mandates: only `"`, `\`, and control characters are escaped, using
/// the short escapes where they exist.
fn string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_foreign_document_keeps_its_fractions_as_written() {
        let a: Value = serde_json::from_str(r#"{ "max": 1.50, "min": 7e0, "n": 2 }"#).unwrap();
        assert_eq!(foreign(&a), r#"{"max":1.50,"min":7e+0,"n":2}"#);
        let reordered: Value = serde_json::from_str(r#"{"n":2,"min":7e0,"max":1.50}"#).unwrap();
        assert_eq!(foreign(&a), foreign(&reordered));
        let respelled: Value = serde_json::from_str(r#"{"n":2,"min":7e0,"max":1.5}"#).unwrap();
        assert_ne!(foreign(&a), foreign(&respelled));
        assert!(to_string(&a).is_err());
    }

    #[test]
    fn key_order_and_whitespace_do_not_matter() {
        let a: Value = serde_json::from_str(r#"{ "b": 1, "a": [true, null] }"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"a":[true,null],"b":1}"#).unwrap();
        assert_eq!(to_string(&a).unwrap(), to_string(&b).unwrap());
        assert_eq!(to_string(&a).unwrap(), r#"{"a":[true,null],"b":1}"#);
    }

    #[test]
    fn sorts_by_utf16_code_units_not_bytes() {
        // U+FB01 sorts after U+1F600's high surrogate (0xD83D) in UTF-16,
        // though its UTF-8 lead byte (0xEF) sorts before 0xF0. RFC 8785 §3.2.3.
        let v = json!({ "\u{fb01}": 1, "\u{1f600}": 2 });
        assert_eq!(to_string(&v).unwrap(), "{\"\u{1f600}\":2,\"\u{fb01}\":1}");
    }

    #[test]
    fn escapes_like_ecmascript() {
        let v = json!("a\"b\\c\n\u{1}é");
        assert_eq!(to_string(&v).unwrap(), "\"a\\\"b\\\\c\\n\\u0001é\"");
    }

    #[test]
    fn refuses_floats() {
        let v: Value = serde_json::from_str("[1.5]").unwrap();
        assert!(matches!(
            to_string(&v),
            Err(CanonError::NonIntegerNumber(_))
        ));
        let v: Value = serde_json::from_str("[1e3]").unwrap();
        assert!(to_string(&v).is_err());
    }

    #[test]
    fn keeps_integers_wider_than_a_double() {
        let v: Value = serde_json::from_str("[123456789012345678901234567890, -0]").unwrap();
        assert_eq!(to_string(&v).unwrap(), "[123456789012345678901234567890,0]");
    }

    #[test]
    fn control_characters_are_escaped_and_the_space_is_not() {
        assert_eq!(to_string(&json!("a\u{1f} b")).unwrap(), "\"a\\u001f b\"");
        let fraction = to_string(&serde_json::from_str("1.5").unwrap()).unwrap_err();
        assert!(
            fraction
                .to_string()
                .starts_with("number 1.5 is not an integer")
        );
    }
}
