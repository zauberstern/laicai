//! Bank details as a notice writes them: IBANs.
//!
//! A capital call says where to pay, and a forged one says somewhere
//! else. The office file keeps the accounts each private holding is paid
//! into; this module finds the accounts a notice names, so that the two
//! can be compared. It reads one form, the IBAN, with its check digits
//! (ISO 13616: the number, its first four characters moved to the end and
//! letters counted from ten, leaves one when divided by 97).
//!
//! It is timid in the direction that costs a second pair of eyes and no
//! money: something that starts like an IBAN and does not check out is
//! reported as doubtful, never passed over.

/// The longest an IBAN gets, and the shortest (Norway's).
const LONGEST: usize = 34;
const SHORTEST: usize = 15;

/// What a text says about where to pay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Every IBAN whose check digits hold, without spaces, each once.
    pub valid: Vec<String>,
    /// How many places start like an IBAN and are not one.
    pub doubtful: usize,
}

/// `written` as an IBAN without its spaces, if it is one.
pub fn normal(written: &str) -> Option<String> {
    let compact: String = written.chars().filter(|c| *c != ' ').collect();
    checks(compact.as_bytes()).then_some(compact)
}

/// Whether `compact` is an IBAN: its shape and its check digits.
fn checks(compact: &[u8]) -> bool {
    let shaped = (SHORTEST..=LONGEST).contains(&compact.len())
        && compact[..2].iter().all(u8::is_ascii_uppercase)
        && compact[2..4].iter().all(u8::is_ascii_digit)
        && compact[4..]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !shaped {
        return false;
    }
    let mut rest = 0u32;
    for byte in compact[4..].iter().chain(&compact[..4]) {
        rest = if byte.is_ascii_digit() {
            (rest * 10 + u32::from(byte - b'0')) % 97
        } else {
            (rest * 100 + u32::from(byte - b'A') + 10) % 97
        };
    }
    rest == 1
}

/// Every place in `text` that is an IBAN or starts like one.
pub fn found(text: &str) -> Found {
    let bytes = text.as_bytes();
    let capital = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit();
    let mut out = Found::default();
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let alone = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let opens = bytes[at..at + 2].iter().all(u8::is_ascii_uppercase)
            && bytes[at + 2..at + 4].iter().all(u8::is_ascii_digit);
        if !(alone && opens) {
            at += 1;
            continue;
        }
        // The groups that follow, with one space between them at most,
        // and how long the number is after each.
        let mut compact = Vec::new();
        let mut ends = Vec::new();
        let mut next = at;
        while compact.len() <= LONGEST {
            let group = bytes[next..].iter().take_while(|b| capital(b)).count();
            if group == 0 {
                break;
            }
            compact.extend_from_slice(&bytes[next..next + group]);
            next += group;
            ends.push((compact.len(), next));
            if bytes.get(next) != Some(&b' ') {
                break;
            }
            next += 1;
        }
        // Written in fours or in one piece; an ISIN is neither.
        let first = ends.first().map_or(0, |(len, _)| *len);
        if first != 4 && first < SHORTEST {
            at += first.max(1);
            continue;
        }
        let whole = ends
            .iter()
            .rev()
            .find(|(len, _)| compact.get(..*len).is_some_and(checks));
        if let Some((len, end)) = whole {
            let iban = String::from_utf8_lossy(&compact[..*len]).into_owned();
            if !out.valid.contains(&iban) {
                out.valid.push(iban);
            }
            at = *end;
        } else {
            if ends.iter().any(|(len, _)| *len >= SHORTEST) {
                out.doubtful += 1;
            }
            at += first.max(1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_iban_is_known_by_its_check_digits() {
        assert_eq!(
            normal("DE89 3704 0044 0532 0130 00").as_deref(),
            Some("DE89370400440532013000")
        );
        assert_eq!(
            normal("GB82WEST12345698765432").as_deref(),
            Some("GB82WEST12345698765432")
        );
        // One digit off, too short, in small letters.
        assert_eq!(normal("DE89 3704 0044 0532 0130 01"), None);
        assert_eq!(normal("DE89 3704"), None);
        assert_eq!(normal("de89370400440532013000"), None);
    }

    #[test]
    fn a_notice_is_searched_for_every_account_it_names() {
        let text = "Bitte überweisen Sie auf IBAN DE89 3704 0044 0532 0130 00 BIC COBADEFFXXX, \
                    alternativ GB82WEST12345698765432. Nochmals: DE89370400440532013000.";
        assert_eq!(
            found(text),
            Found {
                valid: vec![
                    "DE89370400440532013000".into(),
                    "GB82WEST12345698765432".into()
                ],
                doubtful: 0,
            }
        );
        // What starts like one and is not is not passed over.
        let off = found("IBAN DE89 3704 0044 0532 0130 99, Kapitalabruf");
        assert_eq!((off.valid.len(), off.doubtful), (0, 1));
        // An ISIN, an amount and a reference are none of them.
        let none = found("Dividende DE000RHW0017 EUR 330,00, Ref AB12, Konto DE12");
        assert_eq!(none, Found::default());
    }
}
