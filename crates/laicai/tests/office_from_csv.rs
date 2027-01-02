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
        "--fx",
        "USD=EUR:0.92",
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
    assert_eq!(
        said,
        format!(
            "{}: 2 clients, 3 instruments, 3 issuers; the book opens with 16 commands, 46 accounts and 13 postings, and every invariant holds\nstate d57c75af72bde9ea952d88114bc0e39071656d42278a4375fd4340fadce0d6ee\n",
            office.display()
        )
    );
}

#[test]
fn a_semicolon_spreadsheet_writes_the_same_office() {
    let dir = room("semicolon");
    let examples = Path::new(ROOT).join("examples/spreadsheet");
    let mut paths = Vec::new();
    for name in ["clients.csv", "instruments.csv", "holdings.csv"] {
        let text = std::fs::read_to_string(examples.join(name)).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text.replace(',', ";")).unwrap();
        paths.push(path.to_str().unwrap().to_string());
    }
    let comma = script(&[
        "--as-of",
        "2025-01-02",
        "--fx",
        "USD=EUR:0.92",
        examples.join("clients.csv").to_str().unwrap(),
        examples.join("instruments.csv").to_str().unwrap(),
        examples.join("holdings.csv").to_str().unwrap(),
    ]);
    assert!(
        comma.status.success(),
        "{}",
        String::from_utf8_lossy(&comma.stderr)
    );
    let semicolon = script(&[
        "--as-of",
        "2025-01-02",
        "--fx",
        "USD=EUR:0.92",
        paths[0].as_str(),
        paths[1].as_str(),
        paths[2].as_str(),
    ]);
    assert!(
        semicolon.status.success(),
        "{}",
        String::from_utf8_lossy(&semicolon.stderr)
    );
    assert_eq!(semicolon.stdout, comma.stdout);
}

#[test]
fn a_spreadsheet_that_is_not_utf8_is_refused_plainly() {
    let dir = room("latin1");
    let clients = dir.join("clients.csv");
    let mut bytes = b"cell,name,base,cash,sensitive\n1,Caf".to_vec();
    bytes.push(0xe9);
    bytes.extend_from_slice(b" SA,EUR,100.00,\n");
    std::fs::write(&clients, bytes).unwrap();
    let examples = Path::new(ROOT).join("examples/spreadsheet");
    let made = script(&[
        "--as-of",
        "2025-01-02",
        clients.to_str().unwrap(),
        examples.join("instruments.csv").to_str().unwrap(),
        examples.join("holdings.csv").to_str().unwrap(),
    ]);
    assert!(!made.status.success(), "the script should refuse this file");
    let why = String::from_utf8_lossy(&made.stderr);
    assert!(
        why.contains("not UTF-8") && why.contains("CSV UTF-8") && !why.contains("Traceback"),
        "{why}"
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
