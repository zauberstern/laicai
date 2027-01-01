//! The real server, killed and started again on files that are whole,
//! damaged, cut short, copied and mixed up.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

struct Server {
    child: Child,
    address: String,
    notary: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn run(args: &[&str]) -> (bool, String) {
    let out = Command::new(LAICAI).args(args).output().unwrap();
    let said =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), said)
}

/// The two files of one deployment.
struct Files(PathBuf);

impl Files {
    fn new(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("laicai-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    fn journal(&self) -> PathBuf {
        self.0.join("books.journal")
    }

    fn log(&self) -> PathBuf {
        self.0.join("answers.log")
    }

    /// Starts a server on both, or says why it would not.
    fn serve(&self, extra: &[&str]) -> Result<Server, String> {
        let mut child = Command::new(LAICAI)
            .args(["serve", "--listen", "127.0.0.1:0", "--demo-keys"])
            .args(["--archive", self.log().to_str().unwrap()])
            .args(["--journal", self.journal().to_str().unwrap()])
            .args(extra)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        for line in BufReader::new(child.stderr.take().unwrap()).lines() {
            let line = line.unwrap();
            if let Some((address, notary)) = line
                .split_once("http://")
                .and_then(|(_, rest)| rest.split_once("/mcp; notary "))
            {
                return Ok(Server {
                    child,
                    address: address.to_owned(),
                    notary: notary.to_owned(),
                });
            }
            said += &line;
        }
        let _ = child.wait();
        Err(said)
    }

    fn check(&self, notary: Option<&str>) -> (bool, String) {
        let (journal, log) = (self.journal(), self.log());
        let mut args = vec!["check-journal", journal.to_str().unwrap()];
        if let Some(notary) = notary {
            args.extend(["--archive", log.to_str().unwrap(), "--notary", notary]);
        }
        run(&args)
    }
}

fn send(server: &Server, path: &str, token: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(&server.address).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {token}\r\n\
         content-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

fn token(extra: &[&str]) -> String {
    let args = [&["token", "--demo-keys", "--cell", "1"], extra].concat();
    let out = Command::new(LAICAI).args(args).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A server that has booked a fee an agent proposed and a person approved,
/// and was then killed. Returns the notary's key.
fn a_day_of_work(files: &Files) -> String {
    let server = files.serve(&[]).unwrap();
    let (agent, person) = (token(&[]), token(&["--reviewer", "ben"]));
    let fee = r#"{"kind":"fee","currency":"EUR","amount":"10.00","effective":"2026-06-02"}"#;
    let propose = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"propose_booking","arguments":{{"id":7,"reading":{fee},"second_reading":{fee}}}}}}}"#
    );
    assert!(send(&server, "/mcp", &agent, &propose).contains("reserved"));
    let approve = r#"{"reservation":7,"decision":"approve","reviewed":true}"#;
    let said = send(&server, "/review", &person, approve);
    assert!(said.contains("posted"), "{said}");
    server.notary.clone()
}

/// How much of a file was written to. A journal ends in zeros kept ready.
fn written(bytes: &[u8]) -> usize {
    bytes.iter().rposition(|b| *b != 0).unwrap() + 1
}

fn flip_near_the_end(path: &Path) {
    let mut bytes = std::fs::read(path).unwrap();
    let at = written(&bytes) - 60;
    bytes[at] ^= 0x08;
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_killed_server_starts_again_with_everything_it_acknowledged() {
    let files = Files::new("again");
    let notary = a_day_of_work(&files);
    let (ok, before) = files.check(Some(&notary));
    assert!(ok, "{before}");
    assert!(before.contains("the signed log vouches for all"));
    drop(files.serve(&[]).unwrap());
    let (ok, after) = files.check(Some(&notary));
    assert!(ok);
    assert_eq!(before, after, "a restart changes nothing");
    let _ = std::fs::remove_dir_all(files.0);
}

/// Sectors are written in any order. Whichever is missing when the power goes,
/// nobody was answered yet, and the server starts as if nobody had asked.
#[test]
fn a_power_cut_while_a_booking_is_approved_stops_no_restart() {
    let files = Files::new("sectors");
    let server = files.serve(&[]).unwrap();
    let (agent, person) = (token(&[]), token(&["--reviewer", "ben"]));
    let mut tried = 0;
    // Each time the flush begins somewhere else in a sector.
    for id in 7..12 {
        let fee = format!(
            r#"{{"kind":"fee","currency":"EUR","amount":"{id}.00","effective":"2026-06-02"}}"#
        );
        let propose = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"propose_booking","arguments":{{"id":{id},"reading":{fee},"second_reading":{fee}}}}}}}"#
        );
        assert!(send(&server, "/mcp", &agent, &propose).contains("reserved"));
        let from = std::fs::read(files.log()).unwrap().len();
        let approve = format!(r#"{{"reservation":{id},"decision":"approve","reviewed":true}}"#);
        assert!(send(&server, "/review", &person, &approve).contains("posted"));
        let (log, journal) = (files.log(), files.journal());
        let (log, journal) = (std::fs::read(log).unwrap(), std::fs::read(journal).unwrap());
        let mut begin = from;
        while begin < log.len() {
            let end = log.len().min((begin / 512 + 1) * 512);
            // One flipped bit can look the same as a hole of two bytes.
            if end - begin > 2 {
                let cut = Files::new("sectors-cut");
                let mut holed = log.clone();
                holed[begin..end].fill(0);
                std::fs::write(cut.log(), holed).unwrap();
                std::fs::write(cut.journal(), &journal).unwrap();
                let started = cut.serve(&[]).map(drop);
                assert_eq!(started, Ok(()), "{begin} to {end}, of {from} on");
                let _ = std::fs::remove_dir_all(cut.0);
                tried += 1;
            }
            begin = end;
        }
    }
    assert!(tried >= 10, "{tried} sectors");
    drop(server);
    let _ = std::fs::remove_dir_all(files.0);
}

#[test]
fn one_flipped_bit_in_the_last_booking_is_not_shrugged_off() {
    let files = Files::new("flipped");
    let notary = a_day_of_work(&files);
    flip_near_the_end(&files.journal());
    for notary in [None, Some(notary.as_str())] {
        let (ok, said) = files.check(notary);
        assert!(!ok && said.contains("damaged at byte"), "{said}");
    }
    let refused = files.serve(&[]).err().expect("it must not start");
    assert!(refused.contains("damaged at byte"), "{refused}");
    // Not even an operator who insists can have a damaged record.
    assert!(files.serve(&["--adopt-journal"]).is_err());
    let _ = std::fs::remove_dir_all(files.0);
}

#[test]
fn a_journal_that_lost_its_end_is_caught_by_the_log() {
    let files = Files::new("short");
    let notary = a_day_of_work(&files);
    let mut bytes = std::fs::read(files.journal()).unwrap();
    bytes.truncate(written(&bytes) - 1);
    std::fs::write(files.journal(), &bytes).unwrap();

    // By itself this is exactly what a crash looks like, and the checker
    // does not claim to know better.
    let (ok, said) = files.check(None);
    assert!(ok && said.contains("whether its end is missing"), "{said}");

    let (ok, said) = files.check(Some(&notary));
    assert!(!ok && said.contains("known to have held"), "{said}");
    let refused = files.serve(&[]).err().expect("it must not start");
    assert!(refused.contains("known to have held"), "{refused}");
    // Refusing left the evidence alone.
    assert!(std::fs::read(files.journal()).unwrap() == bytes);

    // An operator who knows what happened can go on, on the record.
    drop(files.serve(&["--adopt-journal"]).unwrap());
    let log = std::fs::read(files.log()).unwrap();
    assert!(String::from_utf8_lossy(&log).contains(r#""adopted":true"#));
    drop(files.serve(&[]).unwrap());
    let _ = std::fs::remove_dir_all(files.0);
}

#[test]
fn a_standby_copy_of_both_files_can_be_served_from() {
    let files = Files::new("standby");
    let copy = Files::new("standby-copy");
    let notary = a_day_of_work(&files);
    let (ok, said) = run(&[
        "follow",
        "--journal",
        files.journal().to_str().unwrap(),
        "--archive",
        files.log().to_str().unwrap(),
        "--notary",
        &notary,
        "--to",
        copy.0.to_str().unwrap(),
    ]);
    assert!(ok, "{said}");
    assert_eq!(
        files.check(Some(&notary)).1.lines().last(),
        copy.check(Some(&notary)).1.lines().last()
    );
    drop(copy.serve(&[]).unwrap());
    let _ = std::fs::remove_dir_all(files.0);
    let _ = std::fs::remove_dir_all(copy.0);
}

#[test]
fn history_is_kept_beside_a_journal_and_not_without_one() {
    let files = Files::new("history");
    let dir = files.0.join("history");
    let past = ["--history", dir.to_str().unwrap()];
    drop(files.serve(&past).unwrap());
    assert!(dir.is_dir());
    a_day_of_work(&files);
    // Begun without it, or with it, it is the same office.
    drop(files.serve(&past).unwrap());
    drop(files.serve(&[]).unwrap());
    let mut args = vec!["serve", "--listen", "127.0.0.1:0", "--demo-keys"];
    args.extend(past);
    let (ok, said) = run(&args);
    assert!(!ok && said.contains("--journal"), "{said}");
    // A checkpoint that is none.
    std::fs::write(dir.join("checkpoint"), b"not one").unwrap();
    let said = files.serve(&past).err().expect("it is damaged");
    assert!(said.contains("move its directory away"), "{said}");
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(files.serve(&past).is_ok());
}

#[test]
fn the_first_of_two_approvals_survives_the_server() {
    let files = Files::new("two-people");
    let server = files.serve(&[]).unwrap();
    let agent = token(&[]);
    let (ben, clara) = (
        token(&["--reviewer", "ben"]),
        token(&["--reviewer", "clara"]),
    );
    let call = |name: &str, arguments: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
        )
    };
    // The demo office has a capital call on file that asks for payment
    // to an account nobody has on file.
    let listed = send(&server, "/mcp", &agent, &call("transactions", "{}"));
    let after = listed
        .split_once(r#"\"date\":\"2026-05-05\",\"document\":\""#)
        .or_else(|| listed.split_once(r#""date":"2026-05-05","document":""#))
        .unwrap_or_else(|| panic!("{listed}"))
        .1;
    let notice = &after[..after.find(['"', '\\']).unwrap()];
    let plan = format!(
        r#"{{"steps":[{{"name":"notice","tool":"read_document","arguments":{{"document":"{notice}"}}}},{{"name":"booking","tool":"propose_booking","arguments":{{"id":9,"reading":{{"$from":"notice","at":"/reading"}},"evidence":{{"$from":"notice","at":"/evidence"}}}}}}],"return":["booking"]}}"#
    );
    let said = send(&server, "/mcp", &agent, &call("run_plan", &plan));
    assert!(said.contains("two people have to approve"), "{said}");
    assert!(!said.contains("WEST"), "{said}");

    let approve = r#"{"reservation":9,"decision":"approve","reviewed":true}"#;
    let first = send(&server, "/review", &ben, approve);
    assert!(first.contains("waits_for_a_second_person"), "{first}");
    drop(server);

    let server = files.serve(&[]).unwrap();
    let mut stream = TcpStream::connect(&server.address).unwrap();
    write!(
        stream,
        "GET /review HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {ben}\r\n\r\n"
    )
    .unwrap();
    let mut waiting = String::new();
    stream.read_to_string(&mut waiting).unwrap();
    assert!(
        waiting.contains(r#""first_approval_by":"ben""#)
            && waiting.contains("GB82WEST12345698765432"),
        "{waiting}"
    );
    let again = send(&server, "/review", &ben, approve);
    assert!(again.contains("you were the first"), "{again}");
    let second = send(&server, "/review", &clara, approve);
    assert!(second.contains(r#""status":"posted""#), "{second}");
    let notary = server.notary.clone();
    drop(server);
    let (sound, said) = files.check(Some(&notary));
    assert!(sound, "{said}");
}

/// Made by the 0.3.0 binary: one fee booked, one still waiting, two answers.
#[test]
fn what_the_version_before_left_on_disk_is_gone_on_with() {
    let files = Files::new("before");
    std::fs::write(files.log(), include_bytes!("golden/answers-0.3.0.log")).unwrap();
    let journal = include_bytes!("golden/books-0.3.0.journal");
    std::fs::write(files.journal(), journal).unwrap();
    let (agent, person) = (token(&[]), token(&["--reviewer", "ben"]));
    let nav =
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nav","arguments":{}}}"#;
    let approve = r#"{"reservation":2,"decision":"approve","reviewed":true}"#;
    let server = files.serve(&[]).unwrap();
    assert!(send(&server, "/mcp", &agent, nav).contains(r#""cash":"250240.46""#));
    assert!(send(&server, "/review", &person, approve).contains("posted"));
    drop(server);
    let server = files.serve(&[]).unwrap();
    assert!(send(&server, "/mcp", &agent, nav).contains(r#""cash":"250226.96""#));
    let notary = server.notary.clone();
    drop(server);
    let (log, log_holds) = (files.log(), files.check(Some(&notary)));
    assert!(log_holds.0, "{}", log_holds.1);
    let (whole, said) = run(&["verify-log", log.to_str().unwrap(), "--notary", &notary]);
    assert!(whole, "{said}");
    let _ = std::fs::remove_dir_all(files.0);
}
