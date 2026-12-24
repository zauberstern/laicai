//! laicai's records as DuckDB tables.
//!
//! ```sql
//! LOAD 'laicai.duckdb_extension';
//! SELECT * FROM laicai_journal('books.journal');
//! SELECT * FROM laicai_accounts('books.journal');
//! SELECT * FROM laicai_transfers('books.journal');
//! SELECT * FROM laicai_postings('books.journal');
//! SELECT * FROM laicai_postings('books.journal', history := 'history');
//! ```
//!
//! The files are read where they lie and never written to. See
//! `docs/decisions/0040-records-as-tables.md` for what the tables are
//! and what they are not.

pub mod overlay;
pub mod rows;

use std::error::Error;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use duckdb::core::{DataChunkHandle, Inserter, LogicalTypeHandle, LogicalTypeId};
use duckdb::vtab::{BindInfo, InitInfo, TableFunctionInfo, VTab};

use rows::{Row, TABLES, Table};

/// Rows DuckDB takes at a time.
const AT_A_TIME: usize = 2048;

/// A table's rows, worked out when the query is planned.
pub struct Bound {
    rows: Vec<Row>,
}

/// How far a scan has come.
pub struct Scan {
    next: AtomicUsize,
}

fn varchar() -> LogicalTypeHandle {
    LogicalTypeHandle::from(LogicalTypeId::Varchar)
}

fn bind(table: &Table, bind: &BindInfo) -> Result<Bound, Box<dyn Error>> {
    for (name, _) in table.columns {
        bind.add_result_column(name, varchar());
    }
    let journal = bind.get_parameter(0).to_string();
    let history = bind
        .get_named_parameter("history")
        .filter(|named| !named.is_null())
        .map(|named| named.to_string());
    Ok(Bound {
        rows: table.rows(&journal, history.as_deref())?,
    })
}

fn scan(bound: &Bound, scan: &Scan, output: &mut DataChunkHandle) {
    let from = scan.next.fetch_add(AT_A_TIME, Ordering::Relaxed);
    let rows = bound.rows.get(from..).unwrap_or_default();
    let rows = &rows[..rows.len().min(AT_A_TIME)];
    for column in 0..output.num_columns() {
        let mut vector = output.flat_vector(column);
        for (place, row) in rows.iter().enumerate() {
            match &row[column] {
                Some(value) => vector.insert(place, value.as_str()),
                None => vector.set_null(place),
            }
        }
    }
    output.set_len(rows.len());
}

macro_rules! table {
    ($(#[$doc:meta])* $name:ident, $table:expr) => {
        $(#[$doc])*
        pub struct $name;

        impl VTab for $name {
            type InitData = Scan;
            type BindData = Bound;

            fn bind(info: &BindInfo) -> Result<Bound, Box<dyn Error>> {
                bind(&$table, info)
            }

            fn init(_: &InitInfo) -> Result<Scan, Box<dyn Error>> {
                Ok(Scan {
                    next: AtomicUsize::new(0),
                })
            }

            fn func(
                func: &TableFunctionInfo<Self>,
                output: &mut DataChunkHandle,
            ) -> Result<(), Box<dyn Error>> {
                scan(func.get_bind_data(), func.get_init_data(), output);
                Ok(())
            }

            fn parameters() -> Option<Vec<LogicalTypeHandle>> {
                Some(vec![varchar()])
            }

            fn named_parameters() -> Option<Vec<(String, LogicalTypeHandle)>> {
                $table
                    .history
                    .then(|| vec![("history".to_owned(), varchar())])
            }
        }
    };
}

table!(
    /// `laicai_journal_text`.
    JournalTable,
    rows::JOURNAL
);
table!(
    /// `laicai_accounts_text`.
    AccountsTable,
    rows::ACCOUNTS
);
table!(
    /// `laicai_transfers_text`.
    TransfersTable,
    rows::TRANSFERS
);
table!(
    /// `laicai_postings_text`.
    PostingsTable,
    rows::POSTINGS
);

/// The statement that makes `laicai_<name>`, which gives each column of
/// `laicai_<name>_text` its type.
pub fn typed(table: &Table) -> String {
    let mut sql = format!("CREATE OR REPLACE MACRO laicai_{}(journal", table.name);
    if table.history {
        sql.push_str(", history := NULL");
    }
    sql.push_str(") AS TABLE SELECT ");
    for (place, (name, kind)) in table.columns.iter().enumerate() {
        let comma = if place == 0 { "" } else { ", " };
        let _ = write!(sql, "{comma}CAST(\"{name}\" AS {kind}) AS \"{name}\"");
    }
    let _ = write!(sql, " FROM laicai_{}_text(journal", table.name);
    if table.history {
        sql.push_str(", history := history");
    }
    sql.push_str(");");
    sql
}

/// The one place with unsafe code in it, none of it written here: the
/// C entry point that DuckDB's macro makes of the function below.
#[allow(unsafe_code, clippy::needless_pass_by_value)]
mod entry {
    use std::error::Error;

    use duckdb::{Connection, duckdb_entrypoint_c_api};

    use super::{AccountsTable, JournalTable, PostingsTable, TABLES, TransfersTable, typed};

    /// What DuckDB calls when the extension is loaded.
    #[duckdb_entrypoint_c_api(ext_name = "laicai", min_duckdb_version = "v1.2.0")]
    pub fn extension_entrypoint(con: Connection) -> Result<(), Box<dyn Error>> {
        con.register_table_function::<JournalTable>("laicai_journal_text")?;
        con.register_table_function::<AccountsTable>("laicai_accounts_text")?;
        con.register_table_function::<TransfersTable>("laicai_transfers_text")?;
        con.register_table_function::<PostingsTable>("laicai_postings_text")?;
        for table in TABLES {
            con.execute_batch(&typed(table))?;
        }
        Ok(())
    }
}
