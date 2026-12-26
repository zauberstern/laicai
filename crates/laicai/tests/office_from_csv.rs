//! What the spreadsheet script writes is an office the binary opens.

use std::path::Path;
use std::process::Command;

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn room(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "laicai-office-from-csv-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn script(args: &[&str]) -> std::process::Output {
    Command::new("python3")
        .arg(Path::new(ROOT).join("scripts/office_from_csv.py"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn the_fictional_spreadsheet_becomes_an_office_the_binary_checks() {
    let dir = room("example");
    let office = dir.join("office.json");
    let examples = Path::new(ROOT).join("examples/spreadsheet");
    let (clients, instruments, holdings) = (
        examples.join("clients.csv"),
        examples.join("instruments.csv"),
        examples.join("holdings.csv"),
    );
    let made = script(&[
        "--as-of",
        "2025-01-02",
        "--output",
        office.to_str().unwrap(),
        clients.to_str().unwrap(),
        instruments.to_str().unwrap(),
        holdings.to_str().unwrap(),
    ]);
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let checked = Command::new(LAICAI)
        .args(["check-office", office.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let said = String::from_utf8_lossy(&checked.stdout);
    assert!(
        said.contains("2 clients, 3 instruments, 3 issuers"),
        "{said}"
    );
}

#[test]
fn a_holding_for_a_client_the_spreadsheet_lacks_is_refused() {
    let dir = room("unknown-client");
    let holdings = dir.join("holdings.csv");
    std::fs::write(&holdings, "cell,isin,units,cost\n9,DE000KST0001,1,1.00\n").unwrap();
    let examples = Path::new(ROOT).join("examples/spreadsheet");
    let clients = examples.join("clients.csv");
    let instruments = examples.join("instruments.csv");
    let made = script(&[
        "--as-of",
        "2025-01-02",
        clients.to_str().unwrap(),
        instruments.to_str().unwrap(),
        holdings.to_str().unwrap(),
    ]);
    assert!(!made.status.success(), "the script should refuse this row");
    let why = String::from_utf8_lossy(&made.stderr);
    assert!(
        why.contains("holdings.csv:2") && why.contains("cell"),
        "{why}"
    );
}
