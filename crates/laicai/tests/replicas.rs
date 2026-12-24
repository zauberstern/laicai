//! `serve --replicas` and `laicai replica`: real processes, real sockets
//! and real files, one machine's worth of each in its own directory.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const OFFICE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/office.json");

/// A directory for one test, with a directory in it for each machine.
struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Room {
        let dir =
            std::env::temp_dir().join(format!("laicai-replicas-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Room(dir)
    }

    fn path(&self, file: &str) -> String {
        self.0.join(file).to_str().unwrap().to_owned()
    }

    /// The journal and the log of the machine called `machine`. A
    /// server's journal has room at its end, all zeros, which is not
    /// part of what it holds.
    fn files(&self, machine: &str) -> [Vec<u8>; 2] {
        let [mut journal, log] = ["books.journal", "answers.log"]
            .map(|file| std::fs::read(self.0.join(machine).join(file)).unwrap_or_default());
        while journal.last() == Some(&0) {
            journal.pop();
        }
        [journal, log]
    }

    /// Waits until `machine` holds what `other` does.
    fn caught_up(&self, machine: &str, other: &str) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.files(machine) != self.files(other) {
            let sizes = |of: &str| self.files(of).map(|file| file.len());
            assert!(
                Instant::now() < until,
                "{machine} holds {:?} bytes and {other} {:?}",
                sizes(machine),
                sizes(other)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_ne!(self.files(other)[1].len(), 0);
    }

    fn replica(&self, machine: &str, port: u16) -> Replica {
        let mut child = Command::new(LAICAI)
            .args(["replica", "--listen", &format!("127.0.0.1:{port}")])
            .args(["--to", &self.path(machine)])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // It listens once it has said so.
        let mut said = BufReader::new(child.stderr.take().unwrap());
        let mut line = String::new();
        said.read_line(&mut line).unwrap();
        assert!(line.contains("replica at"), "{line}");
        Replica { child, _said: said }
    }

    /// A server whose own files are in `machine`, with more arguments.
    fn serve(&self, machine: &str, more: &[&str]) -> Server {
        std::fs::create_dir_all(self.0.join(machine)).unwrap();
        let token = Command::new(LAICAI)
            .args(["token", "--cell", "1", "--demo-keys"])
            .output()
            .unwrap();
        let token = String::from_utf8(token.stdout).unwrap();
        let mut child = Command::new(LAICAI)
            .args(["serve", "--demo-keys", "--office", OFFICE])
            .args(["--token", token.lines().next().unwrap()])
            .args(["--archive", &self.path(&format!("{machine}/answers.log"))])
            .args(["--journal", &self.path(&format!("{machine}/books.journal"))])
            .args(more)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Server {
            stdin: child.stdin.take(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            stderr: child.stderr.take(),
            child,
        }
    }
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Replica {
    child: Child,
    _said: BufReader<ChildStderr>,
}

impl Replica {
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Replica {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    stderr: Option<ChildStderr>,
}

impl Server {
    /// What `nav` answers, or nothing if the server gave no answer.
    fn nav(&mut self) -> Option<Value> {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "nav", "arguments": {} } });
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").ok()?;
        stdin.flush().ok()?;
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).ok()?;
        let mut data = reply["result"]["structuredContent"]["data"].clone();
        data.as_object_mut()?.remove("as_of");
        Some(data)
    }

    /// Closes its input and waits: whether it ended well, and what it
    /// said on standard error.
    fn stop(mut self) -> (bool, String) {
        drop(self.stdin.take());
        let mut said = String::new();
        self.stderr
            .take()
            .unwrap()
            .read_to_string(&mut said)
            .unwrap();
        (self.child.wait().unwrap().success(), said)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn what_is_answered_is_on_the_other_machines_and_a_server_starts_from_any() {
    let room = Room::new("three");
    let (b, c) = (free_port(), free_port());
    let others = [room.replica("b", b), room.replica("c", c)];
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve("a", &["--replicas", &replicas]);
    let worth = first.nav().expect("an answer");
    assert_eq!(worth["nav"], "408952.96");
    first.nav().expect("an answer");
    let (well, said) = first.stop();
    assert!(well, "{said}");
    assert!(
        said.contains("a record is kept once more than half hold it, of 3 machines"),
        "{said}"
    );
    // Both hold every byte the server does.
    room.caught_up("b", "a");
    room.caught_up("c", "a");
    // And either is a server's files: it starts from them and says the
    // same, with the log carried on.
    let mut second = room.serve("c", &[]);
    assert_eq!(second.nav(), Some(worth));
    let (well, said) = second.stop();
    assert!(well, "{said}");
    assert!(said.contains("continuing a log of"), "{said}");

    // The machines change places: the one that served holds a copy
    // now, and the room at the end of its journal is not in the way.
    drop(others);
    let (a, b) = (free_port(), free_port());
    let _others = [room.replica("a", a), room.replica("b", b)];
    let replicas = format!("127.0.0.1:{a},127.0.0.1:{b}");
    let mut third = room.serve("c", &["--replicas", &replicas, "--agree", "all"]);
    third.nav().expect("an answer that all three hold");
    let (well, said) = third.stop();
    assert!(well, "{said}");
    room.caught_up("a", "c");
    room.caught_up("b", "c");
}

#[test]
fn one_machine_away_is_not_in_the_way_and_is_sent_what_it_missed() {
    let room = Room::new("away");
    let (b, c) = (free_port(), free_port());
    let _there = room.replica("b", b);
    let gone = room.replica("c", c);
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve("a", &["--replicas", &replicas, "--agree-within", "2"]);
    first.nav().expect("an answer");
    room.caught_up("c", "a");
    gone.kill();
    let before = room.files("c");
    // Two of three still hold what is answered.
    first.nav().expect("an answer with one machine away");
    first.nav().expect("an answer with one machine away");
    assert_eq!(room.files("c"), before);
    room.caught_up("b", "a");
    // It comes back with what it had, and is sent the rest with the
    // next record.
    let _back = room.replica("c", c);
    std::thread::sleep(Duration::from_millis(600));
    first.nav().expect("an answer");
    room.caught_up("c", "a");
    let (well, said) = first.stop();
    assert!(well, "{said}");
}

#[test]
fn with_too_few_machines_nothing_is_answered() {
    let room = Room::new("few");
    let (b, c) = (free_port(), free_port());
    let others = [room.replica("b", b), room.replica("c", c)];
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve("a", &["--replicas", &replicas, "--agree-within", "1"]);
    first.nav().expect("an answer");
    for other in others {
        other.kill();
    }
    // The record is on this machine's disk and nobody is told of it.
    assert_eq!(first.nav(), None);
    let (well, said) = first.stop();
    assert!(!well);
    assert!(
        said.contains("on this machine and on 0 of 2 others (none), which is not enough"),
        "{said}"
    );
}

#[test]
fn where_all_must_hold_it_one_machine_away_is_too_few() {
    let room = Room::new("all");
    let (b, c) = (free_port(), free_port());
    let _there = room.replica("b", b);
    let gone = room.replica("c", c);
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve(
        "a",
        &[
            "--replicas",
            &replicas,
            "--agree",
            "all",
            "--agree-within",
            "1",
        ],
    );
    first.nav().expect("an answer");
    gone.kill();
    assert_eq!(first.nav(), None);
    let (well, said) = first.stop();
    assert!(!well);
    assert!(said.contains("on 1 of 2 others"), "{said}");
}

#[test]
fn a_machine_that_lost_its_disk_counts_for_what_it_holds_now() {
    let room = Room::new("lost");
    let (b, c) = (free_port(), free_port());
    let _there = room.replica("b", b);
    let lost = room.replica("c", c);
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve("a", &["--replicas", &replicas, "--agree", "all"]);
    first.nav().expect("an answer");
    room.caught_up("c", "a");
    // It comes back empty. What it said it held before is not held.
    lost.kill();
    std::fs::remove_dir_all(room.0.join("c")).unwrap();
    let _back = room.replica("c", c);
    first
        .nav()
        .expect("an answer, once all three hold it again");
    let held = |machine: &str| room.files(machine).map(|file| file.len());
    assert_eq!(held("c"), held("a"));
    let (well, said) = first.stop();
    assert!(well, "{said}");
}

#[test]
fn within_a_group_the_machine_in_the_other_city_is_not_waited_for() {
    let room = Room::new("group");
    let (b, c) = (free_port(), free_port());
    let near = room.replica("b", b);
    let far = room.replica("c", c);
    let replicas = format!("127.0.0.1:{b}@here,127.0.0.1:{c}@there");
    let grouped = [
        "--replicas",
        &replicas,
        "--group",
        "here",
        "--agree",
        "group",
    ];
    let mut first = room.serve("a", &[&grouped[..], &["--agree-within", "1"]].concat());
    first.nav().expect("an answer");
    far.kill();
    first.nav().expect("an answer without the far machine");
    // The near one is the other half of this group, and is needed.
    near.kill();
    assert_eq!(first.nav(), None);
    let (well, _) = first.stop();
    assert!(!well);
}

#[test]
fn a_machine_with_another_history_is_not_written_to_and_does_not_count() {
    let room = Room::new("other");
    let (b, c) = (free_port(), free_port());
    // One machine holds a journal that is not this server's.
    std::fs::create_dir_all(room.0.join("c")).unwrap();
    std::fs::write(room.0.join("c/books.journal"), b"another office's bookings").unwrap();
    let _others = [room.replica("b", b), room.replica("c", c)];
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve("a", &["--replicas", &replicas]);
    first.nav().expect("an answer: two of three agree");
    let (well, said) = first.stop();
    assert!(well, "{said}");
    assert!(
        said.contains("holds more than this machine") || said.contains("holds another history"),
        "{said}"
    );
    assert_eq!(room.files("c")[0], b"another office's bookings");
    assert_eq!(room.files("c")[1].len(), 0);

    // Where every machine must hold a record, the server does not start.
    let room = Room::new("other-all");
    std::fs::create_dir_all(room.0.join("c")).unwrap();
    std::fs::write(room.0.join("c/answers.log"), b"x").unwrap();
    let (b, c) = (free_port(), free_port());
    let _others = [room.replica("b", b), room.replica("c", c)];
    let replicas = format!("127.0.0.1:{b},127.0.0.1:{c}");
    let mut first = room.serve(
        "a",
        &[
            "--replicas",
            &replicas,
            "--agree",
            "all",
            "--agree-within",
            "1",
        ],
    );
    assert_eq!(first.nav(), None);
    let (well, said) = first.stop();
    assert!(!well);
    assert!(said.contains("holds another history"), "{said}");
}

#[test]
fn the_settings_are_checked_before_anything_is_served() {
    let room = Room::new("settings");
    for (more, why) in [
        (
            &["--agree", "all"][..],
            "--agree is about --replicas, and there are none",
        ),
        (
            &["--replicas", "nowhere"][..],
            "--replicas wants host:port[@group],..., got `nowhere`",
        ),
        (
            &["--replicas", "127.0.0.1:1", "--agree", "most"][..],
            "--agree wants majority, group or all, got `most`",
        ),
        (
            &["--replicas", "127.0.0.1:1", "--agree-within", "0"][..],
            "--agree-within wants a second at least",
        ),
        // The replicas are in a group and this machine was given none:
        // it would be its own group, and enough alone.
        (
            &[
                "--replicas",
                "127.0.0.1:1@fra,127.0.0.1:2@fra",
                "--agree",
                "group",
            ][..],
            "would count a record as kept with this machine alone holding it",
        ),
    ] {
        let (well, said) = room.serve("a", more).stop();
        assert!(!well);
        assert!(said.contains(why), "{said}");
    }
}

/// What `laicai replica --to` says the copies of `machine` hold.
fn holds(room: &Room, machine: &str) -> String {
    let said = Command::new(LAICAI)
        .args(["replica", "--to", &room.path(machine)])
        .output()
        .unwrap();
    assert!(said.status.success(), "{said:?}");
    String::from_utf8(said.stdout).unwrap()
}

#[test]
fn a_replica_whose_server_went_without_a_word_takes_the_next_one() {
    let room = Room::new("deaf");
    let b = free_port();
    let _other = room.replica("b", b);
    // A server that took the replica up and then lost its power: the
    // connection stays open and nothing comes over it, ever.
    let mut gone = TcpStream::connect(("127.0.0.1", b)).unwrap();
    let mut hello = [0; 60];
    gone.read_exact(&mut hello).unwrap();
    gone.write_all(&[1]).unwrap();
    let replicas = format!("127.0.0.1:{b}");
    let mut server = room.serve("a", &["--replicas", &replicas, "--agree", "all"]);
    server.nav().expect("an answer the replica holds too");
    let (well, said) = server.stop();
    assert!(well, "{said}");
    room.caught_up("b", "a");
}

#[test]
fn a_copy_cut_off_in_the_middle_counts_as_what_it_last_said() {
    let room = Room::new("cut");
    let b = free_port();
    let other = room.replica("b", b);
    let replicas = format!("127.0.0.1:{b}");
    let mut server = room.serve("a", &["--replicas", &replicas, "--agree", "all"]);
    let worth = server.nav().expect("an answer");
    let (well, said) = server.stop();
    assert!(well, "{said}");
    room.caught_up("b", "a");
    let whole = room.files("b");
    let held = holds(&room, "b");
    assert_eq!(
        held,
        format!(
            "{}: {} bytes of the journal and {} of the log\n",
            room.path("b"),
            whole[0].len(),
            whole[1].len()
        )
    );

    // A server sends the first piece of a large flush, the beginning of
    // a record in each file, and is gone before the last.
    let mut cut = TcpStream::connect(("127.0.0.1", b)).unwrap();
    let mut hello = [0; 60];
    cut.read_exact(&mut hello).unwrap();
    cut.write_all(&[1]).unwrap();
    let mut piece = hello[12..28].to_vec();
    piece.extend_from_slice(&7u32.to_le_bytes());
    piece.extend_from_slice(&5u32.to_le_bytes());
    piece.push(0);
    piece.extend_from_slice(b"half ofa rec");
    cut.write_all(&piece).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while room.files("b")[1].len() == whole[1].len() {
        assert!(Instant::now() < until, "the piece was not written");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(cut);
    other.kill();

    // The copy holds what it last said it held, and says so.
    assert_eq!(holds(&room, "b"), held);
    assert_eq!(room.files("b"), whole);
    // A server takes it up again as it is,
    let other = room.replica("b", b);
    let mut server = room.serve("a", &["--replicas", &replicas, "--agree", "all"]);
    assert_eq!(server.nav(), Some(worth.clone()));
    let (well, said) = server.stop();
    assert!(well, "{said}");
    room.caught_up("b", "a");
    other.kill();
    // and a server starts on it, after which it is a replica's no more.
    let mut server = room.serve("b", &[]);
    assert_eq!(server.nav(), Some(worth));
    let (well, said) = server.stop();
    assert!(well, "{said}");
    assert!(said.contains("held a replica's copies"), "{said}");
    assert!(!room.0.join("b/replica.held").exists());
}

#[test]
fn a_server_whose_records_the_others_do_not_hold_serves_nobody() {
    let room = Room::new("alone");
    let b = free_port();
    let other = room.replica("b", b);
    let replicas = format!("127.0.0.1:{b}");
    let mut server = room.serve("a", &["--replicas", &replicas, "--agree", "all"]);
    server.nav().expect("an answer");
    let (well, said) = server.stop();
    assert!(well, "{said}");
    other.kill();
    // It has nothing new to say when it starts again, and the other
    // machine is away: it does not start, where it would have served
    // until its first answer was due.
    let again = room.serve(
        "a",
        &[
            "--replicas",
            &replicas,
            "--agree",
            "all",
            "--agree-within",
            "1",
        ],
    );
    let (well, said) = again.stop();
    assert!(!well, "{said}");
    assert!(
        said.contains("which is not enough to count as kept"),
        "{said}"
    );
}

#[test]
fn a_machine_that_takes_connections_and_says_nothing_is_not_in_the_way() {
    let room = Room::new("mute");
    let b = free_port();
    let _other = room.replica("b", b);
    // The third machine takes the connection and never says a word.
    let mute = TcpListener::bind("127.0.0.1:0").unwrap();
    let replicas = format!("127.0.0.1:{b},{}", mute.local_addr().unwrap());
    let mut server = room.serve("a", &["--replicas", &replicas]);
    let began = Instant::now();
    for _ in 0..20 {
        server.nav().expect("an answer two of three hold");
    }
    // Nobody waits for it: twenty answers take less than one wait.
    assert!(
        began.elapsed() < Duration::from_millis(400),
        "{:?}",
        began.elapsed()
    );
    let (well, said) = server.stop();
    assert!(well, "{said}");
}
