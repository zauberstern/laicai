//! The tables, as rows of text.
//!
//! Each is worked out from the files by the book's own code: the journal
//! is read and replayed as `laicai check-journal` does it, on a copy in
//! memory, so nothing here can come to another figure than the server,
//! and nothing is written. Numbers leave as text and are cast to their
//! types by DuckDB, which keeps this crate free of unsafe code of its
//! own. An amount is the book's whole number, never a fraction, and a
//! `HUGEINT`: DuckDB adds those up exactly, where the sum of unsigned
//! ones is a floating-point number. The book takes no amount and holds
//! no total that does not fit.

use std::collections::BTreeMap;
use std::sync::Arc;

use laicai_book::model::code;
use laicai_book::store::Sizes;
use laicai_book::{
    Account, Book, Command, DurablePages, Journal, Ledger, MemStorage, Posting, Transfer,
};
use laicai_core::Units;

use crate::overlay::Overlay;

/// One row: a value for each column, or nothing.
pub type Row = Vec<Option<String>>;

/// A table function: its name, its columns with their DuckDB types, and
/// whether it takes `history`.
pub struct Table {
    /// The name, after `laicai.`.
    pub name: &'static str,
    /// Each column and the type it is cast to.
    pub columns: &'static [(&'static str, &'static str)],
    /// Whether settled history can be named too.
    pub history: bool,
}

/// One row on the journal as a whole.
pub const JOURNAL: Table = Table {
    name: "journal",
    columns: &[
        ("commands", "UBIGINT"),
        ("accounts", "UBIGINT"),
        ("postings", "UBIGINT"),
        ("clock", "UBIGINT"),
        ("torn_bytes", "UBIGINT"),
        ("holds", "BOOLEAN"),
        ("state", "VARCHAR"),
    ],
    history: false,
};

/// Every account and what stands in it.
pub const ACCOUNTS: Table = Table {
    name: "accounts",
    columns: &[
        ("id", "UHUGEINT"),
        ("cell", "UINTEGER"),
        ("ledger", "UINTEGER"),
        ("unit", "VARCHAR"),
        ("decimals", "UTINYINT"),
        ("code", "USMALLINT"),
        ("purpose", "VARCHAR"),
        ("debits_pending", "HUGEINT"),
        ("debits_posted", "HUGEINT"),
        ("credits_pending", "HUGEINT"),
        ("credits_posted", "HUGEINT"),
        ("balance", "HUGEINT"),
        ("opened", "UBIGINT"),
    ],
    history: false,
};

/// Every transfer the journal holds, as it was asked for, taken or
/// refused. `amount` is what the command said: a `post_pending` of zero
/// means all that was reserved, and what then settled is in the
/// postings. `asked_at` is the time of the batch it came in.
pub const TRANSFERS: Table = Table {
    name: "transfers",
    columns: &[
        ("command", "UBIGINT"),
        ("asked_at", "UBIGINT"),
        ("id", "UHUGEINT"),
        ("debit", "UHUGEINT"),
        ("credit", "UHUGEINT"),
        ("amount", "HUGEINT"),
        ("ledger", "UINTEGER"),
        ("unit", "VARCHAR"),
        ("decimals", "UTINYINT"),
        ("code", "USMALLINT"),
        ("purpose", "VARCHAR"),
        ("effective", "DATE"),
        ("pending_id", "UHUGEINT"),
        ("linked", "BOOLEAN"),
        ("pending", "BOOLEAN"),
        ("post_pending", "BOOLEAN"),
        ("void_pending", "BOOLEAN"),
        ("timeout", "UBIGINT"),
        ("user_data", "UHUGEINT"),
        ("refused", "VARCHAR"),
    ],
    history: false,
};

/// Every settled movement.
pub const POSTINGS: Table = Table {
    name: "postings",
    columns: &[
        ("transfer", "UHUGEINT"),
        ("debit", "UHUGEINT"),
        ("credit", "UHUGEINT"),
        ("amount", "HUGEINT"),
        ("unit", "VARCHAR"),
        ("decimals", "UTINYINT"),
        ("effective", "DATE"),
        ("known", "UBIGINT"),
    ],
    history: true,
};

/// All of them.
pub const TABLES: [&Table; 4] = [&JOURNAL, &ACCOUNTS, &TRANSFERS, &POSTINGS];

impl Table {
    /// The rows, from the journal at `journal` and, where it is named,
    /// the settled history in `history`.
    pub fn rows(&self, journal: &str, history: Option<&str>) -> Result<Vec<Row>, String> {
        let bytes = std::fs::read(journal).map_err(|e| format!("{journal}: {e}"))?;
        match (self.name, history) {
            ("postings", Some(history)) => settled(journal, bytes, history),
            ("postings", None) => {
                let (book, _) = replayed(journal, bytes)?;
                let mut found: Vec<Posting> = book.postings().copied().collect();
                Ok(postings(&mut found, |id| {
                    book.account(id).map(|a| a.ledger)
                }))
            }
            ("accounts", _) => Ok(replayed(journal, bytes)?
                .0
                .accounts()
                .map(account)
                .collect()),
            ("transfers", _) => transfers(journal, bytes),
            _ => {
                let (book, found) = replayed(journal, bytes)?;
                Ok(vec![vec![
                    text(found.commands),
                    text(book.accounts().count()),
                    text(book.postings().len()),
                    text(book.clock()),
                    text(found.torn_bytes),
                    text(book.check().is_ok()),
                    Some(book.digest().to_hex()),
                ]])
            }
        }
    }
}

/// A value as a cell that is never empty.
#[allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
fn text(value: impl ToString) -> Option<String> {
    Some(value.to_string())
}

/// What a journal held besides its commands.
struct Found {
    commands: usize,
    torn_bytes: u64,
}

/// The commands of a journal, read from a copy in memory: opening the
/// file itself would cut a torn tail off, and a reader changes nothing.
fn commands(journal: &str, bytes: Vec<u8>) -> Result<(Vec<Command>, u64), String> {
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| format!("{journal}: {e}"))?;
    Ok((found.commands, found.torn_bytes))
}

fn replayed(journal: &str, bytes: Vec<u8>) -> Result<(Book, Found), String> {
    let (commands, torn_bytes) = commands(journal, bytes)?;
    let mut book = Book::new();
    for command in &commands {
        book.execute(command);
    }
    let found = Found {
        commands: commands.len(),
        torn_bytes,
    };
    Ok((book, found))
}

/// What a ledger counts, and how many of an amount's last digits come
/// after the decimal point.
fn unit(ledger: Ledger) -> (String, Option<u32>) {
    if let Some(currency) = ledger.as_currency() {
        (
            currency.code().to_owned(),
            Some(u32::from(currency.exponent())),
        )
    } else if let Some(instrument) = ledger.as_instrument() {
        (instrument.to_string(), Some(Units::ONE.0.ilog10()))
    } else {
        (format!("ledger:{}", ledger.0), None)
    }
}

/// What a code says an account or a transfer is for.
fn purpose(of: u16) -> Option<String> {
    let name = match of {
        code::CASH => "cash",
        code::POSITION => "position",
        code::COST_BASIS => "cost basis",
        code::SPLIT => "split",
        code::INCOME => "income",
        code::GAINS => "gains",
        code::TAX_WITHHELD => "tax withheld",
        code::FEES => "fees",
        code::CAPITAL => "capital",
        code::EXTERNAL => "external",
        code::PAID_IN => "paid in",
        code::DISTRIBUTED => "distributed",
        code::COMMITTED => "committed",
        code::UNFUNDED => "unfunded",
        code::DRAWN => "drawn",
        _ => return None,
    };
    Some(name.to_owned())
}

/// A `yyyymmdd` day as DuckDB reads one. A transfer without a day has
/// none here.
fn day(effective: u32) -> Option<String> {
    (effective != 0 && effective != u32::MAX).then(|| {
        format!(
            "{:04}-{:02}-{:02}",
            effective / 10_000,
            effective / 100 % 100,
            effective % 100
        )
    })
}

fn account(account: &Account) -> Row {
    let (counts, decimals) = unit(account.ledger);
    vec![
        text(account.id.0),
        text(account.cell.0),
        text(account.ledger.0),
        Some(counts),
        decimals.map(|d| d.to_string()),
        text(account.code),
        purpose(account.code),
        text(account.debits_pending),
        text(account.debits_posted),
        text(account.credits_pending),
        text(account.credits_posted),
        text(account.credit_balance()),
        text(account.timestamp),
    ]
}

fn transfers(journal: &str, bytes: Vec<u8>) -> Result<Vec<Row>, String> {
    let (commands, _) = commands(journal, bytes)?;
    let mut book = Book::new();
    let mut rows = Vec::new();
    for (place, command) in commands.iter().enumerate() {
        let reply = book.execute(command);
        let Command::CreateTransfers { now, transfers } = command else {
            continue;
        };
        let refusals: BTreeMap<usize, String> = reply
            .transfer_errors
            .iter()
            .map(|(at, why)| (*at, format!("{why:?}")))
            .collect();
        for (index, transfer) in transfers.iter().enumerate() {
            let refused = refusals.get(&index).cloned();
            rows.push(transfer_row(place, *now, transfer, refused));
        }
    }
    Ok(rows)
}

fn transfer_row(place: usize, now: u64, transfer: &Transfer, refused: Option<String>) -> Row {
    let (counts, decimals) = unit(transfer.ledger);
    vec![
        text(place),
        text(now),
        text(transfer.id.0),
        text(transfer.debit.0),
        text(transfer.credit.0),
        text(transfer.amount),
        text(transfer.ledger.0),
        Some(counts),
        decimals.map(|d| d.to_string()),
        text(transfer.code),
        purpose(transfer.code),
        day(transfer.effective),
        transfer.pending_id.map(|id| id.0.to_string()),
        text(transfer.flags.linked),
        text(transfer.flags.pending),
        text(transfer.flags.post_pending),
        text(transfer.flags.void_pending),
        text(transfer.timeout),
        text(transfer.user_data),
        refused,
    ]
}

/// Postings as rows, in the order the book learned of them.
fn postings(
    found: &mut [Posting],
    ledger: impl Fn(laicai_core::AccountId) -> Option<Ledger>,
) -> Vec<Row> {
    found.sort_unstable_by_key(|p| (p.timestamp, p.transfer));
    found
        .iter()
        .map(|posting| {
            let (counts, decimals) = ledger(posting.debit).map_or((None, None), |ledger| {
                let (counts, decimals) = unit(ledger);
                (Some(counts), decimals)
            });
            vec![
                text(posting.transfer.0),
                text(posting.debit.0),
                text(posting.credit.0),
                text(posting.amount),
                counts,
                decimals.map(|d| d.to_string()),
                day(posting.effective),
                text(posting.timestamp),
            ]
        })
        .collect()
}

/// The postings of a book whose settled history is in `history`: the
/// pages are read where they lie, and what the journal holds beyond
/// their checkpoint is replayed onto them in memory.
fn settled(journal: &str, bytes: Vec<u8>, history: &str) -> Result<Vec<Row>, String> {
    let disk = Overlay::open(history).map_err(|e| format!("{history}: {e}"))?;
    // One thread: a query is not a server, and what is read is the same.
    let sizes = Sizes {
        threads: false,
        ..Sizes::default()
    };
    let pages = DurablePages::open(MemStorage { bytes }, Arc::new(disk), sizes)
        .map_err(|e| format!("{history}, with {journal}: {e}"))?;
    let book = pages.book();
    let mut found = Vec::new();
    for account in book.memory().accounts() {
        for posting in book.postings_of(account.id) {
            let posting = posting.map_err(|e| format!("{history}: {e}"))?;
            // Each is in two accounts' chains.
            if posting.debit == account.id {
                found.push(posting);
            }
        }
    }
    Ok(postings(&mut found, |id| {
        book.account(id).map(|a| a.ledger)
    }))
}
