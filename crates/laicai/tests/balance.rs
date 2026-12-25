//! `laicai balance`, beside a journal and the history kept from it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;

use laicai_book::store::Sizes;
use laicai_book::store::disk::FileDisk;
use laicai_book::{Account, Command, DurablePages, FileStorage, Ledger, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);

fn pay(id: u128, debit: u128, credit: u128, amount: u128) -> Transfer {
    let (debit, credit) = (AccountId(debit), AccountId(credit));
    Transfer::new(TransferId(id), debit, credit, amount, EUR, 20_260_101)
}

/// Ten accounts and 3,000 payments, each account paying the next, with a
/// checkpoint somewhere before the end.
fn written(dir: &Path) {
    let journal = FileStorage::open(&dir.join("books.journal")).unwrap();
    let disk = Arc::new(FileDisk::open(&dir.join("history")).unwrap());
    let sizes = Sizes {
        stretch: 700,
        threads: false,
        ..Sizes::default()
    };
    let mut book = DurablePages::open(journal, disk, sizes).unwrap();
    let accounts = (1..=10)
        .map(|id| Account::new(AccountId(id), CellId(1), EUR, code::CASH))
        .collect();
    book.submit(&Command::CreateAccounts { now: 1, accounts })
        .unwrap();
    for batch in 0..30 {
        let transfers = (0..100)
            .map(|n| {
                pay(
                    batch * 100 + n + 1,
                    n % 10 + 1,
                    (n + 1) % 10 + 1,
                    n % 10 + 1,
                )
            })
            .collect();
        let now = 1_000 * (u64::try_from(batch).unwrap() + 1);
        book.submit(&Command::CreateTransfers { now, transfers })
            .unwrap();
    }
}

fn balance(dir: &Path, account: &str, with_history: bool) -> (bool, String) {
    let mut run = Process::new(env!("CARGO_BIN_EXE_laicai"));
    run.current_dir(dir)
        .args(["balance", "books.journal", "--account", account]);
    if with_history {
        run.args(["--history", "history"]);
    }
    let ran = run.output().unwrap();
    let said =
        String::from_utf8_lossy(&ran.stdout).into_owned() + &String::from_utf8_lossy(&ran.stderr);
    (ran.status.success(), said)
}

fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    [dir.to_owned(), dir.join("history")]
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| (path.clone(), std::fs::read(path).unwrap()))
        .collect()
}

#[test]
fn a_balance_is_read_without_the_rest_and_without_touching_anything() {
    let dir = std::env::temp_dir().join(format!("laicai-balance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!balance(&dir, "1", false).0);
    assert!(!dir.join("books.journal").exists());

    written(&dir);
    let before = files(&dir);
    assert!(before.contains_key(&dir.join("history").join("checkpoint")));
    // Account 4 is paid 3 and pays 4, three hundred times each.
    let holds = "account 4 of client 1: credits 900, debits 1200, balance -300\n";
    let (done, said) = balance(&dir, "4", true);
    assert!(done && said.starts_with(holds), "{said}");
    assert!(said.contains("the last checkpoint and"), "{said}");
    let (done, said) = balance(&dir, "4", false);
    assert!(done && said.starts_with(holds), "{said}");
    assert!(said.contains("the whole journal"), "{said}");
    let (done, said) = balance(&dir, "11", true);
    assert!(!done && said.contains("there is no account 11"), "{said}");
    assert!(files(&dir).eq(&before), "something was written");

    // A page it needs is damaged, and it says so rather than guess.
    for (path, bytes) in &before {
        if path.starts_with(dir.join("history")) {
            let mut bytes = bytes.clone();
            let half = bytes.len() / 2;
            bytes[half..].fill(0xA5);
            std::fs::write(path, bytes).unwrap();
        }
    }
    let (done, said) = balance(&dir, "4", true);
    assert!(!done && said.contains("history"), "{said}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_journal_cut_off_in_a_batch_is_read_whole_and_left_alone() {
    let dir = std::env::temp_dir().join(format!("laicai-balance-torn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    written(&dir);
    let journal = dir.join("books.journal");
    let mut bytes = std::fs::read(&journal).unwrap();
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    bytes.truncate(bytes.len() - 3);
    std::fs::write(&journal, &bytes).unwrap();
    let (done, said) = balance(&dir, "4", true);
    let holds = "account 4 of client 1: credits 870, debits 1160, balance -290\n";
    assert!(done && said.starts_with(holds), "{said}");
    assert!(said.contains("the whole journal"), "{said}");
    assert_eq!(std::fs::read(&journal).unwrap(), bytes);
    std::fs::remove_dir_all(&dir).unwrap();
}
