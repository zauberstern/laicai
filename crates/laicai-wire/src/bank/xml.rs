//! The little of XML that a bank's statement needs: elements that open and
//! close in order, their attributes, and the text of those that hold no
//! others.
//!
//! It follows nothing. A file that declares a document type, where XML
//! keeps its entities and its references to other files, is refused.
//! Text is given as it stands in the file, so whoever takes a value sees
//! whether an entity or a comment is in it.

use super::{NOT_ONE, Unread};

/// Deeper than any statement goes. A file nested deeper is something else.
const DEEPEST: usize = 64;

/// More attributes than any element has. Each is held against those before
/// it, so without a bound a small file could take a long time.
const MOST_ATTRIBUTES: usize = 64;

/// What the walk meets.
pub(super) enum Event<'a, 'w> {
    /// An element opens. The names of all that are open end with its own,
    /// without their namespaces' prefixes.
    Open {
        path: &'w [&'a str],
        /// The name as written, prefix and all.
        name: &'a str,
        attributes: &'w [(&'a str, &'a str)],
    },
    /// An element closes, and this is its text if it held no other.
    Close { path: &'w [&'a str], text: &'a str },
}

/// Walks `text` from its first element to the end of it, and hands every
/// opening and closing to `see`.
pub(super) fn walk<'a>(
    text: &'a str,
    mut see: impl FnMut(Event<'a, '_>) -> Result<(), Unread>,
) -> Result<(), Unread> {
    let mut left = text;
    let mut names: Vec<&str> = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut rooted = false;
    // Whether the last tag opened, so that the text after it is its value.
    let mut leaf = false;
    while let Some((ahead, tag, after)) = next(left)? {
        left = after;
        let (name, text) = match tag {
            Tag::Open {
                name,
                attributes,
                empty,
            } => {
                if path.len() == DEEPEST || (path.is_empty() && rooted) {
                    return Err(NOT_ONE);
                }
                rooted = true;
                names.push(name);
                path.push(local(name));
                see(Event::Open {
                    path: &path,
                    name,
                    attributes: &attributes,
                })?;
                leaf = true;
                if !empty {
                    continue;
                }
                (name, "")
            }
            Tag::Close(name) => (name, if leaf { ahead } else { "" }),
        };
        if names.pop() != Some(name) {
            return Err(NOT_ONE);
        }
        leaf = false;
        see(Event::Close { path: &path, text })?;
        path.pop();
    }
    // A file cut short leaves something open.
    if rooted && path.is_empty() {
        Ok(())
    } else {
        Err(NOT_ONE)
    }
}

/// One element that has opened or closed.
enum Tag<'a> {
    Open {
        name: &'a str,
        attributes: Vec<(&'a str, &'a str)>,
        /// `<a/>`: it closes where it opens.
        empty: bool,
    },
    Close(&'a str),
}

/// A name without its namespace's prefix.
fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

/// The next tag of `text`, with the text ahead of it and what is left
/// after it. Comments, instructions and unparsed text count as text.
#[allow(clippy::type_complexity)]
fn next(text: &str) -> Result<Option<(&str, Tag<'_>, &str)>, Unread> {
    let mut at = 0;
    loop {
        let Some(found) = text[at..].find('<') else {
            return if text[at..].trim().is_empty() {
                Ok(None)
            } else {
                Err(NOT_ONE)
            };
        };
        at += found;
        let rest = &text[at..];
        let past = |opens: usize, closes: &str| {
            let end = rest[opens..].find(closes).ok_or(NOT_ONE)?;
            Ok::<_, Unread>(opens + end + closes.len())
        };
        at += if rest.starts_with("<!--") {
            past(4, "-->")?
        } else if rest.starts_with("<![CDATA[") {
            past(9, "]]>")?
        } else if rest.starts_with("<?") {
            past(2, "?>")?
        } else if rest.starts_with("<!") {
            return Err("it declares a document type of its own, which laicai does not follow");
        } else {
            let (tag, len) = tag(rest)?;
            return Ok(Some((&text[..at], tag, &rest[len..])));
        };
    }
}

/// The tag `rest` begins with, and its length.
fn tag(rest: &str) -> Result<(Tag<'_>, usize), Unread> {
    let named = |text: &str| {
        text.bytes()
            .take_while(|b| !b.is_ascii_whitespace() && !b"<>/='\"".contains(b))
            .count()
    };
    if let Some(closing) = rest.strip_prefix("</") {
        let end = closing.find('>').ok_or(NOT_ONE)?;
        let name = closing[..end].trim_end();
        return if name.is_empty() || named(name) != name.len() {
            Err(NOT_ONE)
        } else {
            Ok((Tag::Close(name), end + 3))
        };
    }
    let mut left = &rest[1..];
    let (name, after) = left.split_at(named(left));
    if name.is_empty() {
        return Err(NOT_ONE);
    }
    left = after;
    let mut attributes: Vec<(&str, &str)> = Vec::new();
    loop {
        let trimmed = left.trim_start();
        let empty = trimmed.starts_with("/>");
        if empty || trimmed.starts_with('>') {
            let len = rest.len() - trimmed.len() + 1 + usize::from(empty);
            let tag = Tag::Open {
                name,
                attributes,
                empty,
            };
            return Ok((tag, len));
        }
        let (key, after) = trimmed.split_at(named(trimmed));
        let value = after
            .trim_start()
            .strip_prefix('=')
            .ok_or(NOT_ONE)?
            .trim_start();
        let quote = value
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
            .ok_or(NOT_ONE)?;
        let (value, after) = value[1..].split_once(quote).ok_or(NOT_ONE)?;
        if attributes.len() == MOST_ATTRIBUTES {
            return Err(NOT_ONE);
        }
        if key.is_empty() || trimmed.len() == left.len() || attributes.iter().any(|a| a.0 == key) {
            return Err(NOT_ONE);
        }
        attributes.push((key, value));
        left = after;
    }
}
