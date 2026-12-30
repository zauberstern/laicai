//! Reading camt.053, the statement of a cash account in ISO 20022, which
//! banks send in place of MT940.
//!
//! The few values that are wanted are known by the whole path to them, so
//! that an `Id` or an `Amt` somewhere else is never taken for the account
//! or the balance. One that is written with an entity or broken by a
//! comment is refused, because then the bytes in the file are not what
//! the value says. The rest of the message is passed over, though its
//! tags are still held to closing in order.

use laicai_core::{Currency, Money};

use super::xml::{Event, walk};
use super::{File, NOT_ONE, Unread, account_is, day};

const PAGED: Unread = "a statement in several pages, which laicai does not put together yet";

/// The namespace of every version of the message, up to the version.
const MESSAGE: &str = "urn:iso:std:iso:20022:tech:xsd:camt.053.001.";

/// `text` without a byte order mark and white space ahead, if what
/// follows looks like XML at all.
pub(super) fn bare(text: &str) -> Option<&str> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<').then_some(text)
}

/// A balance as it is being read.
#[derive(Default)]
struct Balance<'a> {
    kind: Option<&'a str>,
    part: Option<&'a str>,
    currency: Option<&'a str>,
    amount: Option<&'a str>,
    side: Option<&'a str>,
    date: Option<&'a str>,
    /// Whether money the bank would lend is counted in.
    lent: bool,
}

/// Fills `place`, which nothing may have filled before.
fn once<'a>(place: &mut Option<&'a str>, value: &'a str) -> Result<(), Unread> {
    match place.replace(value) {
        None => Ok(()),
        Some(_) => Err(NOT_ONE),
    }
}

impl<'a> Balance<'a> {
    /// Takes the value at `field`, the path below the balance.
    fn take(&mut self, field: &[&str], text: &'a str) -> Result<(), Unread> {
        let place = match field {
            ["Tp", "CdOrPrtry", "Cd"] => &mut self.kind,
            ["Tp", "SubTp", "Cd"] => &mut self.part,
            ["Amt"] => &mut self.amount,
            ["CdtDbtInd"] => &mut self.side,
            ["Dt", "Dt" | "DtTm"] => &mut self.date,
            ["CdtLine", "Incl"] => {
                self.lent |= !matches!(plain(text)?, "false" | "0");
                return Ok(());
            }
            _ => return Ok(()),
        };
        once(place, plain(text)?)
    }

    /// Takes this balance into `file` if it is the closing one. The
    /// opening balance, those in between and what is expected later are
    /// not what the book is held against.
    fn close(self, file: &mut File) -> Result<(), Unread> {
        if self.kind != Some("CLBD") {
            return Ok(());
        }
        // The closing balance of a page and not of the day.
        if self.part == Some("INTM") {
            return Err(PAGED);
        }
        if self.lent {
            return Err(
                "a closing balance with a credit line in it, which is not the client's money",
            );
        }
        let sign = match self.side {
            Some("CRDT") => 1,
            Some("DBIT") => -1,
            _ => return Err(NOT_ONE),
        };
        let currency = self.currency.and_then(Currency::from_code).ok_or(NOT_ONE)?;
        let money = self
            .amount
            .filter(|a| a.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .and_then(|amount| Money::parse(amount, currency).ok())
            .ok_or(NOT_ONE)?;
        let date = self.date.and_then(day_of).ok_or(NOT_ONE)?;
        if file.cash.iter().any(|m| m.currency() == currency) {
            return Err("a currency is on the statement twice");
        }
        if file.date != 0 && file.date != date {
            return Err("its closing balances are of different days");
        }
        file.date = date;
        file.cash
            .push(Money::from_minor(sign * money.minor(), currency));
        Ok(())
    }
}

/// The day of `2026-12-23`, also with a time or a time zone after it.
fn day_of(text: &str) -> Option<u32> {
    let (date, rest) = text.split_at_checked(10)?;
    let bytes = date.as_bytes();
    let shaped = bytes[4] == b'-' && bytes[7] == b'-';
    let ends = rest.is_empty() || rest.starts_with(['T', 'Z', '+', '-']);
    (shaped && ends)
        .then(|| day(&date.replace('-', "")))
        .flatten()
}

/// Reads `text` into `file`: the account, the day and the closing balance
/// in each currency.
pub(super) fn read(text: &str, file: &mut File) -> Result<(), Unread> {
    // How many names stand above what is in the document: its own, and
    // that of an envelope some banks put around it and its header.
    let mut above: Option<usize> = None;
    let mut statements = 0;
    let mut balance = Balance::default();
    walk(text, |event| match event {
        Event::Open {
            path,
            name,
            attributes,
        } => {
            if path.len() <= 2 && path.last() == Some(&"Document") {
                if above.replace(path.len()).is_some() {
                    return Err("more than one message in a file; laicai takes them one a file");
                }
                if !is_statement(name, attributes) {
                    return Err(NOT_ONE);
                }
            }
            match below(path, above) {
                ["BkToCstmrStmt", "Stmt"] => {
                    statements += 1;
                    if statements > 1 {
                        return Err(
                            "more than one statement in a file; laicai takes them one a file",
                        );
                    }
                }
                ["BkToCstmrStmt", "Stmt", "Bal"] => balance = Balance::default(),
                ["BkToCstmrStmt", "Stmt", "Bal", "Amt"] => {
                    let currency = attributes.iter().find(|a| a.0 == "Ccy").ok_or(NOT_ONE)?;
                    once(&mut balance.currency, currency.1)?;
                }
                _ => {}
            }
            Ok(())
        }
        Event::Close { path, text } => match below(path, above) {
            ["BkToCstmrStmt", "GrpHdr", "MsgPgntn", field]
            | ["BkToCstmrStmt", "Stmt", "StmtPgntn", field] => {
                let only = match *field {
                    "PgNb" => plain(text)?.trim_start_matches('0') == "1",
                    "LastPgInd" => matches!(plain(text)?, "true" | "1"),
                    _ => true,
                };
                if only { Ok(()) } else { Err(PAGED) }
            }
            ["BkToCstmrStmt", "Stmt", "Acct", "Id", "IBAN"]
            | ["BkToCstmrStmt", "Stmt", "Acct", "Id", "Othr", "Id"] => {
                account_is(file, plain(text)?)
            }
            ["BkToCstmrStmt", "Stmt", "Bal"] => core::mem::take(&mut balance).close(file),
            ["BkToCstmrStmt", "Stmt", "Bal", field @ ..] => balance.take(field, text),
            _ => Ok(()),
        },
    })?;
    if statements == 1 && !file.cash.is_empty() {
        Ok(())
    } else {
        Err(NOT_ONE)
    }
}

/// The names below the document's, or none outside it: beside it stand other
/// elements at the same depth.
fn below<'p, 'a>(path: &'p [&'a str], above: Option<usize>) -> &'p [&'a str] {
    let inside = above.and_then(|above| path.split_at_checked(above));
    match inside {
        Some(([.., "Document"], below)) => below,
        _ => &[],
    }
}

/// A value that stands in the file as it is meant.
fn plain(text: &str) -> Result<&str, Unread> {
    let text = text.trim();
    if text.is_empty() || text.contains(['&', '<']) {
        Err(NOT_ONE)
    } else {
        Ok(text)
    }
}

/// Whether the element `name` with these attributes is the document of a
/// camt.053 of any version.
fn is_statement(name: &str, attributes: &[(&str, &str)]) -> bool {
    let declared = match name.split_once(':') {
        Some((prefix, _)) => attributes
            .iter()
            .find(|a| a.0.strip_prefix("xmlns:") == Some(prefix)),
        None => attributes.iter().find(|a| a.0 == "xmlns"),
    };
    declared.is_some_and(|(_, space)| space.starts_with(MESSAGE))
}
