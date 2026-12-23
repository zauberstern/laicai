//! `laicai follow`: the copy grows only by what was checked.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use laicai_book::{Account, Command, DurableBook, Ledger, MemStorage, Transfer, code};
use laicai_core::{AccountId, CellId, Currency, TransferId};

const EUR: Ledger = Ledger::currency(Currency::EUR);

/// A journal of two accounts and `payments` transfers of `amount` between them.
fn journal(payments: u128, amount: u128) -> Vec<u8> {
    let (mut book, _) = DurableBook::open(MemStorage::default()).unwrap();
    let accounts = (1..=2)
        .map(|id| Account::new(AccountId(id), CellId(1), EUR, code::CASH))
        .collect();
    book.submit(&Command::CreateAccounts { now: 1, accounts })
        .unwrap();
    for id in 1..=payments {
        let pay = Transfer::new(
            TransferId(id),
            AccountId(1),
            AccountId(2),
            amount,
            EUR,
            20_260_101,
        );
        book.submit(&Command::CreateTransfers {
            now: 10 + u64::try_from(id).unwrap(),
            transfers: vec![pay],
        })
        .unwrap();
    }
    book.journal_mut().storage().bytes.clone()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-follow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn laicai(args: &[&str], stdin: &str) -> (bool, String) {
    use std::io::Write;
    let mut child = Process::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let ran = child.wait_with_output().unwrap();
    let said =
        String::from_utf8_lossy(&ran.stdout).into_owned() + &String::from_utf8_lossy(&ran.stderr);
    (ran.status.success(), said)
}

fn follow_journal(source: &Path, copy: &Path) -> (bool, String) {
    laicai(
        &[
            "follow",
            "--journal",
            source.to_str().unwrap(),
            "--to",
            copy.to_str().unwrap(),
        ],
        "",
    )
}

#[test]
fn a_journal_is_copied_as_it_grows_and_never_past_what_is_whole() {
    let dir = scratch("grows");
    let (source, copy) = (dir.join("books.journal"), dir.join("copy"));
    let short = journal(2, 100);
    let long = journal(5, 100);
    assert!(long.starts_with(&short));

    std::fs::write(&source, &short).unwrap();
    let (ok, said) = follow_journal(&source, &copy);
    assert!(ok && said.contains("3 commands"), "{said}");
    assert_eq!(std::fs::read(copy.join("books.journal")).unwrap(), short);

    // The server wrote three more and was caught halfway through a fourth.
    let mut torn = long.clone();
    torn.extend_from_slice(&long[short.len()..short.len() + 9]);
    std::fs::write(&source, &torn).unwrap();
    let (ok, said) = follow_journal(&source, &copy);
    assert!(ok && said.contains("6 commands"), "{said}");
    assert_eq!(std::fs::read(copy.join("books.journal")).unwrap(), long);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_rewritten_or_damaged_journal_is_refused_and_the_copy_kept() {
    let dir = scratch("rewritten");
    let (source, copy) = (dir.join("books.journal"), dir.join("copy"));
    let honest = journal(3, 100);
    std::fs::write(&source, &honest).unwrap();
    assert!(follow_journal(&source, &copy).0);

    // The same history with other amounts in it: every frame checks out,
    // and it is not what was copied.
    std::fs::write(&source, journal(4, 999)).unwrap();
    let (ok, said) = follow_journal(&source, &copy);
    assert!(!ok && said.contains("history was rewritten"), "{said}");

    // A flipped bit in the middle, with good frames after it.
    let mut damaged = journal(5, 100);
    damaged[honest.len() / 2] ^= 0x10;
    std::fs::write(&source, damaged).unwrap();
    let (ok, said) = follow_journal(&source, &copy);
    assert!(!ok && said.contains("nothing was copied"), "{said}");

    assert_eq!(std::fs::read(copy.join("books.journal")).unwrap(), honest);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_is_copied_only_under_the_notary_that_signed_it() {
    let dir = scratch("archive");
    let (source, copy) = (dir.join("answers.log"), dir.join("copy"));
    let (_, token) = laicai(&["token", "--cell", "1", "--demo-keys"], "");
    let token = token.lines().find(|l| l.starts_with("lcap")).unwrap();
    let ask =
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nav","arguments":{}}}"#;
    let serve = [
        "serve",
        "--demo-keys",
        "--token",
        token,
        "--archive",
        source.to_str().unwrap(),
    ];
    let (ok, said) = laicai(&serve, &format!("{ask}\n{ask}\n"));
    assert!(ok, "{said}");
    let notary = said
        .lines()
        .find_map(|l| l.split("notary ").nth(1))
        .unwrap()
        .trim()
        .to_owned();

    let follow = |key: &str| {
        laicai(
            &[
                "follow",
                "--archive",
                source.to_str().unwrap(),
                "--notary",
                key,
                "--to",
                copy.to_str().unwrap(),
            ],
            "",
        )
    };
    let stranger = "3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29";
    let (ok, said) = follow(stranger);
    assert!(!ok && said.contains("nothing was copied"), "{said}");
    assert!(!copy.join("answers.log").exists());

    let (ok, said) = follow(&notary);
    assert!(ok && said.contains("4 entries"), "{said}");
    assert_eq!(
        std::fs::read(copy.join("answers.log")).unwrap(),
        std::fs::read(&source).unwrap()
    );
    let _ = std::fs::remove_dir_all(dir);
}
