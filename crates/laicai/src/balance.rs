//! `laicai balance`: what one account holds.
//!
//! It takes the account from the last checkpoint and looks through the
//! journal's end for whatever has happened to it since, so it is as quick
//! after ten million payments as after a thousand. Where that is not enough
//! to be sure it reads the whole journal. It changes nothing, and a server
//! can be writing to the same files.

use std::path::Path;
use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Account, Answer, Book, FileStorage, Journal, MemStorage, Starting};
use laicai_core::AccountId;

use crate::flag;

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let journal = args.first().ok_or("which journal?")?;
    let id = flag(args, "--account").ok_or("--account is required")?;
    let id = id
        .parse()
        .map(AccountId)
        .map_err(|_| format!("--account wants a number, got `{id}`"))?;
    let history = flag(args, "--history");
    // To open the history would make it.
    for path in [Some(journal.as_str()), history].into_iter().flatten() {
        std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
    }
    let (account, whole) = match glance(journal, history, id)? {
        Answer::Account(account) => (Some(account), history.is_none()),
        Answer::NoAccount => (None, true),
        Answer::NotYet => (replayed(journal, id)?, true),
    };
    let account = account.ok_or_else(|| format!("{journal}: there is no account {}", id.0))?;
    println!(
        "account {} of client {}: credits {}, debits {}, balance {}",
        id.0,
        account.cell.0,
        account.credits_posted,
        account.debits_posted,
        account.credit_balance()
    );
    if account.credits_pending > 0 || account.debits_pending > 0 {
        println!(
            "reserved: credits {}, debits {}",
            account.credits_pending, account.debits_pending
        );
    }
    let from = if whole {
        "the whole journal"
    } else {
        "the last checkpoint and the journal since"
    };
    println!("from {from}, not compared with a signed log");
    Ok(())
}

fn glance(journal: &str, history: Option<&str>, id: AccountId) -> Result<Answer, String> {
    let storage = FileStorage::look(Path::new(journal)).map_err(|e| format!("{journal}: {e}"))?;
    let Some(dir) = history else {
        let early = Starting::journal(storage).map_err(|e| format!("{journal}: {e}"))?;
        return early.glance(id).map_err(|e| format!("{journal}: {e}"));
    };
    let disk = FileDisk::open(Path::new(dir)).map_err(|e| format!("{dir}: {e}"))?;
    let early = Starting::pages(storage, Arc::new(disk), Sizes::default());
    early
        .map_err(|e| format!("{dir}: {e}"))?
        .glance(id)
        .map_err(|e| format!("{dir}: {e}"))
}

/// On a copy in memory, as `check-journal` does, so that nothing is cut off.
fn replayed(path: &str, id: AccountId) -> Result<Option<Account>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let (_, found) = Journal::open(MemStorage { bytes }).map_err(|e| format!("{path}: {e}"))?;
    let mut book = Book::new();
    for command in &found.commands {
        book.execute(command);
    }
    Ok(book.account(id).cloned())
}
