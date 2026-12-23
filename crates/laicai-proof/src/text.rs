//! Reading JSON one way only.
//!
//! A pack comes from somebody the auditor does not trust, and two JSON
//! readers can disagree about the same bytes: which of two members with
//! one name counts, what half a surrogate pair is, how deep is too deep.
//! So the format allows less than JSON does. There are objects, lists,
//! strings and whole numbers; no name appears twice in an object; every
//! string is Unicode; and nothing nests deeper than [`DEEPEST`].

use serde_json::{Map, Value};

use crate::Refused;

/// How many objects and lists may stand inside one another.
const DEEPEST: usize = 16;

/// Reads a pack, a trust file, a claim or a document.
///
/// # Errors
///
/// If `text` is not JSON, or is JSON that could be read two ways.
pub fn read(text: &str) -> Result<Value, Refused> {
    let mut reader = Reader { text, at: 0 };
    let value = reader.value(0)?;
    reader.space();
    if reader.at == text.len() {
        Ok(value)
    } else {
        Err(reader.wrong("something follows the end"))
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn wrong(&self, what: &str) -> Refused {
        Refused::Unreadable(format!("{what}, at byte {}", self.at))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Steps over `wanted` and the space before it, if it is next.
    fn take(&mut self, wanted: u8) -> bool {
        self.space();
        let found = self.peek() == Some(wanted);
        self.at += usize::from(found);
        found
    }

    fn value(&mut self, depth: usize) -> Result<Value, Refused> {
        if depth > DEEPEST {
            return Err(self.wrong("this is nested too deeply"));
        }
        self.space();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.list(depth),
            Some(b'"') => self.string().map(Value::String),
            Some(b'0'..=b'9') => self.number(),
            _ => Err(self.wrong("expected an object, a list, text or a whole number")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, Refused> {
        self.at += 1;
        let mut members = Map::new();
        if self.take(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            self.space();
            let name = self.string()?;
            if !self.take(b':') {
                return Err(self.wrong("expected a colon"));
            }
            if members.contains_key(&name) {
                return Err(self.wrong(&format!("`{name}` is given twice in one object")));
            }
            let value = self.value(depth + 1)?;
            members.insert(name, value);
            if self.take(b'}') {
                return Ok(Value::Object(members));
            }
            if !self.take(b',') {
                return Err(self.wrong("expected a comma or the end of an object"));
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Value, Refused> {
        self.at += 1;
        let mut items = Vec::new();
        if self.take(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if self.take(b']') {
                return Ok(Value::Array(items));
            }
            if !self.take(b',') {
                return Err(self.wrong("expected a comma or the end of a list"));
            }
        }
    }

    /// Finds where a string ends and leaves its escapes to `serde_json`,
    /// which refuses control characters and halves of surrogate pairs.
    fn string(&mut self) -> Result<String, Refused> {
        if self.peek() != Some(b'"') {
            return Err(self.wrong("expected text in quotes"));
        }
        let mut end = self.at + 1;
        loop {
            match self.text.as_bytes().get(end) {
                None => return Err(self.wrong("text without an end")),
                Some(b'"') => break,
                Some(b'\\') => end += 2,
                Some(_) => end += 1,
            }
        }
        let string = serde_json::from_str(&self.text[self.at..=end])
            .map_err(|_| self.wrong("text that is not Unicode"))?;
        self.at = end + 1;
        Ok(string)
    }

    fn number(&mut self) -> Result<Value, Refused> {
        let digits = self.text[self.at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap_or_default();
        if digits.len() > 1 && digits.starts_with('0') {
            return Err(self.wrong("a number that starts with a zero"));
        }
        let number: u64 = digits
            .parse()
            .map_err(|_| self.wrong("a number too large to be one of ours"))?;
        self.at += digits.len();
        Ok(Value::from(number))
    }
}

/// The most characters of somebody else's text that are shown at once.
const SHOWN: usize = 160;

/// Text from a file somebody else wrote, fit for a terminal. What would
/// move the cursor, turn the line around or not be seen is spelled out; a
/// run of blanks is one space, so that nothing can be pushed to the start
/// of a line; and a long text is cut.
#[must_use]
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for (shown, c) in text.chars().enumerate() {
        if shown == SHOWN {
            out.push('…');
            break;
        }
        let unseen = matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
        if c.is_control() || unseen {
            out.extend(c.escape_unicode());
        } else if !c.is_whitespace() {
            out.push(c);
        } else if !blank {
            out.push(' ');
        }
        blank = c.is_whitespace() && !c.is_control();
    }
    out
}
