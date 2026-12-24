//! Reading what a bank sends: SWIFT statements of holdings (MT535), of
//! movements in securities (MT536) and of cash (MT940).
//!
//! A file is read with a fixed procedure and no judgement, as a notice is
//! (see `gateway::reader`): fields are found by their tags, and a file
//! with a tag in the wrong place is not read at all. Nothing here books
//! anything. A statement of holdings or cash is something to hold the
//! book against; a movement is something an agent may propose, and every
//! figure of it is given with the place in the file where it stands, so
//! that the gate can hold the proposal against the file again.
//!
//! Only what laicai uses is read: the account, the day, positions with
//! their units, closing balances, and settled receipts and deliveries
//! with their units, their money and their day. The rest of a message is
//! passed over, and its sub-sequences are told apart by the tags alone.

use core::ops::Range;

use laicai_core::{Currency, Money, Units};

/// Which statement a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// MT535: what the bank keeps.
    Holdings,
    /// MT536: what came and went.
    Movements,
    /// MT940: cash.
    Cash,
}

impl Kind {
    /// As an answer names it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Holdings => "holdings_statement",
            Kind::Movements => "movements_statement",
            Kind::Cash => "cash_statement",
        }
    }
}

/// A figure in a file: as a reading writes it, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figure {
    /// `20`, `374.90`, `2026-12-23`, an ISIN.
    pub value: String,
    /// Its bytes in the file.
    pub at: Range<usize>,
}

/// Units of a security that came or went, against money.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    /// Received against payment, a purchase; or delivered, a sale.
    pub bought: bool,
    /// The security.
    pub isin: Figure,
    /// How many.
    pub units: Figure,
    /// What was paid or received for them, all in.
    pub amount: Figure,
    /// The currency of `amount`.
    pub currency: Currency,
    /// The day it settled, `yyyy-mm-dd`.
    pub effective: Figure,
}

/// A bank's file, as far as laicai reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Which statement it is.
    pub kind: Kind,
    /// The account at the bank it is about.
    pub account: String,
    /// The day it is of, as `yyyymmdd`.
    pub date: u32,
    /// MT535: each security and the units kept.
    pub positions: Vec<(String, Units)>,
    /// MT940: the closing balance in each currency.
    pub cash: Vec<Money>,
    /// MT536: what settled.
    pub movements: Vec<Movement>,
}

/// One field of the text block: its tag, what follows, and where that is.
struct Field<'a> {
    tag: &'a str,
    value: &'a str,
    at: usize,
}

/// Reads `text` as one of the three statements, or not at all.
pub fn read(text: &str) -> Option<File> {
    let kind = match message_type(text)? {
        "535" => Kind::Holdings,
        "536" => Kind::Movements,
        "940" => Kind::Cash,
        _ => return None,
    };
    let fields = fields(text)?;
    let mut file = File {
        kind,
        account: String::new(),
        date: 0,
        positions: Vec::new(),
        cash: Vec::new(),
        movements: Vec::new(),
    };
    match kind {
        Kind::Holdings => holdings(&fields, &mut file)?,
        Kind::Movements => movements(&fields, &mut file)?,
        Kind::Cash => cash(&fields, &mut file)?,
    }
    (!file.account.is_empty() && file.date != 0).then_some(file)
}

/// The three digits of the application header, `{2:O535…}` or `{2:I535…}`.
fn message_type(text: &str) -> Option<&str> {
    let block = &text[text.find("{2:")? + 3..];
    matches!(block.as_bytes().first(), Some(b'O' | b'I'))
        .then(|| block.get(1..4))
        .flatten()
}

/// The fields of the text block, `{4:` to `-}`. A line that does not open
/// with a tag carries on the field before it.
fn fields(text: &str) -> Option<Vec<Field<'_>>> {
    let start = text.find("{4:")? + 3;
    let end = start + text[start..].find("\n-}")?;
    let mut found: Vec<Field<'_>> = Vec::new();
    let mut at = start;
    for line in text[start..end].split('\n') {
        let line_at = at;
        at += line.len() + 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        let tagged = line
            .strip_prefix(':')
            .and_then(|rest| rest.split_once(':'))
            .filter(|(tag, _)| (2..=3).contains(&tag.len()));
        if let Some((tag, value)) = tagged {
            found.push(Field {
                tag,
                value,
                at: line_at + tag.len() + 2,
            });
        }
    }
    Some(found)
}

/// What stands after `qualifier` in a field of the generic kind,
/// `:QUAL//…`, and where.
fn after<'a>(field: &Field<'a>, qualifier: &str) -> Option<(&'a str, usize)> {
    let rest = field.value.strip_prefix(qualifier)?;
    Some((rest, field.at + qualifier.len()))
}

/// `yyyymmdd`, if it is a day that exists.
fn day(digits: &str) -> Option<u32> {
    let all = digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit());
    let date: u32 = all.then(|| digits.parse().ok()).flatten()?;
    let (month, day) = (date / 100 % 100, date % 100);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(date)
}

/// A SWIFT number, `1234,5` or `20,`, as laicai writes one, and how many
/// bytes of `text` it took. The comma is the decimal mark and is always
/// there.
fn number(text: &str) -> Option<(String, usize)> {
    let len = text
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b',')
        .count();
    let (whole, fraction) = text[..len].split_once(',')?;
    if whole.is_empty() || fraction.contains(',') {
        return None;
    }
    let written = if fraction.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{fraction}")
    };
    Some((written, len))
}

fn holdings(fields: &[Field<'_>], file: &mut File) -> Option<()> {
    let mut isin: Option<&str> = None;
    for field in fields {
        match field.tag {
            "97A" => {
                if let Some((account, _)) = after(field, ":SAFE//") {
                    account.trim().clone_into(&mut file.account);
                }
            }
            "98A" | "98C" => {
                if let Some((stamp, _)) = after(field, ":STAT//") {
                    file.date = day(stamp.get(..8)?)?;
                }
            }
            "35B" => isin = Some(isin_of(field)?.0),
            "93B" => {
                // The aggregate balance; the other balances break it down.
                if let Some((balance, _)) = after(field, ":AGGR//UNIT/") {
                    let (units, _) = number(balance)?;
                    let units = Units::parse(&units).ok()?;
                    file.positions.push((isin.take()?.to_owned(), units));
                }
            }
            _ => {}
        }
    }
    Some(())
}

/// The ISIN a `35B` names, and where.
fn isin_of<'a>(field: &Field<'a>) -> Option<(&'a str, usize)> {
    let (rest, at) = after(field, "ISIN ")?;
    let isin = rest.get(..12)?;
    isin.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        .then_some((isin, at))
}

fn movements(fields: &[Field<'_>], file: &mut File) -> Option<()> {
    let figure = |value: String, at: usize, len: usize| Figure {
        value,
        at: at..at + len,
    };
    let mut isin: Option<Figure> = None;
    // The transaction being read: direction, units, money, day.
    let mut open: Option<[Option<Figure>; 3]> = None;
    let (mut bought, mut currency) = (None, None);
    for field in fields {
        match (field.tag, &mut open) {
            ("97A", None) => {
                if let Some((account, _)) = after(field, ":SAFE//") {
                    account.trim().clone_into(&mut file.account);
                }
            }
            ("69A", None) => {
                // The period, `from/to`; the statement is of its last day.
                if let Some((period, _)) = after(field, ":STAT//") {
                    file.date = day(period.get(9..17)?)?;
                }
            }
            ("98A", None) => {
                if let Some((stamp, _)) = after(field, ":STAT//") {
                    file.date = day(stamp.get(..8)?)?;
                }
            }
            ("35B", None) => {
                let (found, at) = isin_of(field)?;
                isin = Some(figure(found.to_owned(), at, 12));
            }
            ("16R", None) if field.value == "TRAN" => {
                open = Some([None, None, None]);
                (bought, currency) = (None, None);
            }
            ("36B", Some(read)) => {
                if let Some((quantity, at)) = after(field, ":PSTA//UNIT/") {
                    let (units, len) = number(quantity)?;
                    read[0] = Some(figure(units, at, len));
                }
            }
            ("19A", Some(read)) => {
                if let Some((money, at)) = after(field, ":PSTA//") {
                    // A debit is written with an N before the currency.
                    let signed = usize::from(money.starts_with('N'));
                    currency = Currency::from_code(money.get(signed..signed + 3)?);
                    let (amount, len) = number(&money[signed + 3..])?;
                    read[1] = Some(figure(amount, at + signed + 3, len));
                }
            }
            ("22H", Some(_)) => match after(field, ":REDE//").map(|(way, _)| way.trim()) {
                Some("RECE") => bought = Some(true),
                Some("DELI") => bought = Some(false),
                _ => {}
            },
            ("98A", Some(read)) => {
                if let Some((stamp, at)) = after(field, ":ESET//") {
                    let date = day(stamp.get(..8)?)?;
                    let written = format!(
                        "{:04}-{:02}-{:02}",
                        date / 10_000,
                        date / 100 % 100,
                        date % 100
                    );
                    read[2] = Some(figure(written, at, 8));
                }
            }
            ("16S", Some(read)) if field.value == "TRAN" => {
                let [units, amount, effective] = core::mem::take(read);
                file.movements.push(Movement {
                    bought: bought?,
                    isin: isin.clone()?,
                    units: units?,
                    amount: amount?,
                    currency: currency?,
                    effective: effective?,
                });
                open = None;
            }
            _ => {}
        }
    }
    // A transaction left open is a file cut short.
    open.is_none().then_some(())
}

fn cash(fields: &[Field<'_>], file: &mut File) -> Option<()> {
    for field in fields {
        match field.tag {
            "25" => field.value.trim().clone_into(&mut file.account),
            // The closing balance: `C261223EUR249625,10`.
            "62F" => {
                let sign = match field.value.as_bytes().first()? {
                    b'C' => 1,
                    b'D' => -1,
                    _ => return None,
                };
                let short = field.value.get(1..7)?;
                file.date = day(&format!("20{short}"))?;
                let currency = Currency::from_code(field.value.get(7..10)?)?;
                let (amount, _) = number(field.value.get(10..)?)?;
                let money = Money::parse(&amount, currency).ok()?;
                file.cash
                    .push(Money::from_minor(sign * money.minor(), currency));
            }
            _ => {}
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLDINGS: &str = "{1:F01NORDDEHHAXXX0000000000}{2:O5350700261223NORDDEHHAXXX00000000002612230700N}{4:\n\
        :16R:GENL\n:28E:1/ONLY\n:20C::SEME//H261223A\n:23G:NEWM\n:98A::STAT//20261223\n:22F::SFRE//DAIL\n\
        :97A::SAFE//4400-118-07\n:17B::ACTI//Y\n:16S:GENL\n\
        :16R:SUBSAFE\n:16R:FIN\n:35B:ISIN DE000RHW0017\nRHEINWERK AG\n:93B::AGGR//UNIT/333,333\n:93B::AVAI//UNIT/333,333\n:16S:FIN\n\
        :16R:FIN\n:35B:ISIN DE000ALP0012\nALPENBANK AG\n:93B::AGGR//UNIT/900,\n:16S:FIN\n:16S:SUBSAFE\n-}";

    const MOVEMENTS: &str = "{1:F01NORDDEHHAXXX0000000000}{2:O5360705261223NORDDEHHAXXX00000000002612230705N}{4:\n\
        :16R:GENL\n:28E:1/ONLY\n:20C::SEME//M261223A\n:23G:NEWM\n:69A::STAT//20261223/20261223\n\
        :97A::SAFE//4400-118-07\n:17B::ACTI//Y\n:16S:GENL\n\
        :16R:SUBSAFE\n:16R:FIN\n:35B:ISIN DE000ALP0012\nALPENBANK AG\n\
        :16R:TRAN\n:16R:LINK\n:20C::RELA//K-77102\n:16S:LINK\n:16R:TRANSDET\n:36B::PSTA//UNIT/20,\n\
        :19A::PSTA//NEUR914,90\n:22F::TRAN//SETT\n:22H::REDE//RECE\n:22H::PAYM//APMT\n:98A::ESET//20261223\n\
        :16S:TRANSDET\n:16S:TRAN\n:16S:FIN\n:16S:SUBSAFE\n-}";

    const CASH: &str = "{1:F01NORDDEHHAXXX0000000000}{2:O9400710261223NORDDEHHAXXX00000000002612230710N}{4:\n\
        :20:C261223A\n:25:4400-118-07\n:28C:245/1\n:60F:C261222EUR12500,00\n\
        :61:2612231223D914,90NTRFK-77102\n:86:KAUF 20 ALPENBANK AG\n:62F:C261223EUR11585,10\n-}";

    #[test]
    fn a_statement_of_holdings_gives_the_account_the_day_and_the_units() {
        let file = read(HOLDINGS).unwrap();
        assert_eq!((file.kind, file.date), (Kind::Holdings, 20_261_223));
        assert_eq!(file.account, "4400-118-07");
        assert_eq!(
            file.positions,
            [
                ("DE000RHW0017".to_owned(), Units::parse("333.333").unwrap()),
                ("DE000ALP0012".to_owned(), Units::whole(900)),
            ]
        );
    }

    #[test]
    fn a_movement_is_read_with_the_place_of_every_figure() {
        let file = read(MOVEMENTS).unwrap();
        assert_eq!((file.kind, file.date), (Kind::Movements, 20_261_223));
        let [bought] = &file.movements[..] else {
            panic!("one movement");
        };
        assert!(bought.bought);
        assert_eq!(bought.currency, Currency::EUR);
        for (figure, written, stands) in [
            (&bought.isin, "DE000ALP0012", "DE000ALP0012"),
            (&bought.units, "20", "20,"),
            (&bought.amount, "914.90", "914,90"),
            (&bought.effective, "2026-12-23", "20261223"),
        ] {
            assert_eq!(figure.value, written);
            assert_eq!(&MOVEMENTS[figure.at.clone()], stands);
        }
    }

    #[test]
    fn a_statement_of_cash_gives_the_closing_balance_with_its_sign() {
        let file = read(CASH).unwrap();
        assert_eq!((file.kind, file.date), (Kind::Cash, 20_261_223));
        assert_eq!(file.account, "4400-118-07");
        assert_eq!(file.cash, [Money::from_minor(1_158_510, Currency::EUR)]);
        let overdrawn = CASH.replace(":62F:C261223EUR11585,10", ":62F:D261223EUR40,");
        assert_eq!(
            read(&overdrawn).unwrap().cash,
            [Money::from_minor(-4_000, Currency::EUR)]
        );
    }

    #[test]
    fn what_is_not_one_of_the_three_or_is_cut_short_is_not_read() {
        assert_eq!(read("Dividende Rheinwerk AG, brutto 330,00 EUR"), None);
        assert_eq!(read(&HOLDINGS.replace("O535", "O548")), None);
        assert_eq!(
            read(&HOLDINGS.replace(":97A::SAFE//4400-118-07\n", "")),
            None
        );
        assert_eq!(read(&HOLDINGS.replace("UNIT/900,", "UNIT/900")), None);
        assert_eq!(read(&MOVEMENTS.replace(":16S:TRAN\n", "")), None);
        assert_eq!(read(&MOVEMENTS.replace(":22H::REDE//RECE\n", "")), None);
        assert_eq!(
            read(&MOVEMENTS.replace("20261223\n:16S:TRANSDET", "20261323\n:16S:TRANSDET")),
            None
        );
        assert_eq!(read(&CASH[..CASH.len() - 3]), None);
    }
}
