//! What the binary does with files that are not what it was told, with
//! another process on the same files, and with words it does not know.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const OFFICE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/office.json");
const VENUE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/venue.json");

fn room(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-care-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(LAICAI)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

/// A server that listens, and so has its files.
fn serving(dir: &Path, more: &[&str]) -> Child {
    let mut server = Command::new(LAICAI)
        .current_dir(dir)
        .args(["serve", "--listen", "127.0.0.1:0", "--demo-keys"])
        .args(["--office", OFFICE])
        .args(more)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(server.stderr.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("serving")));
    // Read on, so that the server can go on writing.
    std::thread::spawn(move || lines.for_each(drop));
    server
}

#[test]
fn a_file_that_is_no_archive_is_left_as_it_is() {
    let dir = room("wrong-file");
    let circle = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/circle.json");
    let mut books = serving(&dir, &["--journal", "books.journal"]);
    books.kill().unwrap();
    books.wait().unwrap();
    std::fs::write(dir.join("notes"), "what the client told us in March\n").unwrap();
    std::fs::write(dir.join("pins.json"), r#"{ "tools": {} }"#).unwrap();
    // As banks frame them: the first byte is an archive's, and no more.
    std::fs::write(
        dir.join("mt940.sta"),
        "\x01{1:F01NORDDEHHAXXX0000000000}{4:\r\n-}\x03",
    )
    .unwrap();
    // Files of a format whose version is one, and one that goes on in words
    // after what could be an entry.
    std::fs::write(dir.join("v1.bin"), b"\x01\0\0\0\0my own file, version one").unwrap();
    let mut words = vec![1, 64, 0, 0, 0];
    words.extend([b'a'; 119]);
    std::fs::write(dir.join("words.bin"), words).unwrap();
    for file in ["notes", "books.journal", "mt940.sta", "v1.bin", "words.bin"] {
        let before = std::fs::read(dir.join(file)).unwrap();
        assert_ne!(before.len(), 0);
        for command in [
            &["serve", "--listen", "127.0.0.1:0", "--demo-keys"][..],
            &["net", "--circle", circle, "--journal", "new", "--demo-keys"],
        ] {
            let mut args = command.to_vec();
            args.extend(["--archive", file]);
            let ran = run(&dir, &args);
            assert!(!ran.status.success(), "{args:?}");
            assert!(said(&ran).contains("not an archive"), "{}", said(&ran));
            assert!(before == std::fs::read(dir.join(file)).unwrap(), "{args:?}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a crash in the middle of the very first write leaves is no reason
/// to stay away: nobody was told of it.
#[test]
fn a_first_write_that_was_cut_off_is_dropped_and_begun_again() {
    let dir = room("first-write");
    for torn in [
        &[1][..],
        &[1, 0xA0, 1],
        &[1, 0xA0, 1, 0, 0, 7, 7],
        &[0; 512],
    ] {
        std::fs::write(dir.join("log"), torn).unwrap();
        let mut server = serving(&dir, &["--archive", "log"]);
        server.kill().unwrap();
        server.wait().unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_process_writes_a_file_and_any_number_read_it() {
    let dir = room("two-writers");
    let files = ["--journal", "books.journal", "--archive", "answers.log"];
    let mut first = serving(&dir, &files);
    let again = ["serve", "--listen", "127.0.0.1:0", "--demo-keys"];
    for other in [&files[..2], &files[2..], &files] {
        let args = [&again[..], other].concat();
        let ran = run(&dir, &args);
        assert!(!ran.status.success(), "{args:?}");
        assert!(said(&ran).contains("run one at a time"), "{}", said(&ran));
    }
    let ran = run(&dir, &["check-journal", "books.journal"]);
    assert!(ran.status.success(), "{}", said(&ran));
    first.kill().unwrap();
    first.wait().unwrap();

    // The files are free again, also after a process that was killed.
    let mut second = serving(&dir, &files);
    second.kill().unwrap();
    second.wait().unwrap();

    // And a market's journal.
    let market = ["market", "--venue", VENUE, "--journal", "market.journal"];
    let mut open = Command::new(LAICAI)
        .current_dir(&dir)
        .args(market)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        open.stdin.as_ref().unwrap(),
        r#"{{"cancel":{{"trader":1,"order":1}}}}"#
    )
    .unwrap();
    let mut answer = String::new();
    BufReader::new(open.stdout.as_mut().unwrap())
        .read_line(&mut answer)
        .unwrap();
    assert_ne!(answer, "");
    let ran = run(&dir, &market);
    assert!(!ran.status.success());
    assert!(said(&ran).contains("run one at a time"), "{}", said(&ran));
    drop(open.stdin.take());
    assert!(open.wait().unwrap().success());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Two that keep one copy, and a server on a copy that is still kept.
#[test]
fn a_standby_copy_is_kept_by_one() {
    let dir = room("standby");
    let mut server = serving(&dir, &["--journal", "books.journal"]);
    let follow = ["follow", "--journal", "books.journal", "--to", "copy"];
    let mut first = Command::new(LAICAI)
        .current_dir(&dir)
        .args([&follow[..], &["--every", "1"]].concat())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(first.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ran = run(&dir, &follow);
    assert!(!ran.status.success());
    assert!(said(&ran).contains("stop it first"), "{}", said(&ran));
    let mut second = serving(&dir, &["--journal", "copy/books.journal"]);
    assert!(!first.wait().unwrap().success(), "it wrote beside a server");
    for server in [&mut server, &mut second] {
        server.kill().unwrap();
        server.wait().unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_is_not_understood_is_refused_before_anything_is_done() {
    let dir = room("words");
    for args in [
        &[
            "serve",
            "--listen",
            "127.0.0.1:0",
            "--demo-keys",
            "--revokd",
            "x",
        ][..],
        &[
            "serve",
            "--listen",
            "127.0.0.1:0",
            "--demo-keys",
            "--archive",
        ],
        &["token", "--demo-keys", "--cell", "1", "--tll", "60"],
        &["market", "--venue", VENUE, "--journal", "j", "--boook"],
        &["replica", "--to", "nowhere"],
        &["tokn"],
    ] {
        let ran = run(&dir, args);
        assert!(!ran.status.success(), "{args:?}");
        assert!(
            ran.stdout.is_empty() && said(&ran).lines().count() < 4,
            "{}",
            said(&ran)
        );
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    let version = run(&dir, &["--version"]);
    assert_eq!(
        said(&version),
        format!("laicai {}\n", env!("CARGO_PKG_VERSION"))
    );
    let help = said(&run(&dir, &["witness", "--help"]));
    assert!(
        help.contains("--state") && !help.contains("laicai serve"),
        "{help}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
