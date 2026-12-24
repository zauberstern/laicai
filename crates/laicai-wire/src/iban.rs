//! Bank details as a notice writes them: IBANs.
//!
//! A capital call says where to pay, and a forged one says somewhere
//! else. The office file keeps the accounts each private holding is paid
//! into; this module finds the accounts a notice names, so that the two
//! can be compared. It reads one form, the IBAN, with its check digits
//! (ISO 13616: the number, its first four characters moved to the end and
//! letters counted from ten, leaves one when divided by 97) and the
//! length its country gives it.
//!
//! A person reads `GB82-WEST-1234…`, `gb82 west 1234…` and a number
//! broken over two lines as the account they are, so this does too: the
//! text is searched with everything but its letters and digits taken
//! out, and in capitals. That finds, about once in a hundred notices, an
//! account that is not there. It is timid in the direction that costs a
//! second pair of eyes and no money: an account nobody meant, and the
//! word IBAN with no account after it, both count against the notice.

/// How long an IBAN is in each country that has them.
const LENGTHS: [(&[u8; 2], usize); 80] = [
    (b"AD", 24),
    (b"AE", 23),
    (b"AL", 28),
    (b"AT", 20),
    (b"AZ", 28),
    (b"BA", 20),
    (b"BE", 16),
    (b"BG", 22),
    (b"BH", 22),
    (b"BR", 29),
    (b"BY", 28),
    (b"CH", 21),
    (b"CR", 22),
    (b"CY", 28),
    (b"CZ", 24),
    (b"DE", 22),
    (b"DK", 18),
    (b"DO", 28),
    (b"EE", 20),
    (b"EG", 29),
    (b"ES", 24),
    (b"FI", 18),
    (b"FO", 18),
    (b"FR", 27),
    (b"GB", 22),
    (b"GE", 22),
    (b"GI", 23),
    (b"GL", 18),
    (b"GR", 27),
    (b"GT", 28),
    (b"HR", 21),
    (b"HU", 28),
    (b"IE", 22),
    (b"IL", 23),
    (b"IQ", 23),
    (b"IS", 26),
    (b"IT", 27),
    (b"JO", 30),
    (b"KW", 30),
    (b"KZ", 20),
    (b"LB", 28),
    (b"LC", 32),
    (b"LI", 21),
    (b"LT", 20),
    (b"LU", 20),
    (b"LV", 21),
    (b"MC", 27),
    (b"MD", 24),
    (b"ME", 22),
    (b"MK", 19),
    (b"MR", 27),
    (b"MT", 31),
    (b"MU", 30),
    (b"NL", 18),
    (b"NO", 15),
    (b"PK", 24),
    (b"PL", 28),
    (b"PS", 29),
    (b"PT", 25),
    (b"QA", 29),
    (b"RO", 24),
    (b"RS", 22),
    (b"SA", 24),
    (b"SC", 31),
    (b"SE", 24),
    (b"SI", 19),
    (b"SK", 24),
    (b"SM", 27),
    (b"ST", 25),
    (b"SV", 28),
    (b"TL", 23),
    (b"TN", 24),
    (b"TR", 26),
    (b"UA", 29),
    (b"VA", 22),
    (b"VG", 24),
    (b"XK", 20),
    (b"LY", 25),
    (b"SD", 18),
    (b"BI", 27),
];

/// What a text says about where to pay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Every IBAN whose check digits hold, without spaces, each once.
    pub valid: Vec<String>,
    /// How often the word IBAN stands with no such account after it.
    pub doubtful: usize,
}

/// `written` as an IBAN without its spaces, if it is one.
pub fn normal(written: &str) -> Option<String> {
    let compact: String = written.chars().filter(|c| *c != ' ').collect();
    (starts(compact.as_bytes()) == Some(compact.len())).then_some(compact)
}

/// The length of the IBAN `squeezed` begins with, if it begins with one:
/// a country, two digits, as many characters as the country says, and
/// check digits that hold.
fn starts(squeezed: &[u8]) -> Option<usize> {
    let country = squeezed.get(..2)?;
    let (_, len) = LENGTHS
        .iter()
        .find(|(code, _)| code.as_slice() == country)?;
    let iban = squeezed.get(..*len)?;
    let shaped = iban[2..4].iter().all(u8::is_ascii_digit)
        && iban[4..]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !shaped {
        return None;
    }
    let mut rest = 0u32;
    for byte in iban[4..].iter().chain(&iban[..4]) {
        rest = if byte.is_ascii_digit() {
            (rest * 10 + u32::from(byte - b'0')) % 97
        } else {
            (rest * 100 + u32::from(byte - b'A') + 10) % 97
        };
    }
    (rest == 1).then_some(*len)
}

/// Every account `text` names, however it spaces or cases it.
pub fn found(text: &str) -> Found {
    let squeezed: Vec<u8> = text
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_uppercase())
        .collect();
    let mut out = Found::default();
    let mut at = 0;
    while at < squeezed.len() {
        let announced = squeezed[at..].starts_with(b"IBAN");
        let from = at + if announced { 4 } else { 0 };
        if let Some(len) = starts(&squeezed[from.min(squeezed.len())..]) {
            let iban = String::from_utf8_lossy(&squeezed[from..from + len]).into_owned();
            if !out.valid.contains(&iban) {
                out.valid.push(iban);
            }
            at = from + len;
        } else {
            out.doubtful += usize::from(announced);
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON_FILE: &str = "DE89370400440532013000";
    const OTHER: &str = "GB82WEST12345698765432";

    #[test]
    fn an_iban_is_known_by_its_country_its_length_and_its_check_digits() {
        assert_eq!(
            normal("DE89 3704 0044 0532 0130 00").as_deref(),
            Some(ON_FILE)
        );
        assert_eq!(normal(OTHER).as_deref(), Some(OTHER));
        // One digit off, too short, too long, in small letters, from
        // nowhere.
        assert_eq!(normal("DE89 3704 0044 0532 0130 01"), None);
        assert_eq!(normal("DE89 3704"), None);
        assert_eq!(normal("DE89 3704 0044 0532 0130 000"), None);
        assert_eq!(normal("de89370400440532013000"), None);
        assert_eq!(normal("ZZ89370400440532013000"), None);
    }

    #[test]
    fn a_notice_is_searched_for_every_account_it_names() {
        let text = "Bitte überweisen Sie auf IBAN DE89 3704 0044 0532 0130 00 BIC COBADEFFXXX, \
                    alternativ GB82WEST12345698765432. Nochmals: DE89370400440532013000.";
        let both = found(text);
        assert_eq!(both.valid, [ON_FILE, OTHER]);
        assert_eq!(both.doubtful, 0);
        // An ISIN, an amount and a reference are none of them.
        let none = found("Dividende DE000RHW0017 EUR 330,00, Ref AB12, Konto DE12");
        assert_eq!(none, Found::default());
    }

    #[test]
    fn an_account_is_found_however_it_is_written() {
        for written in [
            "GB82-WEST-1234-5698-7654-32",
            "GB82  WEST\t1234 5698 7654 32",
            "GB82\u{a0}WEST\u{a0}1234\u{a0}5698\u{a0}7654\u{a0}32",
            "GB82 WEST 1234\n5698 7654 32",
            "gb82 west 1234 5698 7654 32",
            "GB82 West 1234 5698 7654 32",
            "GB82WEST 1234 5698 7654 32",
            "GB 82 WEST 1234 5698 7654 32",
            "IBANGB82WEST12345698765432",
            "GB82.WEST.1234.5698.7654.32",
        ] {
            let text = format!("Zahlbar auf IBAN DE89 3704 0044 0532 0130 00, neu: {written}.");
            assert_eq!(found(&text).valid, [ON_FILE, OTHER], "{written}");
        }
    }

    #[test]
    fn the_word_with_no_account_after_it_counts_against_the_notice() {
        let off = found("IBAN DE89 3704 0044 0532 0130 99, Kapitalabruf");
        assert_eq!((off.valid.len(), off.doubtful), (0, 1));
        let unsaid = found("IBAN: wie telefonisch besprochen. IBAN DE89 3704 0044 0532 0130 00");
        assert_eq!((unsaid.valid.len(), unsaid.doubtful), (1, 1));
        // Arbitrary bytes are searched and nothing more.
        assert_eq!(
            found("ÄÖ\u{1F600}IBAN"),
            Found {
                valid: vec![],
                doubtful: 1
            }
        );
    }
}
