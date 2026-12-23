//! The HTTP server, driven as a client would drive it: the real binary,
//! a real socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

/// A running server, stopped when the test ends.
struct Server {
    child: Child,
    address: String,
    /// The public key its log is signed under, as it announced it.
    notary: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(extra: &[&str]) -> Server {
    let mut child = Command::new(LAICAI)
        .args(["serve", "--listen", "127.0.0.1:0", "--demo-keys"])
        .args(extra)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let (address, notary) = lines
        .find_map(|line| {
            let line = line.unwrap();
            let (address, rest) = line.split_once("http://")?.1.split_once("/mcp")?;
            let notary = rest.split_once("notary ")?.1;
            Some((address.to_owned(), notary.to_owned()))
        })
        .expect("the server says where it listens");
    Server {
        child,
        address,
        notary,
    }
}

fn token(cell: &str, tools: &str) -> String {
    let out = Command::new(LAICAI)
        .args(["token", "--demo-keys", "--cell", cell, "--tools", tools])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Sends raw bytes on a fresh connection and returns everything sent back.
fn raw(server: &Server, request: &str) -> String {
    let mut stream = TcpStream::connect(&server.address).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

fn post(token: Option<&str>, body: &str) -> String {
    let auth = token.map_or(String::new(), |t| format!("authorization: Bearer {t}\r\n"));
    format!(
        "POST /mcp HTTP/1.1\r\nhost: laicai\r\n{auth}content-length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn call(id: u64, tool: &str, arguments: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
        .to_string()
}

/// The status and JSON body of each response in `replies`.
fn responses(replies: &str) -> Vec<(u16, Value)> {
    replies
        .split("HTTP/1.1 ")
        .skip(1)
        .map(|response| {
            let status = response[..3].parse().unwrap();
            let body = response.split_once("\r\n\r\n").unwrap().1;
            (status, serde_json::from_str(body).unwrap_or(Value::Null))
        })
        .collect()
}

#[test]
fn two_agents_are_served_over_http_and_the_record_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("laicai-listen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("answers.log");
    let _ = std::fs::remove_file(&archive);
    let archive = archive.to_str().unwrap();

    let server = start(&["--archive", archive]);
    let adler = token("1", "nav,verify_claims");
    let brandt = token("2", "nav");

    // Two requests down one connection, then a different agent.
    let close = "POST /mcp HTTP/1.1\r\nconnection: close\r\n";
    let nav = call(1, "nav", &json!({}));
    let last = format!(
        "{close}authorization: Bearer {adler}\r\ncontent-length: {}\r\n\r\n{nav}",
        nav.len()
    );
    let pipelined = format!("{}{last}", post(Some(&adler), &nav));
    let replies = responses(&raw(&server, &pipelined));
    assert_eq!(replies.len(), 2);
    let adler_nav = replies[0].1["result"]["structuredContent"]["data"]["nav"].clone();
    assert_eq!((replies[0].0, &adler_nav), (200, &json!("408952.96")));
    assert_eq!(
        replies[1].1["result"]["structuredContent"]["data"]["nav"],
        adler_nav
    );

    let other = responses(&raw(
        &server,
        &format!(
            "{close}authorization: Bearer {brandt}\r\ncontent-length: {}\r\n\r\n{nav}",
            nav.len()
        ),
    ));
    assert_ne!(
        other[0].1["result"]["structuredContent"]["data"]["nav"],
        adler_nav
    );
    // Brandt's agent was not granted the claim checker.
    let denied = call(2, "verify_claims", &json!({ "text": "1" }));
    let refused = responses(&raw(
        &server,
        &format!(
            "{close}authorization: Bearer {brandt}\r\ncontent-length: {}\r\n\r\n{denied}",
            denied.len()
        ),
    ));
    assert_eq!(refused[0].1["result"]["isError"], true);

    let metrics = raw(
        &server,
        "GET /metrics HTTP/1.1\r\nconnection: close\r\n\r\n",
    );
    assert!(
        metrics.contains("laicai_requests_total{what=\"nav\",outcome=\"answered\"} 3"),
        "{metrics}"
    );
    assert!(
        metrics.contains("laicai_requests_total{what=\"verify_claims\",outcome=\"refused\"} 1")
    );
    assert!(metrics.contains("laicai_sessions 2"));

    // Stop it the only way there is, and start again on the same archive.
    drop(server);
    let again = start(&["--archive", archive]);
    let reply = responses(&raw(
        &again,
        &format!(
            "{close}authorization: Bearer {adler}\r\ncontent-length: {}\r\n\r\n{nav}",
            nav.len()
        ),
    ));
    assert_eq!(
        reply[0].1["result"]["structuredContent"]["receipt"]["index"], 8,
        "{}",
        reply[0].1
    );
    drop(again);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_is_not_a_proper_request_from_an_agent_is_turned_away() {
    let server = start(&[]);
    let adler = token("1", "nav");
    let close = "POST /mcp HTTP/1.1\r\nconnection: close\r\n";
    let status = |request: String| raw(&server, &request)[9..12].to_owned();
    assert_eq!(
        status(format!("{close}content-length: 2\r\n\r\n{{}}")),
        "401"
    );
    assert_eq!(
        status(format!(
            "{close}authorization: Bearer lcap1.00.00\r\ncontent-length: 2\r\n\r\n{{}}"
        )),
        "401"
    );
    assert_eq!(
        status(format!(
            "{close}authorization: Bearer {adler}\r\norigin: http://evil.example\r\ncontent-length: 2\r\n\r\n{{}}"
        )),
        "403"
    );
    assert_eq!(
        status(format!(
            "{close}authorization: Bearer {adler}\r\ncontent-length: 1\r\n\r\n{{"
        )),
        "400"
    );
    assert_eq!(
        status(format!(
            "{close}authorization: Bearer {adler}\r\ntransfer-encoding: chunked\r\n\r\n"
        )),
        "501"
    );
    assert_eq!(
        status("GET /mcp HTTP/1.1\r\nconnection: close\r\n\r\n".into()),
        "405"
    );
    assert_eq!(
        status("GET /elsewhere HTTP/1.1\r\nconnection: close\r\n\r\n".into()),
        "404"
    );
    assert_eq!(
        status("GET /healthz HTTP/1.1\r\nconnection: close\r\n\r\n".into()),
        "200"
    );
    // A notification is accepted and gets no body.
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(
        status(format!(
            "{close}authorization: Bearer {adler}\r\ncontent-length: {}\r\n\r\n{note}",
            note.len()
        )),
        "202"
    );
}

#[test]
fn a_person_reviews_over_http_with_a_token_of_their_own() {
    let server = start(&[]);
    let copilot = token("1", "propose_booking");
    let out = Command::new(LAICAI)
        .args(["token", "--demo-keys", "--cell", "1", "--reviewer", "ben"])
        .output()
        .unwrap();
    let ben = String::from_utf8(out.stdout).unwrap().trim().to_owned();
    let send = |method: &str, path: &str, bearer: &str, body: &str| {
        let request = format!(
            "{method} {path} HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {bearer}\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        responses(&raw(&server, &request)).remove(0)
    };

    let fee =
        json!({ "kind": "fee", "currency": "EUR", "amount": "10.00", "effective": "2026-06-02" });
    let proposal = call(
        1,
        "propose_booking",
        &json!({ "id": 7, "reading": fee, "second_reading": fee }),
    );
    let reserved = send("POST", "/mcp", &copilot, &proposal);
    assert_eq!(
        reserved.1["result"]["structuredContent"]["data"]["status"],
        "reserved"
    );

    let approve = r#"{"reservation":7,"decision":"approve","reviewed":true}"#;
    assert_eq!(send("POST", "/review", &copilot, approve).0, 403);
    assert_eq!(send("POST", "/mcp", &ben, &proposal).0, 401);
    // A decision says everything or is not a decision.
    assert_eq!(
        send(
            "POST",
            "/review",
            &ben,
            r#"{"reservation":7,"decision":"approve"}"#
        )
        .0,
        400
    );
    assert_eq!(
        send(
            "POST",
            "/review",
            &ben,
            r#"{"reservation":7,"decision":"yes","reviewed":true}"#
        )
        .0,
        400
    );

    let waiting = send("GET", "/review", &ben, "");
    assert_eq!(waiting.0, 200);
    assert_eq!(waiting.1["waiting"][0]["reservation"], 7);
    assert_eq!(
        send("POST", "/review", &ben, approve),
        (200, json!({ "status": "posted" }))
    );
    let twice = send("POST", "/review", &ben, approve);
    assert_eq!((twice.0, &twice.1["status"]), (409, &json!("refused")));
    assert_eq!(send("GET", "/review", &ben, "").1, json!({ "waiting": [] }));
}

#[test]
fn what_waits_for_a_person_survives_the_server() {
    let dir = std::env::temp_dir().join(format!("laicai-queue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (archive, journal) = (dir.join("answers.log"), dir.join("books.journal"));
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_file(&journal);
    let files = [
        "--archive",
        archive.to_str().unwrap(),
        "--journal",
        journal.to_str().unwrap(),
    ];
    let ben = Command::new(LAICAI)
        .args(["token", "--demo-keys", "--cell", "1", "--reviewer", "ben"])
        .output()
        .unwrap();
    let ben = String::from_utf8(ben.stdout).unwrap().trim().to_owned();
    let review = |server: &Server, method: &str, body: &str| {
        let request = format!(
            "{method} /review HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {ben}\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        responses(&raw(server, &request)).remove(0)
    };

    let server = start(&files);
    let fee = json!({ "id": 7, "reading": {
        "kind": "fee", "amount": "10.00", "currency": "EUR", "effective": "2026-05-15" } });
    let ask = post(
        Some(&token("1", "propose_booking")),
        &call(1, "propose_booking", &fee),
    )
    .replace("host: laicai", "connection: close");
    raw(&server, &ask);
    let before = review(&server, "GET", "");
    assert_eq!(before.1["waiting"][0]["reservation"], 7);
    drop(server);

    let server = start(&files);
    assert_eq!(review(&server, "GET", ""), before);
    let approve = r#"{"reservation": 7, "decision": "approve", "reviewed": true}"#;
    let posted = review(&server, "POST", approve);
    assert_eq!(posted, (200, json!({ "status": "posted" })));
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn silent_connections_lock_nobody_out() {
    let server = start(&[]);
    let adler = token("1", "nav");
    let ask = post(Some(&adler), &call(1, "nav", &json!({})));

    // One agent is at work on a connection it means to keep.
    let mut kept = TcpStream::connect(&server.address).unwrap();
    let mut heard = [0; 12];
    kept.write_all(ask.as_bytes()).unwrap();
    kept.read_exact(&mut heard).unwrap();
    assert_eq!(&heard, b"HTTP/1.1 200");

    // Then more strangers than there are seats, half of them halfway
    // through a request they will never finish.
    let strangers: Vec<TcpStream> = (0..600)
        .map(|n| {
            let mut stranger = TcpStream::connect(&server.address).unwrap();
            if n % 2 == 0 {
                let _ = stranger.write_all(b"POST /mcp HTTP/1.1\r\n");
            }
            stranger
        })
        .collect();

    let newcomer = ask.replace("host: laicai", "connection: close");
    assert_eq!(responses(&raw(&server, &newcomer))[0].0, 200);

    // The agent that was here first still has its connection.
    kept.write_all(newcomer.as_bytes()).unwrap();
    let mut rest = String::new();
    kept.read_to_string(&mut rest).unwrap();
    assert!(rest.contains("HTTP/1.1 200"), "{rest}");
    drop(strangers);
}

#[test]
fn it_will_not_listen_beyond_the_loopback_on_its_own() {
    let out = Command::new(LAICAI)
        .args(["serve", "--listen", "0.0.0.0:0", "--demo-keys"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--behind-proxy"));
}

#[test]
fn every_answer_given_under_load_is_on_the_record() {
    let dir = std::env::temp_dir().join(format!("laicai-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (archive, journal) = (dir.join("answers.log"), dir.join("books.journal"));
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_file(&journal);
    let (archive, journal) = (archive.to_str().unwrap(), journal.to_str().unwrap());

    let server = start(&["--archive", archive, "--journal", journal]);
    let adler = token("1", "nav");
    let answered: usize = std::thread::scope(|scope| {
        let agents: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let nav = call(1, "nav", &json!({}));
                    let last = format!(
                        "POST /mcp HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {adler}\r\ncontent-length: {}\r\n\r\n{nav}",
                        nav.len()
                    );
                    let mut requests: String =
                        (0..24).map(|_| post(Some(&adler), &nav)).collect();
                    requests.push_str(&last);
                    responses(&raw(&server, &requests))
                        .iter()
                        .filter(|(status, _)| *status == 200)
                        .count()
                })
            })
            .collect();
        agents.into_iter().map(|agent| agent.join().unwrap()).sum()
    });
    assert_eq!(answered, 200);

    // Killed, not asked to stop. What was answered must already be there.
    let notary = server.notary.clone();
    drop(server);
    let audit = Command::new(LAICAI)
        .args(["verify-log", archive, "--notary", &notary])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&audit.stdout);
    assert!(
        audit.status.success(),
        "{}",
        String::from_utf8_lossy(&audit.stderr)
    );
    // Each answer follows its question, and the log also notes how far the journal has got.
    let log = std::fs::read(archive).unwrap();
    let notes = String::from_utf8_lossy(&log)
        .matches(r#""event":"books""#)
        .count();
    assert!(notes > 0);
    let entries = format!("{} entries", 2 * answered + notes);
    assert!(said.contains(&entries), "{said}");
}
