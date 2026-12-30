//! Whose account a notice says it is.
//!
//! A forged call names the holding and gives another account. Forgers who
//! want the money to arrive write the true name of that account beside it,
//! since banks in Europe compare the two before they pay. So the name a
//! notice gives the holder is held against the name of the holding on file
//! ([`laicai_lens::names`]), and the reviewers see both.
//!
//! It is found by the word before it, in German or English, and read to
//! the end of its line or sentence or to the account. A notice that says
//! it in another way says nothing here.

use laicai_lens::names::{Likeness, compare};

/// What stands before the name, in small letters.
const LABELS: [&str; 12] = [
    "kontoinhaberin",
    "kontoinhaber",
    "zahlungsempf\u{e4}ngerin",
    "zahlungsempf\u{e4}nger",
    "zahlungsempfaenger",
    "beg\u{fc}nstigter",
    "beguenstigter",
    "account holder",
    "account name",
    "account owner",
    "beneficiary name",
    "beneficiary",
];

/// What a name ends before, in small letters.
const ENDS: [&str; 9] = [
    "iban",
    "bic",
    "swift",
    "konto",
    "kontonummer",
    "account",
    "bank",
    "bei der",
    "zahlbar",
];

/// The most characters of a name that are kept.
const LONGEST: usize = 70;

/// The names `text` gives the holders of accounts, each once.
pub fn named(text: &str) -> Vec<String> {
    let lower = same_length(text);
    let mut found: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some((start, label)) = next_label(&lower, at) {
        at = start + label.len();
        let Some(rest) = text[at..].trim_start_matches([' ', '\t']).strip_prefix(':') else {
            continue;
        };
        let from = text.len() - rest.len();
        let name = name(rest, &lower[from..]);
        if name.chars().any(char::is_alphanumeric) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// How the name of a holder fits the name on file, in a word.
pub fn fits(says: &str, on_file: &str) -> &'static str {
    match compare(says, on_file) {
        Likeness::Same => "same",
        Likeness::Close(_) => "close",
        Likeness::Different => "different",
    }
}

/// `text` in small letters with every letter where it was. One whose small
/// form is longer or shorter is left as it is.
fn same_length(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut small = c.to_lowercase();
            match (small.next(), small.next()) {
                (Some(s), None) if s.len_utf8() == c.len_utf8() => s,
                _ => c,
            }
        })
        .collect()
}

/// The first label at or after `at` that is a word of its own, the longest
/// where one begins with another.
fn next_label(lower: &str, at: usize) -> Option<(usize, &'static str)> {
    let all = LABELS.iter().filter_map(|label| {
        let start = at + lower[at..].find(label)?;
        Some((start, *label))
    });
    all.min_by_key(|(start, label)| (*start, usize::MAX - label.len()))
}

/// The name `rest` begins with, `lower` being the same in small letters.
fn name(rest: &str, lower: &str) -> String {
    let before = rest.len() - rest.trim_start().len();
    let line = rest[before..].find(['\n', '\r', ';', '|']);
    let mut end = line.map_or(rest.len(), |line| before + line);
    for word in ENDS {
        let apart = |at: &usize| {
            let last = lower[..*at].chars().next_back();
            let next = lower[at + word.len()..].chars().next();
            let alone = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            *at > before && alone(last) && alone(next)
        };
        let mut all = lower.match_indices(word).map(|(at, _)| at);
        end = end.min(all.find(apart).unwrap_or(end));
    }
    // A full stop ends the sentence after a word, and not after "Dr" or a
    // letter of "S.A.".
    let stop = rest[..end].match_indices(". ").map(|(at, _)| at);
    let stop = stop.into_iter().find(|at| {
        let word = rest[..*at].rsplit([' ', '.']).next().unwrap_or("");
        let capitals = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
        capitals || word.chars().count() >= 4
    });
    let name = &rest[before..stop.unwrap_or(end).max(before)];
    let name = name.trim_matches(|c: char| c.is_whitespace() || ",.-(".contains(c));
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holder_is_found_by_the_word_before_the_name() {
        for (text, name) in [
            (
                "Zahlbar bis 15.05.2026.\nKontoinhaber: Kiefernweg GmbH & Co. KG\nIBAN DE89",
                "Kiefernweg GmbH & Co. KG",
            ),
            (
                "Beneficiary: Dr. A. Moor S.A., IBAN GB82 WEST 1234",
                "Dr. A. Moor S.A",
            ),
            (
                "Zahlungsempf\u{c4}nger : M\u{fc}ller Bau, zahlbar sofort",
                "M\u{fc}ller Bau",
            ),
            ("Account name: Fund III. Please pay at once.", "Fund III"),
            ("Beneficiary: Kontor Nord AG. Thank you", "Kontor Nord AG"),
        ] {
            assert_eq!(named(text), [name], "{text}");
        }
        assert_eq!(
            named("Der Kontoinhaber zahlt. Beneficiary:\n; x"),
            Vec::<String>::new()
        );
        let two = named("Beneficiary: A Ltd; Account holder: B Ltd; Beneficiary: A Ltd");
        assert_eq!(two, ["A Ltd", "B Ltd"]);
        assert_eq!(
            named(&format!("Beneficiary: {}", "x".repeat(999)))[0].len(),
            70
        );
        // Letters whose small form is longer do not move the others.
        assert_eq!(named("\u{130}\u{130} Beneficiary: Moor Ltd"), ["Moor Ltd"]);
    }
}
