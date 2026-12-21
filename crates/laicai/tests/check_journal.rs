//! `laicai check-journal`, on journals good, torn and damaged.

use std::process::Command as Process;

use laicai_book::{Account, Command, DurableBook, Ledger, MemStorage, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);

/// A small journal, and the digest of the book it rebuilds.
fn journal() -> (Vec<u8>, String) {
    let (mut book, _) = DurableBook::open(MemStorage::default()).unwrap();
    let accounts = (1..=2)
        .map(|id| Account::new(AccountId(id), CellId(1), EUR, code::CASH))
        .collect();
    book.submit(&Command::CreateAccounts { now: 1, accounts })
        .unwrap();
    for id in 1..=3 {
        let pay = Transfer::new(
            TransferId(id),
            AccountId(1),
            AccountId(2),
            100,
            EUR,
            20_260_101,
        );
        book.submit(&Command::CreateTransfers {
            now: 10 + u64::try_from(id).unwrap(),
            transfers: vec![pay],
        })
        .unwrap();
    }
    let digest = book.book().digest().to_hex();
    (book.journal_mut().storage().bytes.clone(), digest)
}

/// Runs the checker on `bytes` and returns whether it passed and what it
/// said, with the file's bytes afterwards.
fn check(name: &str, bytes: &[u8]) -> (bool, String, Vec<u8>) {
    let path = std::env::temp_dir().join(format!("laicai-{name}-{}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let ran = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(["check-journal", path.to_str().unwrap()])
        .output()
        .unwrap();
    let said =
        String::from_utf8_lossy(&ran.stdout).into_owned() + &String::from_utf8_lossy(&ran.stderr);
    let after = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    (ran.status.success(), said, after)
}

#[test]
fn a_journal_is_replayed_checked_and_summed_up_in_one_digest() {
    let (bytes, digest) = journal();
    let (passed, said, _) = check("good", &bytes);
    assert!(passed, "{said}");
    assert!(
        said.contains("4 commands, 2 accounts, 3 postings"),
        "{said}"
    );
    assert!(said.contains(&digest), "{said}");
}

#[test]
fn a_torn_tail_is_reported_and_left_alone() {
    let (mut bytes, digest) = journal();
    bytes.truncate(bytes.len() - 3);
    let (passed, said, after) = check("torn", &bytes);
    assert!(passed, "{said}");
    assert!(
        said.contains("3 commands, 2 accounts, 2 postings"),
        "{said}"
    );
    assert!(said.contains("torn"), "{said}");
    assert!(!said.contains(&digest));
    // Checking is reading. The file is as it was.
    assert_eq!(after, bytes);
}

#[test]
fn damage_in_the_middle_fails_the_check() {
    let (mut bytes, _) = journal();
    bytes[45] ^= 1;
    let (passed, said, _) = check("damaged", &bytes);
    assert!(!passed);
    assert!(said.contains("damaged at byte 0"), "{said}");
}
