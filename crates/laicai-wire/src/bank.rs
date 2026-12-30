//! Reading what a bank sends: SWIFT statements of holdings (MT535), of
//! movements in securities (MT536) and of cash (MT940, or camt.053 of
//! ISO 20022, which takes its place).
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
//!
//! What cannot be read whole is not read in part. A file with more than
//! one message, a statement in several pages, one that names two
//! accounts, a security or a currency twice, or a holding counted by face
//! amount is refused with the reason, because half a statement held
//! against the book would report breaks that are not there. A movement
//! that is not a plain receipt or delivery against payment (a reversal, a
//! corporate action, a transfer free of payment) is counted and not read:
//! it is for a person.

mod camt;
mod xml;

use core::ops::Range;

use laicai_core::{Currency, Money, Units};

/// Which statement a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// MT535: what the bank keeps.
    Holdings,
    /// MT536: what came and went.
    Movements,
    /// MT940 or camt.053: cash.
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
    /// MT940, camt.053: the closing balance in each currency.
    pub cash: Vec<Money>,
    /// MT536: what settled, in the file's order. `None` stands for a
    /// movement that is not a purchase or a sale laicai can book.
    pub movements: Vec<Option<Movement>>,
}

impl File {
    fn empty(kind: Kind) -> File {
        File {
            kind,
            account: String::new(),
            date: 0,
            positions: Vec::new(),
            cash: Vec::new(),
            movements: Vec::new(),
        }
    }
}

/// One field of the text block: its tag, what follows, and where that is.
struct Field<'a> {
    tag: &'a str,
    value: &'a str,
    at: usize,
}

/// Why a file was not read.
pub type Unread = &'static str;

const NOT_ONE: Unread = "not a statement of holdings, movements or cash that can be read";

/// Reads `text` as one of the statements, or not at all.
///
/// # Errors
///
/// What about the file kept it from being read whole.
pub fn read(text: &str) -> Result<File, Unread> {
    if let Some(text) = camt::bare(text) {
        let mut file = File::empty(Kind::Cash);
        camt::read(text, &mut file)?;
        return if file.account.is_empty() {
            Err(NOT_ONE)
        } else {
            Ok(file)
        };
    }
    let kind = match message_type(text).ok_or(NOT_ONE)? {
        "535" => Kind::Holdings,
        "536" => Kind::Movements,
        "940" => Kind::Cash,
        _ => return Err(NOT_ONE),
    };
    if text.matches("{4:").count() != 1 {
        return Err("more than one message in a file; laicai takes them one a file");
    }
    let fields = fields(text).ok_or(NOT_ONE)?;
    if fields
        .iter()
        .any(|f| f.tag == "28E" && !f.value.trim().ends_with("/ONLY"))
    {
        return Err("a statement in several pages, which laicai does not put together yet");
    }
    let mut file = File::empty(kind);
    match kind {
        Kind::Holdings => holdings(&fields, &mut file)?,
        Kind::Movements => movements(&fields, &mut file)?,
        Kind::Cash => cash(&fields, &mut file)?,
    }
    if file.account.is_empty() || file.date == 0 {
        return Err(NOT_ONE);
    }
    Ok(file)
}

/// Takes `account` as the one the file is about. A file is about one.
fn account_is(file: &mut File, account: &str) -> Result<(), Unread> {
    let account = account.trim();
    if !file.account.is_empty() && file.account != account {
        return Err("it names more than one account; laicai takes a file for each");
    }
    account.clone_into(&mut file.account);
    Ok(())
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
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => return None,
    };
    (year >= 1900 && (1..=days).contains(&day)).then_some(date)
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

fn holdings(fields: &[Field<'_>], file: &mut File) -> Result<(), Unread> {
    let mut isin: Option<&str> = None;
    for field in fields {
        match field.tag {
            "97A" => {
                if let Some((account, _)) = after(field, ":SAFE//") {
                    account_is(file, account)?;
                }
            }
            "98A" | "98C" => {
                if let Some((stamp, _)) = after(field, ":STAT//") {
                    file.date = stamp.get(..8).and_then(day).ok_or(NOT_ONE)?;
                }
            }
            "35B" => isin = Some(isin_of(field).ok_or(NOT_ONE)?.0),
            "93B" => {
                // The aggregate balance; the other balances break it down.
                let Some((balance, _)) = after(field, ":AGGR//") else {
                    continue;
                };
                let units = balance
                    .strip_prefix("UNIT/")
                    .ok_or("a holding counted by face amount, which laicai does not read yet")?;
                let units = number(units)
                    .and_then(|(units, _)| Units::parse(&units).ok())
                    .ok_or(NOT_ONE)?;
                let isin = isin.take().ok_or(NOT_ONE)?;
                if file.positions.iter().any(|(listed, _)| listed == isin) {
                    return Err("a security is on the statement twice");
                }
                file.positions.push((isin.to_owned(), units));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The ISIN a `35B` names, and where.
fn isin_of<'a>(field: &Field<'a>) -> Option<(&'a str, usize)> {
    let (rest, at) = after(field, "ISIN ")?;
    let isin = rest.get(..12)?;
    isin.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        .then_some((isin, at))
}

/// A transaction of an MT536 as it is being read.
#[derive(Default)]
struct Transaction {
    units: Option<Figure>,
    amount: Option<Figure>,
    effective: Option<Figure>,
    bought: Option<bool>,
    currency: Option<Currency>,
    /// The money is written as a debit.
    debit: bool,
    /// Something says it is not a plain trade against payment.
    other: bool,
}

impl Transaction {
    /// The purchase or sale this is, if it is one.
    fn movement(self, isin: Option<&Figure>) -> Option<Movement> {
        let bought = self.bought?;
        // Money that leaves for units that leave is no sale.
        if self.other || (self.debit && !bought) {
            return None;
        }
        Some(Movement {
            bought,
            isin: isin?.clone(),
            units: self.units?,
            amount: self.amount?,
            currency: self.currency?,
            effective: self.effective?,
        })
    }
}

fn movements(fields: &[Field<'_>], file: &mut File) -> Result<(), Unread> {
    let figure = |value: String, at: usize, len: usize| Figure {
        value,
        at: at..at + len,
    };
    let mut isin: Option<Figure> = None;
    let mut open: Option<Transaction> = None;
    for field in fields {
        match (field.tag, &mut open) {
            ("97A", None) => {
                if let Some((account, _)) = after(field, ":SAFE//") {
                    account_is(file, account)?;
                }
            }
            ("69A", None) => {
                // The period, `from/to`; the statement is of its last day.
                if let Some((period, _)) = after(field, ":STAT//") {
                    file.date = period.get(9..17).and_then(day).ok_or(NOT_ONE)?;
                }
            }
            ("98A" | "98C", None) => {
                if let Some((stamp, _)) = after(field, ":STAT//") {
                    file.date = stamp.get(..8).and_then(day).ok_or(NOT_ONE)?;
                }
            }
            ("35B", None) => {
                let (found, at) = isin_of(field).ok_or(NOT_ONE)?;
                isin = Some(figure(found.to_owned(), at, 12));
            }
            ("16R", None) if field.value.trim() == "TRAN" => open = Some(Transaction::default()),
            ("36B", Some(read)) => {
                if let Some((quantity, at)) = after(field, ":PSTA//UNIT/") {
                    let (units, len) = number(quantity).ok_or(NOT_ONE)?;
                    read.units = Some(figure(units, at, len));
                }
            }
            ("19A", Some(read)) => {
                if let Some((money, at)) = after(field, ":PSTA//") {
                    // A debit is written with an N before the currency.
                    let signed = usize::from(money.starts_with('N'));
                    read.debit = signed == 1;
                    read.currency = money.get(signed..signed + 3).and_then(Currency::from_code);
                    let (amount, len) = money.get(signed + 3..).and_then(number).ok_or(NOT_ONE)?;
                    read.amount = Some(figure(amount, at + signed + 3, len));
                }
            }
            ("22H", Some(read)) => {
                if let Some((way, _)) = after(field, ":REDE//") {
                    match way.trim() {
                        "RECE" => read.bought = Some(true),
                        "DELI" => read.bought = Some(false),
                        _ => read.other = true,
                    }
                } else if let Some((payment, _)) = after(field, ":PAYM//") {
                    read.other |= payment.trim() != "APMT";
                }
            }
            // What kind of transaction: only a settlement is a trade.
            ("22F", Some(read)) => {
                if let Some((kind, _)) = after(field, ":TRAN//") {
                    read.other |= kind.trim() != "SETT";
                }
            }
            // A reversal takes an earlier movement back.
            ("25D", Some(read)) => {
                if let Some((status, _)) = after(field, ":MOVE//") {
                    read.other |= status.trim() == "REVE";
                }
            }
            ("98A" | "98C", Some(read)) => {
                if let Some((stamp, at)) = after(field, ":ESET//") {
                    let date = stamp.get(..8).and_then(day).ok_or(NOT_ONE)?;
                    let written = format!(
                        "{:04}-{:02}-{:02}",
                        date / 10_000,
                        date / 100 % 100,
                        date % 100
                    );
                    read.effective = Some(figure(written, at, 8));
                }
            }
            ("16S", Some(_)) if field.value.trim() == "TRAN" => {
                let read = open.take().unwrap_or_default();
                file.movements.push(read.movement(isin.as_ref()));
            }
            _ => {}
        }
    }
    // A transaction left open is a file cut short.
    if open.is_some() {
        return Err(NOT_ONE);
    }
    Ok(())
}

fn cash(fields: &[Field<'_>], file: &mut File) -> Result<(), Unread> {
    for field in fields {
        match field.tag {
            "25" => account_is(file, field.value)?,
            // The closing balance: `C261223EUR249625,10`.
            "62F" => {
                let sign = match field.value.as_bytes().first() {
                    Some(b'C') => 1,
                    Some(b'D') => -1,
                    _ => return Err(NOT_ONE),
                };
                let short = field.value.get(1..7).ok_or(NOT_ONE)?;
                file.date = day(&format!("20{short}")).ok_or(NOT_ONE)?;
                let money = field
                    .value
                    .get(7..10)
                    .and_then(Currency::from_code)
                    .zip(field.value.get(10..).and_then(number))
                    .and_then(|(currency, (amount, _))| Money::parse(&amount, currency).ok())
                    .ok_or(NOT_ONE)?;
                if file.cash.iter().any(|m| m.currency() == money.currency()) {
                    return Err("a currency is on the statement twice");
                }
                file.cash
                    .push(Money::from_minor(sign * money.minor(), money.currency()));
            }
            _ => {}
        }
    }
    Ok(())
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
    const ISO: &str = include_str!("../../../examples/iso20022/nordsee-20261223-cash.xml");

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
        let [Some(bought)] = &file.movements[..] else {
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
        assert!(read("Dividende Rheinwerk AG, brutto 330,00 EUR").is_err());
        assert!(read(&HOLDINGS.replace("O535", "O548")).is_err());
        assert!(read(&HOLDINGS.replace(":97A::SAFE//4400-118-07\n", "")).is_err());
        assert!(read(&HOLDINGS.replace("UNIT/900,", "UNIT/900")).is_err());
        assert!(read(&MOVEMENTS.replace(":16S:TRAN\n", "")).is_err());
        assert!(
            read(&MOVEMENTS.replace("20261223\n:16S:TRANSDET", "20261323\n:16S:TRANSDET")).is_err()
        );
        assert!(read(&CASH[..CASH.len() - 3]).is_err());
    }

    #[test]
    fn a_file_that_cannot_be_read_whole_is_refused_with_the_reason() {
        let why = |text: &str| read(text).unwrap_err();
        let other = ":16S:SUBSAFE\n:16R:SUBSAFE\n:97A::SAFE//4400-118-08\n:16S:SUBSAFE\n-}";
        let two = HOLDINGS.replace(":16S:SUBSAFE\n-}", other);
        assert!(why(&two).contains("more than one account"), "{}", why(&two));
        let two = MOVEMENTS.replace(":16S:SUBSAFE\n-}", other);
        assert!(why(&two).contains("more than one account"));
        let pair = format!("{HOLDINGS}\n{CASH}");
        assert!(why(&pair).contains("more than one message"));
        let paged = HOLDINGS.replace(":28E:1/ONLY", ":28E:1/MORE");
        assert!(why(&paged).contains("several pages"));
        let bond = HOLDINGS.replace("AGGR//UNIT/900,", "AGGR//FAMT/900,");
        assert!(why(&bond).contains("face amount"));
        let twice = HOLDINGS.replace("DE000ALP0012", "DE000RHW0017");
        assert!(why(&twice).contains("twice"));
        let twice = CASH.replace(":62F:", ":62F:C261223EUR1,\n:62F:");
        assert!(why(&twice).contains("twice"));
        // The same account said again is one account.
        let again = HOLDINGS.replace(":16R:SUBSAFE\n", ":16R:SUBSAFE\n:97A::SAFE//4400-118-07\n");
        assert!(read(&again).is_ok());
    }

    #[test]
    fn a_statement_in_iso_20022_reads_as_the_same_one_in_swift() {
        assert_eq!(read(ISO), read(CASH));
        assert!(read(ISO).is_ok());
        // Whatever the version, the prefix, the envelope around it or the
        // mark at its head, and whatever else it says.
        let prefixed = ISO
            .replace("</", "</b:")
            .replace('<', "<b:")
            .replace("<b:/b:", "</b:")
            .replace("<b:?", "<?")
            .replace("xmlns=", "xmlns:b=");
        let (opening, rest) = ISO.split_once("?>").unwrap();
        for same in [
            ISO.replace("001.08", "001.02"),
            ISO.replace("001.08", "001.14"),
            prefixed,
            format!("{opening}?><Msg><AppHdr><Fr/></AppHdr>{rest}</Msg>"),
            format!("\u{feff}{}", ISO.replace('\n', "\r\n")),
            ISO.replace("<Ntry>", "<!-- <Bal> --><Ntry a='>'>"),
            ISO.replace("KAUF 20", "<![CDATA[</Stmt>]]> &amp;"),
            ISO.replace(">2026-12-23<", ">2026-12-23+01:00<"),
            ISO.replace(
                "<Dt>2026-12-23</Dt></Dt>",
                "<DtTm>2026-12-23T23:59:00</DtTm></Dt>",
            ),
            // Accounts and balances of others are not this one's.
            ISO.replace(
                "<Sts>",
                "<Acct><Id><IBAN>X</IBAN></Id></Acct><Bal><Amt/></Bal><Sts>",
            ),
        ] {
            assert_eq!(read(&same), read(CASH), "{same}");
        }
        let overdrawn = ISO.replace("CRDT", "DBIT");
        assert_eq!(
            read(&overdrawn).unwrap().cash,
            [Money::from_minor(-1_158_510, Currency::EUR)]
        );
        let iban = ISO.replace(
            "<Othr><Id>4400-118-07</Id></Othr>",
            "<IBAN>DE02120300000000202051</IBAN>",
        );
        assert_eq!(read(&iban).unwrap().account, "DE02120300000000202051");
    }

    #[test]
    fn a_statement_in_iso_20022_that_cannot_be_read_whole_is_refused() {
        let (before, after) = ISO.split_once("<Stmt>").unwrap();
        let (statement, end) = after.split_once("</Stmt>").unwrap();
        let two = format!("{before}<Stmt>{statement}</Stmt><Stmt>{statement}</Stmt>{end}");
        let closing = "<Bal>\n        <Tp><CdOrPrtry><Cd>CLBD";
        for (from, to, why) in [
            ("<LastPgInd>true", "<LastPgInd>false", "several pages"),
            ("<PgNb>1<", "<PgNb>2<", "several pages"),
            (
                "CLBD</Cd></CdOrPrtry>",
                "CLBD</Cd></CdOrPrtry><SubTp><Cd>INTM</Cd></SubTp>",
                "several pages",
            ),
            (
                "<Stmt>",
                "<Stmt><StmtPgntn><PgNb>1</PgNb><LastPgInd>false</LastPgInd></StmtPgntn>",
                "several pages",
            ),
            (
                "CLBD</Cd></CdOrPrtry></Tp>",
                "CLBD</Cd></CdOrPrtry></Tp><CdtLine><Incl>true</Incl><Amt Ccy=\"EUR\">9</Amt></CdtLine>",
                "a credit line in it",
            ),
            (">OPBD<", ">CLBD<", "twice"),
            (
                "<Document",
                "<!DOCTYPE Document [<!ENTITY a \"1\">]><Document",
                "document type",
            ),
            (
                "<Id><Othr>",
                "<Id><IBAN>DE02120300000000202051</IBAN><Othr>",
                "more than one account",
            ),
            // Not a statement, or not one that says what it must.
            ("camt.053", "camt.052", "not a statement"),
            (">CLBD<", ">CLAV<", "not a statement"),
            ("4400-118-07", "4400&#45;118-07", "not a statement"),
            ("4400-118-07", "4400<!-- -->-118-07", "not a statement"),
            ("4400-118-07", "", "not a statement"),
            ("11585.10", "-11585.10", "not a statement"),
            ("11585.10", "11585,10", "not a statement"),
            ("11585.10", "11585.105", "not a statement"),
            ("11585.10", "", "not a statement"),
            (
                "11585.10</Amt>",
                "1</Amt><Amt Ccy=\"EUR\">2</Amt>",
                "not a statement",
            ),
            ("\"EUR\">11585", "\"EURO\">11585", "not a statement"),
            (" Ccy=\"EUR\">11585", ">11585", "not a statement"),
            (
                " Ccy=\"EUR\">11585",
                " Ccy=\"EUR\" Ccy=\"USD\">11585",
                "not a statement",
            ),
            ("CRDT", "", "not a statement"),
            (">2026-12-23<", ">2026-02-30<", "not a statement"),
            (">2026-12-23<", ">2026-12-231<", "not a statement"),
            // Not XML that opens and closes in order.
            ("</Ntry>", "</Entry>", "not a statement"),
            ("</Document>", "", "not a statement"),
            ("</Document>", "</Document><Document/>", "not a statement"),
            ("</Document>", "</Document>and more", "not a statement"),
            ("<Sts>", "<Sts", "not a statement"),
        ] {
            assert!(ISO.contains(from), "{from}");
            let file = ISO.replace(from, to);
            let said = read(&file).unwrap_err();
            assert!(said.contains(why), "{from} to {to}: {said}");
        }
        let many: Vec<String> = (0..65).map(|n| format!("a{n}=\"1\"")).collect();
        let many = many.join(" ");
        let laden = ISO.replacen("<Stmt>", &format!("<Stmt {many}>"), 1);
        assert!(read(&laden).unwrap_err().contains("not a statement"));
        assert!(read(&laden.replace(" a64=\"1\"", "")).is_ok());
        assert!(read(&two).unwrap_err().contains("more than one statement"));
        // Beside the document stands what somebody drafted.
        let (head, inner) = ISO.split_once("<BkToCstmrStmt>").unwrap();
        let (declared, opens) = head.split_once("<Document").unwrap();
        let (inner, _) = inner.split_once("</Document>").unwrap();
        let beside = format!(
            "{declared}<Msg><Document{opens}</Document><Draft><BkToCstmrStmt>{inner}</Draft></Msg>"
        );
        assert!(read(&beside).unwrap_err().contains("not a statement"));
        let document = ISO.split_once("<Document").unwrap().1;
        let twice = format!("{declared}<Msg><Document{document}<Document{document}</Msg>");
        assert!(read(&twice).unwrap_err().contains("more than one message"));
        let days = ISO.replacen(closing, &format!("{closing}</Cd></CdOrPrtry></Tp><Amt Ccy=\"USD\">1</Amt><CdtDbtInd>CRDT</CdtDbtInd><Dt><Dt>2026-12-22</Dt></Dt></Bal>{closing}"), 1);
        assert!(
            read(&days).unwrap_err().contains("different days"),
            "{days}"
        );
        // Cut anywhere, or nested without end, it is not read and nothing
        // breaks.
        for cut in 0..ISO.trim_end().len() {
            assert!(read(&ISO[..cut]).is_err(), "{cut}");
        }
        assert!(read(&"<a>".repeat(1 << 20)).is_err());
    }

    #[test]
    fn a_day_that_does_not_exist_is_not_a_day() {
        assert!(read(&HOLDINGS.replace("STAT//20261223", "STAT//20260231")).is_err());
        assert!(read(&HOLDINGS.replace("STAT//20261223", "STAT//00000101")).is_err());
        assert!(read(&HOLDINGS.replace("STAT//20261223", "STAT//20280229")).is_ok());
        assert!(read(&MOVEMENTS.replace("ESET//20261223", "ESET//20270229")).is_err());
    }

    #[test]
    fn only_a_plain_trade_against_payment_is_read_as_one() {
        let one = |text: &str| read(text).unwrap().movements;
        for (plain, other) in [
            (":22F::TRAN//SETT", ":22F::TRAN//CORP"),
            (":22H::PAYM//APMT", ":22H::PAYM//FREE"),
            (":22H::REDE//RECE", ":22H::REDE//RECE\n:25D::MOVE//REVE"),
            (":19A::PSTA//NEUR914,90\n", ""),
            (":36B::PSTA//UNIT/20,", ":36B::PSTA//FAMT/20,"),
            // Units that leave while money leaves too.
            (":22H::REDE//RECE", ":22H::REDE//DELI"),
        ] {
            assert!(MOVEMENTS.contains(plain));
            assert_eq!(one(&MOVEMENTS.replace(plain, other)), [None], "{other}");
        }
        // It is still counted, and the trade beside it is still read.
        let second = ":16S:TRAN\n:16R:TRAN\n:22F::TRAN//CORP\n:16S:TRAN\n";
        let both = one(&MOVEMENTS.replace(":16S:TRAN\n", second));
        assert!(matches!(&both[..], [Some(_), None]), "{both:?}");
        // A sale brings money, with a time on its day.
        let sale = MOVEMENTS
            .replace("NEUR914,90", "EUR914,90")
            .replace("RECE", "DELI")
            .replace(":98A::ESET//20261223", ":98C::ESET//20261223101500");
        assert!(matches!(&one(&sale)[..], [Some(m)] if !m.bought));
    }
}
