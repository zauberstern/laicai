//! Whether two names are of the same somebody.
//!
//! A notice is signed `Aldergate Partners GmbH & Co. KG`, the bank writes
//! `ALDERGATE PARTNERS GMBH`, and whoever wants the money to go elsewhere
//! writes `Aldergate Partner`. [`compare`] says which of three it is, as a
//! European bank has had to since October 2025 before it sends a euro
//! payment: the same, close, or not.
//!
//! It is done in whole steps that can be told to the person who has to
//! decide. Names are put in small letters without accents, marks and legal
//! forms, and what is left is compared word by word: words in any order,
//! an initial for a word that begins with it, and the letters that have to
//! be put in, left out, changed or swapped with their neighbour.

/// How two names compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Likeness {
    /// The same words, whatever the case, accents, marks and legal form.
    Same,
    /// So many letters or words apart, few enough to be a slip.
    Close(usize),
    /// Two names, or one that has nothing to compare.
    Different,
}

/// Words that say what kind of body it is and not which. They count only
/// when everything else is the same or one of the names has none.
const FORMS: &[&str] = &[
    "ab",
    "ag",
    "as",
    "bv",
    "co",
    "company",
    "corp",
    "corporation",
    "eg",
    "ek",
    "ev",
    "gbr",
    "gmbh",
    "inc",
    "incorporated",
    "kg",
    "kgaa",
    "limited",
    "llc",
    "llp",
    "lp",
    "ltd",
    "mbh",
    "nv",
    "ohg",
    "oy",
    "plc",
    "pte",
    "pty",
    "sa",
    "sarl",
    "sas",
    "sca",
    "scs",
    "se",
    "sicav",
    "spa",
    "srl",
    "ug",
    "und",
    "and",
    "the",
];

/// The words of a name in small letters without accents, legal forms and
/// marks. A name of nothing but legal forms keeps them.
pub fn words(name: &str) -> Vec<String> {
    let mark = |c: char| !c.is_alphanumeric() && !matches!(c, '.' | '\'' | '\u{2019}');
    let mut words = Vec::new();
    for word in name.split(mark) {
        // `S.A.` is one word and `M.Berger` is two.
        let parts: Vec<String> = word
            .split('.')
            .map(small)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.iter().all(|p| p.chars().count() == 1) {
            words.push(parts.concat());
        } else {
            words.extend(parts);
        }
    }
    words.retain(|w| !w.is_empty());
    let meant = |w: &&String| !FORMS.contains(&w.as_str());
    if words.iter().any(|w| meant(&w)) {
        words.retain(|w| meant(&w));
    }
    words
}

fn small(word: &str) -> String {
    let mut written = String::new();
    let letters = word.chars().filter(|c| c.is_alphanumeric());
    for c in letters.flat_map(char::to_lowercase) {
        plain(c, &mut written);
    }
    written
}

/// Writes a small letter as a bank without accents would.
fn plain(c: char, word: &mut String) {
    let written = match c {
        'ä' | 'æ' => "ae",
        'ö' | 'ø' | 'œ' => "oe",
        'ü' => "ue",
        'ß' => "ss",
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'ğ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => "i",
        'ł' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ő' => "o",
        'ř' => "r",
        'ś' | 'š' | 'ş' | 'ș' => "s",
        'ť' | 'ț' | 'ţ' => "t",
        'ù' | 'ú' | 'û' | 'ū' | 'ű' | 'ů' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        // The dot that lower case takes from a capital İ.
        '\u{307}' => "",
        other => {
            word.push(other);
            return;
        }
    };
    word.push_str(written);
}

/// How many letters have to be put in, left out, changed or swapped with
/// their neighbour to make one word the other. More than `most` is `None`.
pub fn apart(one: &str, other: &str, most: usize) -> Option<usize> {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    if one.len().abs_diff(other.len()) > most {
        return None;
    }
    let mut before = vec![0; other.len() + 1];
    let mut last: Vec<usize> = (0..=other.len()).collect();
    for (i, a) in one.iter().enumerate() {
        let mut row = Vec::with_capacity(last.len());
        row.push(i + 1);
        for (j, b) in other.iter().enumerate() {
            let mut fewest = (last[j] + usize::from(a != b))
                .min(last[j + 1] + 1)
                .min(row[j] + 1);
            if i > 0 && j > 0 && *a == other[j - 1] && one[i - 1] == *b {
                fewest = fewest.min(before[j - 1] + 1);
            }
            row.push(fewest);
        }
        before = std::mem::replace(&mut last, row);
    }
    last.last().copied().filter(|d| *d <= most)
}

/// The most slips two names may have between them.
const SLIPS: usize = 2;

/// Compares two names. A slip is a letter in a word of four or more, up to
/// two of them in one of eight or more; an initial for a word; or a word
/// that the other does not have where two others agree. With more than two
/// slips, or no word in common but for them, the names are different.
pub fn compare(one: &str, other: &str) -> Likeness {
    let (mut one, mut other) = (words(one), words(other));
    if one.is_empty() || other.is_empty() {
        return Likeness::Different;
    }
    if one.concat() == other.concat() {
        return Likeness::Same;
    }
    let mut agree = 0;
    one.retain(|word| match other.iter().position(|w| w == word) {
        Some(at) => {
            other.remove(at);
            agree += 1;
            false
        }
        None => true,
    });
    let mut slips = 0;
    let mut known = agree;
    // The nearest two first, so that no word takes another's partner.
    while let Some((slip, letters, a, b)) = nearest(&one, &other) {
        one.remove(a);
        other.remove(b);
        slips += slip;
        agree += 1;
        known += usize::from(letters);
    }
    let alone = one.len() + other.len();
    if alone > 0 && agree < 2 {
        return Likeness::Different;
    }
    slips += alone;
    match slips {
        _ if known == 0 || slips > SLIPS => Likeness::Different,
        0 => Likeness::Same,
        _ => Likeness::Close(slips),
    }
}

/// The two words that are the fewest slips apart, if any two are near
/// enough: how many, whether they are letters of a word and not an initial,
/// and where the two are.
fn nearest(one: &[String], other: &[String]) -> Option<(usize, bool, usize, usize)> {
    let near = |a: &String, b: &String| {
        let (short, long) = (a.chars().count(), b.chars().count());
        let (short, long) = (short.min(long), short.max(long));
        if short == 1 && long > 1 {
            return (a.chars().next() == b.chars().next()).then_some((1, false));
        }
        let most = match short {
            0..4 => return None,
            4..8 => 1,
            _ => 2,
        };
        apart(a, b, most).map(|letters| (letters, true))
    };
    let all = one.iter().enumerate().flat_map(|(i, a)| {
        let near = move |(j, b)| near(a, b).map(|(slips, letters)| (slips, letters, i, j));
        other.iter().enumerate().filter_map(near)
    });
    all.min_by_key(|(slips, letters, ..)| (*slips, !*letters))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_however_a_bank_writes_it() {
        for (one, other) in [
            ("Aldergate Partners GmbH & Co. KG", "ALDERGATE PARTNERS"),
            ("Müller, Jörg", "JOERG MUELLER"),
            ("Société Générale S.A.", "SOCIETE GENERALE SA"),
            ("O'Neill Trust", "ONEILL TRUST"),
            ("Blue Harbour", "BLUEHARBOUR LTD"),
            ("Stiftung", "STIFTUNG AG"),
        ] {
            assert_eq!(compare(one, other), Likeness::Same, "{one} / {other}");
            assert_eq!(compare(other, one), Likeness::Same, "{other} / {one}");
        }
    }

    #[test]
    fn a_slip_is_counted_and_more_than_two_are_another_name() {
        for (one, other, likeness) in [
            (
                "Aldergate Partners",
                "Aldergate Partner",
                Likeness::Close(1),
            ),
            (
                "Aldergate Partners",
                "Aldregate Partners",
                Likeness::Close(1),
            ),
            ("M. Berger", "Martina Berger", Likeness::Close(1)),
            ("Berger Martina Eva", "Martina Berger", Likeness::Close(1)),
            (
                "Aldergate Partners",
                "Aldergate Capital",
                Likeness::Different,
            ),
            ("Aldergate Partners", "Aldergate", Likeness::Different),
            ("Berg", "Burk", Likeness::Different),
            ("Kai", "Kay", Likeness::Different),
            ("A. B.", "Anna Berg", Likeness::Different),
            ("", "Anna", Likeness::Different),
            ("!!", "??", Likeness::Different),
        ] {
            assert_eq!(compare(one, other), likeness, "{one} / {other}");
            assert_eq!(compare(other, one), likeness, "{other} / {one}");
        }
    }

    #[test]
    fn letters_apart_are_counted() {
        for (one, other, most, letters) in [
            ("abcd", "abcd", 0, Some(0)),
            ("abcd", "abdc", 1, Some(1)),
            ("abcd", "abd", 1, Some(1)),
            ("abcd", "xbcy", 2, Some(2)),
            ("abcd", "xbcy", 1, None),
            ("", "abc", 3, Some(3)),
            ("", "abc", 2, None),
        ] {
            assert_eq!(apart(one, other, most), letters, "{one} / {other}");
        }
    }
}
