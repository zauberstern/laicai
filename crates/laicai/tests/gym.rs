//! `laicai gym` through the binary: a day made from rows, games played over
//! pipes, a record that outlives the server, and a check that needs only
//! the record.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};

use serde_json::Value;

fn laicai(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_laicai"))
        .args(args)
        .output()
        .unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("gym-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A market of a minute: bids at 500, offers at 520, and every second
/// somebody sells or buys 30.
fn rows() -> Vec<u8> {
    let mut out = b"laicai gym rows1".to_vec();
    out.extend(1u32.to_le_bytes());
    for word in [77u64, 1_000_000, 1_060_000] {
        out.extend(word.to_le_bytes());
    }
    let mut row = |at: u64, price: u32, size: u32, says: u32| {
        out.extend(at.to_le_bytes());
        for word in [0, price, size, says] {
            out.extend(word.to_le_bytes());
        }
    };
    for (price, says) in [(500, 0), (490, 0), (520, 1), (530, 1)] {
        row(999_000, price, 1000, says);
    }
    for second in 0u32..60 {
        let at = 1_000_500 + 1000 * u64::from(second);
        let (price, side) = if second % 2 == 0 { (500, 0) } else { (520, 1) };
        row(at, price, 30, 4 - side);
        row(at, price, 1000, side);
    }
    out
}

fn day(dir: &Path) -> PathBuf {
    let (from, to) = (dir.join("rows"), dir.join("made.day"));
    std::fs::write(&from, rows()).unwrap();
    let done = laicai(&["gym", "build", "--rows", text(&from), "--out", text(&to)]);
    assert!(done.status.success(), "{done:?}");
    let said: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(said["markets"], 1);
    assert_eq!(said["traded"], 1800);
    assert_eq!(said["traded_with_nobody"], 0);
    to
}

struct Server {
    child: Child,
    asks: Option<ChildStdin>,
    says: BufReader<ChildStdout>,
    hello: Value,
}

impl Server {
    fn start(day: &Path, more: &[&str]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_laicai"))
            .args(["gym", "serve", "--day", text(day), "--games", "2"])
            .args(["--steps", "20", "--taker-fee", "70000", "--fee-curved"])
            .args(more)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut says = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        says.read_line(&mut line).unwrap();
        Server {
            asks: child.stdin.take(),
            hello: serde_json::from_str(&line).unwrap(),
            child,
            says,
        }
    }

    fn ask(&mut self, words: &[i64]) -> Result<Vec<i64>, String> {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.raw(&bytes)
    }

    fn raw(&mut self, bytes: &[u8]) -> Result<Vec<i64>, String> {
        let asks = self.asks.as_mut().unwrap();
        let length = u32::try_from(bytes.len()).unwrap();
        asks.write_all(&length.to_le_bytes()).unwrap();
        asks.write_all(bytes).unwrap();
        asks.flush().unwrap();
        let mut length = [0; 4];
        self.says.read_exact(&mut length).unwrap();
        let mut reply = vec![0; u32::from_le_bytes(length) as usize];
        self.says.read_exact(&mut reply).unwrap();
        let (status, rest) = reply.split_at(8);
        if status != [0; 8] {
            return Err(String::from_utf8(rest.to_vec()).unwrap());
        }
        let words = rest.as_chunks().0.iter();
        Ok(words.map(|w| i64::from_le_bytes(*w)).collect())
    }

    fn column(&self, name: &str) -> usize {
        let names = self.hello["sees"].as_array().unwrap();
        names.iter().position(|n| n == name).unwrap()
    }

    fn stop(mut self) {
        drop(self.asks.take());
        assert!(self.child.wait().unwrap().success());
    }
}

/// What a server calls the day it was given.
fn hello_day(day: &Path) -> Value {
    let server = Server::start(day, &[]);
    let name = server.hello["days"][0]["digest"].clone();
    server.stop();
    name
}

/// Two games, from the fifth second, the second with a goal.
const START: [i64; 14] = [1, 2, 0, 0, 0, 6000, 3, 0, 1, 0, 0, 6000, 4, 50];

/// Both agents wait at the best prices; the second also takes now and then.
fn moves(step: i64) -> Vec<i64> {
    vec![2, 0, 20, 0, 20, 0, 0, 10, 2, 10, step % 2]
}

#[test]
fn a_server_stopped_in_the_middle_goes_on_from_its_record() {
    let dir = scratch("resume");
    let day = day(&dir);
    let (whole, cut) = (dir.join("whole"), dir.join("cut"));

    let mut server = Server::start(&day, &["--record", text(&whole)]);
    server.ask(&START).unwrap();
    let mut last = Vec::new();
    for step in 0..20 {
        last = server.ask(&moves(step)).unwrap();
    }
    let digests = [0, 1].map(|t| server.ask(&[4, t]).unwrap());
    assert_eq!(last[server.column("left")], 0);
    // Nothing is left to play, and asking does not end the games twice.
    server.ask(&moves(0)).unwrap_err();
    server.stop();

    let mut server = Server::start(&day, &["--record", text(&cut)]);
    assert_eq!(server.hello["resumed"], 0);
    server.ask(&START).unwrap();
    let mut seen = Vec::new();
    for step in 0..9 {
        seen = server.ask(&moves(step)).unwrap();
    }
    // No goodbye.
    server.child.kill().unwrap();
    server.child.wait().unwrap();
    // And a request that was only half written.
    let mut bytes = std::fs::read(&cut).unwrap();
    bytes.extend([88, 0, 0, 0, 167, 255, 255, 255, 2, 0, 0]);
    std::fs::write(&cut, bytes).unwrap();

    let mut server = Server::start(&day, &["--record", text(&cut), "--threads", "1"]);
    assert_eq!(server.hello["resumed"], 10);
    assert_eq!(server.ask(&[3]).unwrap(), seen);
    for step in 9..20 {
        seen = server.ask(&moves(step)).unwrap();
    }
    assert_eq!(seen, last);
    server.ask(&moves(0)).unwrap_err();
    assert_eq!([0, 1].map(|t| server.ask(&[4, t]).unwrap()), digests);
    server.stop();
    assert_eq!(std::fs::read(&cut).unwrap(), std::fs::read(&whole).unwrap());

    // The record is all it takes to say how the games ended.
    let done = laicai(&["gym", "check", "--record", text(&cut), "--day", text(&day)]);
    assert!(done.status.success(), "{done:?}");
    let lines: Vec<Value> = String::from_utf8(done.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2]["started"], 2);
    assert_eq!(lines[2]["ended"], 2);
    let name = hello_day(&day);
    assert!(lines[..2].iter().all(|l| l["day"] == name));
    assert_eq!([&lines[0]["seed"], &lines[1]["seed"]], [3, 4]);
    assert_eq!(lines[2]["refused"], 1);
    let hello = Server::start(&day, &[]);
    let (worth, wide) = (hello.column("worth"), last.len() / 2);
    hello.stop();
    for table in 0..2 {
        assert_eq!(lines[table]["table"], table);
        assert_eq!(lines[table]["twice_worth"][0], last[table * wide + worth]);
        let state = lines[table]["state"].as_str().unwrap();
        let pairs = state.as_bytes().as_chunks::<16>().0.iter();
        let words = pairs.map(|hex| u64::from_str_radix(std::str::from_utf8(hex).unwrap(), 16));
        let words: Vec<i64> = words
            .map(|w| w.unwrap().swap_bytes().cast_signed())
            .collect();
        assert_eq!(words, digests[table]);
    }
}

/// A step at one table.
fn alone(table: i64, step: i64) -> Vec<i64> {
    [&[6, 1, table][..], &moves(step)[1..6]].concat()
}

#[test]
fn a_copied_game_is_in_the_record_and_comes_back_with_it() {
    let dir = scratch("fork");
    let day = day(&dir);
    let record = dir.join("record");
    let mut server = Server::start(&day, &["--record", text(&record)]);
    // One game; after seven steps a copy, which then goes its own way.
    server.ask(&[1, 1, 0, 0, 0, 6000, 3, 50]).unwrap();
    let mut seen = Vec::new();
    for step in 0..7 {
        seen = server.ask(&alone(0, step)).unwrap();
    }
    assert_eq!(server.ask(&[5, 1, 0, 1]).unwrap(), seen);
    let wide = seen.len();
    let mut other = alone(1, 7);
    other[7] = 1; // Its last number: it may trade on arriving.
    other[4] = 40;
    server.ask(&other).unwrap();
    let both = server.ask(&[3]).unwrap();
    assert_eq!(both[..wide], seen);
    assert_ne!(both[wide..], seen);
    server.child.kill().unwrap();
    server.child.wait().unwrap();

    let mut server = Server::start(&day, &["--record", text(&record), "--threads", "1"]);
    assert_eq!(server.hello["resumed"], 10);
    assert_eq!(server.ask(&[3]).unwrap(), both);
    for step in 7..20 {
        server.ask(&alone(0, step)).unwrap();
    }
    // The first game is over and its table waits; the copy has a step less
    // to go than it, and nothing of it is told twice.
    for step in 8..20 {
        server.ask(&alone(1, step)).unwrap();
    }
    server.ask(&[5, 1, 0, 1]).unwrap_err();
    let digests = [0, 1].map(|t| server.ask(&[4, t]).unwrap());
    assert_ne!(digests[0], digests[1]);
    server.stop();

    let done = laicai(&[
        "gym",
        "check",
        "--record",
        text(&record),
        "--day",
        text(&day),
    ]);
    assert!(done.status.success(), "{done:?}");
    let said = String::from_utf8(done.stdout).unwrap();
    let lines: Vec<Value> = said
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!([&lines[0]["table"], &lines[1]["table"]], [0, 1]);
    assert_eq!([&lines[0]["at"], &lines[1]["at"]], [6000, 6000]);
    assert_ne!(lines[0]["state"], lines[1]["state"]);
    let last = &lines[2];
    assert_eq!(
        [
            &last["started"],
            &last["forked"],
            &last["ended"],
            &last["refused"]
        ],
        [1, 1, 2, 1]
    );
}

/// A record of the kind before is its first line and a chain over it, so
/// one is made here from a record without games.
#[test]
fn a_record_from_before_copies_goes_on_without_them() {
    let dir = scratch("first");
    let day = day(&dir);
    let old = dir.join("old");
    let new = dir.join("new");
    Server::start(&day, &["--record", text(&new)]).stop();
    let line = std::fs::read_to_string(&new).unwrap();
    assert!(line.contains("\"laicai_gym\":2"));
    std::fs::write(&old, line.replace("\"laicai_gym\":2", "\"laicai_gym\":1")).unwrap();

    let mut server = Server::start(&day, &["--record", text(&old)]);
    server.ask(&START).unwrap();
    server.ask(&moves(0)).unwrap();
    let long = std::fs::read(&old).unwrap().len();
    server.ask(&[5, 1, 0, 1]).unwrap_err();
    server.ask(&alone(0, 1)).unwrap_err();
    assert_eq!(std::fs::read(&old).unwrap().len(), long);
    server.stop();
    let server = Server::start(&day, &["--record", text(&old)]);
    assert_eq!(server.hello["resumed"], 2);
    server.stop();
    let check = ["gym", "check", "--record", text(&old), "--day", text(&day)];
    assert!(laicai(&check).status.success());

    // One whose first line was cut short holds nothing yet, and begins anew.
    let cut = &std::fs::read(&old).unwrap()[..40];
    assert!(cut.starts_with(b"{\"laicai_gym\":1,"));
    std::fs::write(&old, cut).unwrap();
    let server = Server::start(&day, &["--record", text(&old)]);
    assert_eq!(server.hello["resumed"], 0);
    server.stop();
}

#[test]
fn a_record_belongs_to_its_rules_and_its_days() {
    let dir = scratch("other");
    let day = day(&dir);
    let record = dir.join("record");
    let mut server = Server::start(&day, &["--record", text(&record)]);
    server.ask(&START).unwrap();
    server.ask(&moves(0)).unwrap();
    server.stop();
    let before = std::fs::read(&record).unwrap();

    let others = [
        "gym",
        "serve",
        "--day",
        text(&day),
        "--games",
        "2",
        "--steps",
        "21",
    ];
    let mut others = others.to_vec();
    others.extend(["--record", text(&record)]);
    let done = laicai(&others);
    assert!(!done.status.success());
    assert!(String::from_utf8_lossy(&done.stderr).contains("other rules"));
    assert_eq!(std::fs::read(&record).unwrap(), before);

    let check = [
        "gym",
        "check",
        "--record",
        text(&record),
        "--day",
        text(&day),
    ];
    // One changed bit, wherever it is: no server goes on from that, no check
    // passes, and the file is left as it was for somebody to look at. A
    // changed length is not taken for a request that was cut short.
    let line = before.iter().position(|b| *b == b'\n').unwrap() + 1;
    let same = ["--steps", "20", "--taker-fee", "70000", "--fee-curved"];
    let mut again = others[..6].to_vec();
    again.extend(same);
    again.extend(["--record", text(&record)]);
    let request = 8 * START.len();
    let second = line + 8 + request + 32;
    for near in [
        10,
        line,
        line + 3,
        line + 6,
        line + 20,
        second - 1,
        second + 1,
        before.len() - 1,
    ] {
        let mut bad = before.clone();
        bad[near] ^= 1;
        std::fs::write(&record, &bad).unwrap();
        assert!(!laicai(&check).status.success(), "byte {near}");
        assert!(!laicai(&again).status.success(), "byte {near}");
        assert_eq!(std::fs::read(&record).unwrap(), bad, "byte {near}");
    }
    std::fs::write(&record, &before).unwrap();
    assert!(laicai(&check).status.success());

    // The same market under another name is another day.
    let (rows, other) = (dir.join("rows"), dir.join("other.day"));
    let mut bytes = std::fs::read(&rows).unwrap();
    bytes[20] ^= 1;
    std::fs::write(&rows, bytes).unwrap();
    let built = laicai(&["gym", "build", "--rows", text(&rows), "--out", text(&other)]);
    assert!(built.status.success(), "{built:?}");
    let mut elsewhere = check;
    *elsewhere.last_mut().unwrap() = text(&other);
    let done = laicai(&elsewhere);
    assert!(!done.status.success());
    assert!(String::from_utf8_lossy(&done.stderr).contains("not made with these days"));

    let not = dir.join("not");
    std::fs::write(&not, "somebody's notes").unwrap();
    let mut args = others.clone();
    *args.last_mut().unwrap() = text(&not);
    assert!(!laicai(&args).status.success());
    assert_eq!(std::fs::read(&not).unwrap(), b"somebody's notes");
}

#[test]
fn of_two_servers_with_one_record_only_one_goes_on() {
    let dir = scratch("two");
    let day = day(&dir);
    let record = dir.join("record");
    let mut one = Server::start(&day, &["--record", text(&record)]);
    one.ask(&START).unwrap();
    let mut two = Server::start(&day, &["--record", text(&record)]);
    assert_eq!(two.hello["resumed"], 1);
    let seen = two.ask(&moves(0)).unwrap();
    // The first no longer has the whole of it. It writes nothing, plays
    // nothing and ends.
    let before = std::fs::read(&record).unwrap();
    let asks = one.asks.as_mut().unwrap();
    asks.write_all(&8u32.to_le_bytes()).unwrap();
    asks.write_all(&2i64.to_le_bytes()).unwrap();
    asks.flush().unwrap();
    assert_eq!(one.says.read(&mut [0; 1]).unwrap(), 0, "no answer");
    assert!(!one.child.wait().unwrap().success());
    assert_eq!(std::fs::read(&record).unwrap(), before);
    assert_eq!(two.ask(&[3]).unwrap(), seen);
    two.ask(&moves(1)).unwrap();
    two.stop();
    let three = Server::start(&day, &["--record", text(&record)]);
    assert_eq!(three.hello["resumed"], 3);
    three.stop();
}

#[test]
fn a_request_that_makes_no_sense_is_answered_and_changes_nothing() {
    let dir = scratch("sense");
    let day = day(&dir);
    let mut server = Server::start(&day, &[]);
    let wide = server.hello["sees"].as_array().unwrap().len();
    assert_eq!(server.ask(&[3]).unwrap(), vec![0; 2 * wide]);
    server.ask(&START).unwrap();
    let seen = server.ask(&[3]).unwrap();
    assert!(server.raw(&[1, 2, 3]).is_err());
    assert!(server.raw(&[]).is_err());
    // Whole numbers and a byte more.
    assert!(server.raw(&[3, 0, 0, 0, 0, 0, 0, 0, 1]).is_err());
    for bad in [
        &[9][..],
        &[3, 1],
        &[4, 2],
        &[4, -1],
        &[1, 1, 0, 0, 0],
        &[1, 1, 0, 9, 0, 0, 0, 0],
        &[1, 1, 0, 0, 0, -1, 0, 0],
        &[1, i64::MAX, 0],
        &[1, 2, 0, 0, 0, 6000, 3, 0, 0, 0, 0, 6000, 4, 0],
        // The first of these could start, the second is of no market.
        &[1, 2, 0, 0, 0, 7000, 3, 0, 1, 0, 9, 6000, 4, 0],
        &[2, 0, 0, 0, 0, 0],
        // Copies: none said, one too few, a table that is not there, twice
        // to one table, half a pair, more than there can be.
        &[5],
        &[5, 2, 0, 1],
        &[5, 1, 0, 2],
        &[5, 1, 7, 0],
        &[5, 1, -1, 0],
        &[5, 2, 0, 1, 1, 1],
        &[5, 1, 0, 1, 0],
        &[5, i64::MAX, 0, 1],
        // Steps at some tables, as bad.
        &[6],
        &[6, -1],
        &[6, 3, 0, 1],
        &[6, i64::MAX, 0],
        &[6, 1, 2, 0, 0, 0, 0, 0],
        &[6, 1, -1, 0, 0, 0, 0, 0],
        &[6, 1, 0, 0, 0, 0, 0],
        &[6, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[6, 2, 0, 1, 0, 0, 0, 0, 0, 0, -1, 0, 0, 0],
    ] {
        assert!(server.ask(bad).is_err(), "{bad:?}");
    }
    assert_eq!(server.ask(&[3]).unwrap(), seen);
    server.ask(&moves(0)).unwrap();
    // A length nobody means ends the server at once: it does not wait for
    // four thousand million bytes, nor make room for them.
    let asks = server.asks.as_mut().unwrap();
    asks.write_all(&u32::MAX.to_le_bytes()).unwrap();
    asks.flush().unwrap();
    assert!(!server.child.wait().unwrap().success());
}

#[test]
fn a_flag_or_a_file_that_makes_no_sense_starts_nothing() {
    let dir = scratch("flags");
    let day = day(&dir);
    let refused = |more: &[&str]| {
        let mut args = vec!["gym", "serve", "--day", text(&day)];
        args.extend(more);
        let done = laicai(&args);
        assert!(!done.status.success(), "{more:?}");
        assert!(done.stdout.is_empty(), "{more:?}");
    };
    refused(&["--taker-fees", "70000"]);
    refused(&["--steps", "0"]);
    refused(&["--games", "0"]);
    refused(&["--games", "65537"]);
    refused(&["--steps", "-1"]);
    refused(&["--step-ms", "10", "--step-acts", "10"]);
    refused(&["--day", "/nowhere"]);
    refused(&["--steps"]);
    refused(&["--record"]);
    refused(&["--record", "--fee-curved"]);
    refused(&["--fee-curved", "70000"]);
    refused(&["--steps", "5", "--steps", "6"]);
    refused(&["20"]);
    let rows = dir.join("rows");
    refused(&["--day", text(&rows)]);
    assert!(!laicai(&["gym", "serve"]).status.success());
    assert!(!laicai(&["gym"]).status.success());
}

#[test]
fn a_price_from_outside_goes_from_the_rows_to_what_an_agent_sees() {
    let dir = scratch("gym-heard");
    let (from, to) = (dir.join("rows"), dir.join("made.day"));
    let mut bytes = rows();
    // Heard once in the market's last second: 90,000.00 in the source's cents.
    bytes.extend(1_059_900u64.to_le_bytes());
    for word in [0u32, 9_000_000, 0, 5] {
        bytes.extend(word.to_le_bytes());
    }
    std::fs::write(&from, bytes).unwrap();
    let done = laicai(&["gym", "build", "--rows", text(&from), "--out", text(&to)]);
    assert!(done.status.success(), "{done:?}");
    let said: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(said["heard"], 1);
    assert_ne!(said["digest"], hello_day(&day(&scratch("gym-unheard"))));

    let mut server = Server::start(&to, &[]);
    let (heard, open) = (server.column("heard"), server.column("heard_open"));
    // One game from just before it was heard, one from just after.
    let seen = server
        .ask(&[1, 2, 0, 0, 0, 60_800, 1, 0, 1, 0, 0, 60_950, 1, 0])
        .unwrap();
    let width = seen.len() / 2;
    assert_eq!((seen[heard], seen[open]), (0, 0));
    assert_eq!(
        (seen[width + heard], seen[width + open]),
        (9_000_000, 9_000_000)
    );
    server.stop();
}

/// A venue that says of every order what became of it, measured through the
/// binary, and a day built with the other guess.
#[test]
fn a_guess_is_measured_from_a_file_and_chosen_by_name() {
    let dir = scratch("guess");
    let from = dir.join("orders");
    let mut bytes = b"laicai gym order".to_vec();
    // When, which order, price, quantity, what: three buys of 10 at 500, the
    // first goes, a fourth comes, the second goes, 15 are sold.
    for (at, row) in [
        (0u64, [1u32, 500, 10, 0]),
        (1, [2, 500, 10, 0]),
        (2, [3, 500, 10, 0]),
        (3, [1, 0, 0, 2]),
        (4, [4, 500, 10, 0]),
        (5, [2, 0, 0, 2]),
        (7, [3, 0, 10, 3]),
        (7, [4, 0, 5, 3]),
    ] {
        bytes.extend(at.to_le_bytes());
        bytes.extend(row.iter().flat_map(|w| w.to_le_bytes()));
    }
    std::fs::write(&from, &bytes).unwrap();
    let measure = ["gym", "measure", "--orders", text(&from), "--every", "3"];
    let done = laicai(&measure);
    let said: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!((&said["agents"], &said["traded"]), (&1.into(), &1.into()));
    assert_eq!(said["newest"]["missed"], 1);
    assert!(said["drawn"].is_object());

    std::fs::write(&from, &bytes[..bytes.len() - 1]).unwrap();
    assert!(!laicai(&measure).status.success());
    let (rows, day) = (dir.join("rows"), dir.join("day"));
    std::fs::write(&rows, self::rows()).unwrap();
    let build = |more: &[&str]| {
        let args = ["gym", "build", "--rows", text(&rows), "--out", text(&day)];
        laicai(&[&args, more].concat()).status.success()
    };
    assert!(build(&["--cancels", "drawn", "--seed", "4"]));
    let drawn = Server::start(&day, &[]);
    drawn.stop();
    assert!(!build(&["--cancels", "oldest"]));
    assert!(!build(&["--seed", "4"]));
}

/// A market that reacts is asked for by a flag, is in the record, and goes
/// on from it; a record made with other rules is refused.
#[test]
fn a_market_that_reacts_is_played_recorded_and_checked() {
    let dir = scratch("reacts");
    let (day, record) = (day(&dir), dir.join("record"));
    let flags = ["--record", text(&record), "--impact", "1000"];
    let flags = [&flags[..], &["--impact-fades", "5000"]].concat();
    let mut server = Server::start(&day, &flags);
    assert_eq!(server.hello["impact"], 1000);
    let ask = server.column("ask0_price");
    server
        .ask(&[1, 2, 0, 0, 0, 500, 1, 0, 1, 0, 0, 500, 1, 0])
        .unwrap();
    // At one table 40 are bought, at the other nothing.
    let step = [2, 9, 40, 0, 0, 1, 0, 0, 0, 0, 0];
    let seen = server.ask(&step).unwrap();
    let there = seen.len() / 2;
    assert_eq!((seen[ask], seen[there + ask]), (540, 520));
    server.stop();
    let mut again = Server::start(&day, &flags);
    assert_eq!(again.hello["resumed"], 2);
    assert_eq!(again.ask(&[3]).unwrap(), seen);
    again.stop();
    let check = [
        "gym",
        "check",
        "--record",
        text(&record),
        "--day",
        text(&day),
    ];
    assert!(laicai(&check).status.success());

    let serve = ["gym", "serve", "--day", text(&day), "--games", "2"];
    assert!(
        !laicai(&[&serve[..], &["--impact", "0"]].concat())
            .status
            .success()
    );
    assert!(
        !laicai(&[&serve[..], &["--impact-fades", "9"]].concat())
            .status
            .success()
    );
    // The hello of a market that does not says nothing of it.
    let still = Server::start(&day, &[]);
    assert_eq!(still.hello.get("impact"), None);
    still.stop();
}
