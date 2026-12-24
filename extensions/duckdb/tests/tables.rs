//! The tables against what the book itself says, on real files.

use std::path::PathBuf;

use laicai_book::Book;
use laicai_core::AccountId;
use laicai_duckdb::fixture::{commands, written};
use laicai_duckdb::rows::{ACCOUNTS, JOURNAL, POSTINGS, Row, TABLES, TRANSFERS};
use laicai_duckdb::typed;

/// A directory of its own for one test.
fn room(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-duckdb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn column(table: &laicai_duckdb::rows::Table, name: &str) -> usize {
    table.columns.iter().position(|(n, _)| *n == name).unwrap()
}

#[test]
fn the_tables_say_what_the_book_says() {
    let dir = room("book");
    let commands = commands(1_000);
    let (journal, _) = written(&dir, &commands);
    let mut book = Book::new();
    for command in &commands {
        book.execute(command);
    }

    let said = JOURNAL.rows(&journal, None).unwrap();
    assert_eq!(said.len(), 1);
    let cell = |name: &str| said[0][column(&JOURNAL, name)].clone().unwrap();
    assert_eq!(cell("commands"), commands.len().to_string());
    assert_eq!(cell("accounts"), "5");
    assert_eq!(cell("postings"), book.postings().len().to_string());
    assert_eq!(cell("holds"), "true");
    assert_eq!(cell("state"), book.digest().to_hex());

    let accounts = ACCOUNTS.rows(&journal, None).unwrap();
    assert_eq!(accounts.len(), 5);
    for row in &accounts {
        let get = |name: &str| row[column(&ACCOUNTS, name)].clone();
        let id: u128 = get("id").unwrap().parse().unwrap();
        let account = book.account(AccountId(id)).unwrap();
        assert_eq!(
            get("balance").unwrap(),
            account.credit_balance().to_string()
        );
        assert_eq!(get("cell").unwrap(), account.cell.0.to_string());
        assert_eq!(
            get("debits_pending").unwrap(),
            account.debits_pending.to_string()
        );
    }
    let named = |id: &str, name: &str| {
        let row = accounts
            .iter()
            .find(|row| row[0].as_deref() == Some(id))
            .unwrap();
        row[column(&ACCOUNTS, name)].clone()
    };
    // Euros have two decimals and units of an instrument six.
    assert_eq!(named("2", "unit").as_deref(), Some("EUR"));
    assert_eq!(named("2", "decimals").as_deref(), Some("2"));
    assert_eq!(named("2", "purpose").as_deref(), Some("cash"));
    assert_eq!(named("5", "unit").as_deref(), Some("inst:7"));
    assert_eq!(named("5", "decimals").as_deref(), Some("6"));
    assert_eq!(named("5", "balance").as_deref(), Some("12500000"));
    assert_eq!(named("2", "debits_pending").as_deref(), Some("700"));

    // Every transfer of the journal is a row, the refused one with why.
    let transfers = TRANSFERS.rows(&journal, None).unwrap();
    assert_eq!(transfers.len(), 1_004);
    let get = |row: &Row, name: &str| row[column(&TRANSFERS, name)].clone();
    assert_eq!(get(&transfers[0], "refused"), None);
    assert_eq!(
        get(&transfers[0], "effective").as_deref(),
        Some("2026-01-02")
    );
    assert_eq!(get(&transfers[0], "amount").as_deref(), Some("500000000"));
    assert_eq!(get(&transfers[0], "command").as_deref(), Some("1"));
    assert_eq!(get(&transfers[0], "asked_at").as_deref(), Some("2000"));
    assert_eq!(
        get(&transfers[1], "refused").as_deref(),
        Some("ExceedsCredits")
    );
    assert_eq!(get(&transfers[2], "purpose").as_deref(), Some("position"));
    assert_eq!(get(&transfers[3], "pending").as_deref(), Some("true"));
    assert_eq!(get(&transfers[3], "refused"), None);
    let refused = transfers
        .iter()
        .filter(|row| get(row, "refused").is_some())
        .count();
    assert_eq!(refused, 1);

    // A posting is what settled: not the refusal, not the reservation.
    let postings = POSTINGS.rows(&journal, None).unwrap();
    assert_eq!(postings.len(), 1_002);
    assert_eq!(postings.len(), book.postings().len());
    let sum: u128 = postings
        .iter()
        .filter(|row| row[column(&POSTINGS, "credit")].as_deref() == Some("3"))
        .map(|row| {
            row[column(&POSTINGS, "amount")]
                .clone()
                .unwrap()
                .parse::<u128>()
                .unwrap()
        })
        .sum();
    assert_eq!(sum, book.account(AccountId(3)).unwrap().credits_posted);
    assert_eq!(
        postings[1][column(&POSTINGS, "unit")].as_deref(),
        Some("inst:7")
    );
}

#[test]
fn settled_history_is_read_where_it_lies_and_says_the_same() {
    let dir = room("history");
    // Enough for the book to have let go of most of it, twice over.
    let commands = commands(80_000);
    let (journal, history) = written(&dir, &commands);
    // Every file of a directory, by name, with all that is in it.
    let lying = |dir: &str| {
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().into_string().unwrap();
                (name, std::fs::read(entry.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    };
    let before = (lying(&history), std::fs::read(&journal).unwrap());
    assert!(before.0.len() > 1, "no history was written: {:?}", before.0);

    let from_pages = POSTINGS.rows(&journal, Some(&history)).unwrap();
    let from_journal = POSTINGS.rows(&journal, None).unwrap();
    assert_eq!(from_pages.len(), 80_002);
    assert_eq!(from_journal.len(), 80_002);
    let differs = from_pages
        .iter()
        .zip(&from_journal)
        .position(|(a, b)| a != b);
    assert_eq!(differs, None);
    // Nothing in the directory was added, renamed, removed or grown,
    // and the journal is as it was.
    assert_eq!((lying(&history), std::fs::read(&journal).unwrap()), before);

    // The pages are what was read: with one byte of one run changed,
    // in a copy of the directory, there are no rows.
    let damaged = room("damaged");
    for (name, bytes) in &before.0 {
        let mut bytes = bytes.clone();
        if name.starts_with("run") && bytes.len() > 100 {
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
        }
        std::fs::write(damaged.join(name), bytes).unwrap();
    }
    assert!(before.0.iter().any(|(name, _)| name.starts_with("run")));
    assert!(
        POSTINGS
            .rows(&journal, Some(damaged.to_str().unwrap()))
            .is_err()
    );

    // History that is not this journal's is refused, not read as if.
    let other = room("other");
    let (elsewhere, _) = written(&other, &self::commands(10)[..1]);
    assert!(POSTINGS.rows(&elsewhere, Some(&history)).is_err());
    assert!(POSTINGS.rows(&journal, Some("/nowhere/at/all")).is_err());
    assert!(JOURNAL.rows("/nowhere/at/all", None).is_err());
}

#[test]
fn a_torn_tail_is_counted_and_left_alone() {
    let dir = room("torn");
    let (journal, _) = written(&dir, &commands(20));
    let whole = JOURNAL.rows(&journal, None).unwrap();
    // The last record is cut short, as a crash in the middle of writing
    // it leaves it.
    let mut bytes = std::fs::read(&journal).unwrap();
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    bytes.truncate(bytes.len() - 5);
    std::fs::write(&journal, &bytes).unwrap();
    let torn = JOURNAL.rows(&journal, None).unwrap();
    let cell = |rows: &[Row], name: &str| rows[0][column(&JOURNAL, name)].clone().unwrap();
    assert_eq!(cell(&whole, "torn_bytes"), "0");
    assert_ne!(cell(&torn, "torn_bytes"), "0");
    // The command it was is not counted, and nothing is written back.
    let commands = |rows: &[Row]| cell(rows, "commands").parse::<u64>().unwrap();
    assert_eq!(commands(&torn) + 1, commands(&whole));
    assert_eq!(cell(&torn, "holds"), "true");
    assert_eq!(std::fs::read(&journal).unwrap(), bytes);
}

#[test]
fn every_column_gets_its_type() {
    for table in TABLES {
        let sql = typed(table);
        assert!(sql.starts_with(&format!(
            "CREATE OR REPLACE MACRO laicai.main.{}(journal",
            table.name
        )));
        for (name, kind) in table.columns {
            // A day or an amount that is none is an empty cell, and
            // anything else that does not fit its type is an error.
            let lenient = *name == "effective" || (table.name, *name) == ("transfers", "amount");
            let cast = if lenient { "TRY_CAST" } else { " CAST" };
            assert!(
                sql.contains(&format!("{cast}(\"{name}\" AS {kind}) AS \"{name}\"")),
                "{sql}"
            );
        }
        assert_eq!(sql.contains("history := history"), table.history);
    }
    assert_eq!(
        typed(&JOURNAL),
        "CREATE OR REPLACE MACRO laicai.main.journal(journal) AS TABLE SELECT \
         CAST(\"commands\" AS UBIGINT) AS \"commands\", CAST(\"accounts\" AS UBIGINT) AS \"accounts\", \
         CAST(\"postings\" AS UBIGINT) AS \"postings\", CAST(\"clock\" AS UBIGINT) AS \"clock\", \
         CAST(\"torn_bytes\" AS UBIGINT) AS \"torn_bytes\", CAST(\"holds\" AS BOOLEAN) AS \"holds\", \
         CAST(\"state\" AS VARCHAR) AS \"state\" FROM laicai_journal_text(journal);"
    );
}
