//! Whose account a notice says it is.
//!
//! A forged call names the holding and gives another account. Forgers who
//! want the money to arrive write the true name of that account beside it,
//! since banks in Europe compare the two before they pay. So the name a
//! notice gives the holder is held against the name of the holding on file
//! ([`laicai_lens::names`]), and the reviewers see both.
//!
//! It is found by the word before it, in German or English, and read to
//! the end of its line or to the account that follows. A notice that says
//! it in another way says nothing here. Where a name ends in the middle of
//! a line is not guessed: `Kiefernweg Fonds III Bank Services Ltd` is not
//! the fund with a bank behind it. So what goes on after the right name is
//! shown with it, and told apart from the right name alone.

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

/// What an account is announced with, in small letters. A name ends before
/// one of these if an account number does follow.
const FIELDS: [&str; 5] = ["iban", "bic", "konto", "kontonummer", "account"];

/// The most characters of a name that are kept.
const LONGEST: usize = 70;

/// How much of the text behind a label is read, in bytes.
const READ: usize = 400;

/// What stands where a name was cut off.
const CUT: char = '\u{2026}';

/// The most names that are taken from one text.
pub const MOST: usize = 8;

/// The names `text` gives the holders of accounts, each once. Of more than
/// [`MOST`] there is one more, for the caller to see that there are.
pub fn named(text: &str) -> Vec<String> {
    let lower = same_length(text);
    let mut labels: Vec<(usize, usize)> = LABELS
        .iter()
        .flat_map(|label| lower.match_indices(label))
        .map(|(at, label)| (at, at + label.len()))
        .collect();
    // Of two that begin together the longer one, which has the colon.
    labels.sort_unstable();
    let mut found: Vec<String> = Vec::new();
    for (_, end) in labels {
        let Some(rest) = text[end..]
            .trim_start_matches([' ', '\t'])
            .strip_prefix(':')
        else {
            continue;
        };
        // Blanks count for nothing, or enough of them would push what comes
        // after the name out of sight.
        let from = text.len() - rest.trim_start().len();
        let until = (from..=text.len().min(from + READ)).rev();
        let until = until.into_iter().find(|at| text.is_char_boundary(*at));
        let until = until.unwrap_or(from);
        let name = name(&text[from..until], &lower[from..until], until < text.len());
        if name.chars().any(char::is_alphanumeric) && !found.contains(&name) {
            found.push(name);
            if found.len() > MOST {
                break;
            }
        }
    }
    found
}

/// How the name of a holder fits the name on file, in a word or three.
pub fn fits(says: &str, on_file: &str) -> &'static str {
    match compare(says, on_file) {
        // Something was cut off, and nobody knows what.
        Likeness::Same if says.ends_with(CUT) => "the same and more",
        Likeness::Same => "same",
        _ if goes_on(says, on_file) => "the same and more",
        Likeness::Close(_) => "close",
        Likeness::Different => "different",
    }
}

/// Whether `says` begins with the name on file and has other words after.
fn goes_on(says: &str, on_file: &str) -> bool {
    let ends = says.char_indices().filter(|(_, c)| !c.is_alphanumeric());
    ends.map(|(at, _)| &says[..at])
        .any(|first| compare(first, on_file) == Likeness::Same)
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

/// The name `rest` begins with, `lower` being the same in small letters.
/// `more` text comes after it.
fn name(rest: &str, lower: &str, more: bool) -> String {
    let line = rest.find(['\n', '\r', ';', '|']);
    let mut end = line.unwrap_or(rest.len());
    for word in FIELDS {
        let announces = |at: &usize| {
            let last = lower[..*at].chars().next_back();
            last.is_none_or(|c| !c.is_alphanumeric()) && number_follows(&lower[at + word.len()..])
        };
        let mut all = lower[..end].match_indices(word).map(|(at, _)| at);
        end = all.find(announces).unwrap_or(end);
    }
    let name = rest[..end].trim_matches(|c: char| c.is_whitespace() || ",.-(".contains(c));
    let mut kept: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST)
        .collect();
    if kept.len() < name.len() || more && end == rest.len() {
        kept.push(CUT);
    }
    kept
}

/// Whether an account number comes next: after a colon, or two letters and
/// two digits, or five digits.
fn number_follows(lower: &str) -> bool {
    let next = lower.trim_start_matches([' ', '\t', '.']);
    if lower.starts_with(char::is_alphanumeric) {
        return false;
    }
    if next.starts_with(':') {
        return true;
    }
    let bytes = next.as_bytes();
    let digits = |from: usize, count: usize| {
        let some = bytes.get(from..from + count);
        some.is_some_and(|some| some.iter().all(u8::is_ascii_digit))
    };
    let letters = bytes.get(..2);
    let letters = letters.is_some_and(|two| two.iter().all(u8::is_ascii_lowercase));
    letters && digits(2, 2) || digits(0, 5)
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
                "Zahlungsempf\u{c4}nger : M\u{fc}ller Bau, Konto: 12",
                "M\u{fc}ller Bau",
            ),
            ("Account name: Fund III, account 7654321", "Fund III"),
            ("Beneficiary: Kontor Nord AG", "Kontor Nord AG"),
            ("Kontoinhaber: Deutsche Bank AG", "Deutsche Bank AG"),
            ("Beneficiary name: Berlin Bank Fund", "Berlin Bank Fund"),
        ] {
            assert_eq!(named(text), [name], "{text}");
        }
        assert_eq!(
            named("Der Kontoinhaber zahlt. Beneficiary:\n; x"),
            Vec::<String>::new()
        );
        let two = named("Beneficiary: A Ltd; Account holder: B Ltd; Beneficiary: A Ltd");
        assert_eq!(two, ["A Ltd", "B Ltd"]);
        let long = &named(&format!("Beneficiary: {}", "x".repeat(999)))[0];
        assert_eq!(
            (long.chars().count(), long.ends_with('\u{2026}')),
            (71, true)
        );
        // Letters whose small form is longer do not move the others.
        assert_eq!(named("\u{130}\u{130} Beneficiary: Moor Ltd"), ["Moor Ltd"]);
    }

    #[test]
    fn what_goes_on_after_the_right_name_is_not_the_right_name() {
        let on_file = "Kiefernweg Buyout Fonds III";
        for (more, said) in [
            ("", "same"),
            (" GmbH & Co. KG", "same"),
            (", IBAN DE89 3704", "same"),
            (" Bank Services Ltd", "the same and more"),
            (" Konto Nordlicht GmbH", "the same and more"),
            (" IBAN Services Ltd", "the same and more"),
            (". Zahlbar sofort", "the same and more"),
            (" II", "the same and more"),
        ] {
            let names = named(&format!("Kontoinhaber: {on_file}{more}"));
            assert_eq!(fits(&names[0], on_file), said, "{names:?}");
        }
        // Not where blanks or its length push the rest out of sight either.
        let blanks = " ".repeat(500);
        for text in [
            format!("Kontoinhaber:{blanks}{on_file} Bank Services Ltd"),
            format!("Kontoinhaber: {on_file}{blanks}Bank Services Ltd"),
        ] {
            assert_eq!(fits(&named(&text)[0], on_file), "the same and more");
        }
        let long = "Fonds ".repeat(11) + "Nord";
        let says = &named(&format!("Kontoinhaber: {long} Bank Services Ltd"))[0];
        assert_eq!((long.len(), fits(says, &long)), (70, "the same and more"));
        assert_eq!(fits("Kiefernweg Buyout Fond III", on_file), "close");
        assert_eq!(fits("Nordlicht GmbH", on_file), "different");
    }

    #[test]
    fn a_text_of_nothing_but_labels_is_read_once() {
        let lines = (0..50_000).map(|n| format!("beneficiary:{n}"));
        let text = lines.collect::<Vec<_>>().join("\n");
        assert_eq!(named(&text).len(), MOST + 1);
        let began = std::time::Instant::now();
        assert_eq!(named(&"beneficiary:x\n".repeat(50_000)), ["x"]);
        assert!(began.elapsed().as_secs() < 5);
    }
}
