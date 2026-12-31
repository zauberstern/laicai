//! The HTTP server, driven as a client would drive it: the real binary,
//! a real socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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
    start_with(Command::new(LAICAI), extra)
}

fn start_with(mut laicai: Command, extra: &[&str]) -> Server {
    let mut child = laicai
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

/// Asks as a newcomer, who does not wait for ever, and returns the status.
fn newcomer(server: &Server, token: &str) -> String {
    let ask = post(Some(token), &call(1, "nav", &json!({})));
    let ask = ask.replace("host: laicai", "connection: close");
    let mut stream = TcpStream::connect(&server.address).unwrap();
    let patience = Some(Duration::from_secs(10));
    stream.set_read_timeout(patience).unwrap();
    stream.write_all(ask.as_bytes()).unwrap();
    let mut status = [0; 12];
    stream.read_exact(&mut status).unwrap();
    String::from_utf8_lossy(&status[9..]).into_owned()
}

#[test]
fn clients_that_never_read_lock_nobody_out() {
    let server = start(&[]);
    let adler = token("1", "nav");
    // More of them than there are seats, each with more answers coming than
    // will fit on the way to it.
    let ask = "GET /metrics HTTP/1.1\r\n\r\n".repeat(4000);
    let deaf: Vec<TcpStream> = (0..600)
        .map(|_| {
            let mut stream = TcpStream::connect(&server.address).unwrap();
            stream.set_nonblocking(true).unwrap();
            let _ = stream.write(ask.as_bytes());
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_secs(1));
    for _ in 0..20 {
        assert_eq!(newcomer(&server, &adler), "200");
    }
    drop(deaf);
}

#[test]
fn an_agent_that_takes_every_seat_makes_room_itself() {
    let server = start(&[]);
    let (adler, brandt) = (token("1", "nav"), token("2", "nav"));
    let ask = |token| post(Some(token), &call(1, "nav", &json!({})));
    let asked = |stream: &mut TcpStream, token| {
        stream.write_all(ask(token).as_bytes()).unwrap();
        let mut heard = [0; 12];
        stream.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"HTTP/1.1 200");
    };
    // Of all of them, this one has been quiet the longest.
    let mut quiet = TcpStream::connect(&server.address).unwrap();
    asked(&mut quiet, &brandt);
    let crowd: Vec<TcpStream> = (0..600)
        .map(|_| {
            let mut stream = TcpStream::connect(&server.address).unwrap();
            asked(&mut stream, &adler);
            stream
        })
        .collect();

    let last = ask(&brandt).replace("host: laicai", "connection: close");
    quiet.write_all(last.as_bytes()).unwrap();
    let mut rest = String::new();
    quiet.read_to_string(&mut rest).unwrap();
    assert!(rest.contains("HTTP/1.1 200"), "{rest}");
    drop(crowd);
}

/// How many of an agent's answers the server has counted.
fn counted(server: &Server, line: &str) -> u64 {
    let metrics = "GET /metrics HTTP/1.1\r\nconnection: close\r\n\r\n";
    let text = raw(server, metrics);
    let found = text.lines().find_map(|l| l.strip_prefix(line));
    found.map_or(0, |count| count.trim().parse().unwrap())
}

#[test]
fn an_agent_that_asks_a_lot_keeps_only_itself_waiting() {
    let server = start(&[]);
    let (adler, brandt) = (
        token("1", "nav,custody,exposure,private_assets,overview"),
        token("2", "nav"),
    );
    let page = post(Some(&adler), &call(1, "overview", &json!({})));
    // Two hundred ask, each again as soon as it is answered, until the
    // server is gone.
    for _ in 0..200 {
        let (address, page) = (server.address.clone(), page.clone());
        std::thread::spawn(move || {
            let mut stream = BufReader::new(TcpStream::connect(address).unwrap());
            while stream.get_mut().write_all(page.as_bytes()).is_ok() && answer(&mut stream) {}
        });
    }
    let line = "laicai_requests_total{what=\"overview\",outcome=\"answered\"}";
    while counted(&server, line) < 400 {
        std::thread::sleep(Duration::from_millis(10));
    }
    let before = counted(&server, line);
    for _ in 0..40 {
        assert_eq!(newcomer(&server, &brandt), "200");
    }
    let meanwhile = counted(&server, line) - before;
    // In one line with two hundred others, each would have waited for about
    // as many answers.
    assert!(
        meanwhile < 40 * 60,
        "{meanwhile} answers to the crowd for 40"
    );
}

/// Reads one answer and whether there was one.
fn answer(from: &mut impl BufRead) -> bool {
    let mut length = 0;
    let mut line = String::new();
    while from.read_line(&mut line).is_ok_and(|n| n > 2) {
        if let Some(n) = line.strip_prefix("content-length: ") {
            length = n.trim().parse().unwrap();
        }
        line.clear();
    }
    length > 0 && std::io::copy(&mut from.take(length), &mut std::io::sink()).is_ok()
}

#[test]
fn an_agent_with_too_much_at_once_waits_and_does_not_fill_the_room() {
    let server = start(&[]);
    let tools = "nav,custody,exposure,private_assets,overview";
    let (adler, brandt) = (token("1", tools), token("2", "nav"));
    let page = post(Some(&adler), &call(1, "overview", &json!({}))).repeat(4);
    let all_ask = |n: usize| -> Vec<TcpStream> {
        let ask = |_| {
            let mut stream = TcpStream::connect(&server.address).unwrap();
            stream.write_all(page.as_bytes()).unwrap();
            stream
        };
        (0..n).map(ask).collect()
    };
    // As long as there is room, all of it is answered and none refused.
    for mut stream in all_ask(450) {
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut heard = String::new();
        stream.read_to_string(&mut heard).unwrap();
        let told: Vec<u16> = responses(&heard)
            .iter()
            .map(|(status, _)| *status)
            .collect();
        assert_eq!(told, [200; 4]);
    }

    // With every seat taken by one agent that has something to ask on each,
    // half of them are outside, and make room for somebody else.
    let crowd = all_ask(512);
    for _ in 0..20 {
        assert_eq!(newcomer(&server, &brandt), "200");
    }
    drop(crowd);
}

#[cfg(target_os = "linux")]
#[test]
fn large_requests_do_not_add_up_to_more_than_there_is_memory_for() {
    let server = start(&[]);
    let adler = token("1", "nav");
    // Two bytes to send for each value to keep.
    let body = format!("[{}0]", "0,".repeat((1 << 19) - 8));
    let ask = &post(Some(&adler), &body);
    std::thread::scope(|scope| {
        for _ in 0..24 {
            scope.spawn(|| {
                loop {
                    let asked = Instant::now();
                    let mut stream = TcpStream::connect(&server.address).unwrap();
                    stream.write_all(ask.as_bytes()).unwrap();
                    stream.shutdown(std::net::Shutdown::Write).unwrap();
                    let mut heard = String::new();
                    stream.read_to_string(&mut heard).unwrap();
                    if responses(&heard)[0].0 == 202 {
                        break;
                    }
                    // They are read one or two at a time. On a slow machine
                    // that is longer than one of them may wait outside, and
                    // then it is told to come again, but not before.
                    assert_eq!(responses(&heard)[0].0, 429, "{heard}");
                    assert!(asked.elapsed() >= Duration::from_secs(5), "{heard}");
                }
            });
        }
    });
    let status = std::fs::read_to_string(format!("/proc/{}/status", server.child.id())).unwrap();
    let peak = status.lines().find(|line| line.starts_with("VmHWM:"));
    let peak: u32 = peak
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        peak < 300_000,
        "{peak} kB, and one of them takes some 40,000"
    );
}

#[test]
fn one_agent_has_so_much_space_for_what_it_has_begun_to_send() {
    let server = start(&[]);
    let (adler, brandt) = (token("1", "nav"), token("2", "nav"));
    let begun = |token: &str| {
        let body = " ".repeat(1 << 20);
        let ask = post(Some(token), &body);
        let head = ask.len() - body.len();
        let mut stream = TcpStream::connect(&server.address).unwrap();
        stream.write_all(&ask.as_bytes()[..head]).unwrap();
        stream
    };
    let mut heard = [0; 12];
    let first: Vec<_> = (0..128).map(|_| begun(&adler)).collect();
    // Which of them the server has seen by now is known when one is refused.
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let mut more = begun(&adler);
        let wait = Some(Duration::from_millis(100));
        more.set_read_timeout(wait).unwrap();
        if more.read_exact(&mut heard).is_ok() {
            break;
        }
        assert!(Instant::now() < until, "it may send without end");
    }
    assert_eq!(&heard, b"HTTP/1.1 429");
    // Somebody else has their own, and it is given back.
    let mut other = begun(&brandt);
    other.write_all(&vec![b' '; 1 << 20]).unwrap();
    other.read_exact(&mut heard).unwrap();
    assert_eq!(&heard, b"HTTP/1.1 400");
    drop(first);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let mut again = begun(&adler);
        if again.write_all(&vec![b' '; 1 << 20]).is_ok()
            && again.read_exact(&mut heard).is_ok()
            && &heard == b"HTTP/1.1 400"
        {
            break;
        }
        assert!(Instant::now() < until, "it is not given back");
    }
}

#[test]
fn the_review_door_reads_nothing_long() {
    let server = start(&[]);
    let adler = token("1", "nav");
    let ask = post(Some(&adler), &" ".repeat(1 << 20)).replacen("/mcp", "/review", 1);
    let body_from = ask.len() - (1 << 20);
    let mut stream = TcpStream::connect(&server.address).unwrap();
    stream.write_all(&ask.as_bytes()[..body_from]).unwrap();
    let mut heard = [0; 12];
    stream.read_exact(&mut heard).unwrap();
    assert_eq!(&heard, b"HTTP/1.1 413");
}

#[cfg(unix)]
#[test]
fn told_to_stop_it_answers_what_it_was_asked_and_ends_well() {
    let mut server = start(&[]);
    let adler = token("1", "nav");
    let ask = post(Some(&adler), &call(1, "nav", &json!({})));
    let mut agents: Vec<TcpStream> = (0..64)
        .map(|_| TcpStream::connect(&server.address).unwrap())
        .collect();
    for agent in &mut agents {
        agent.write_all(ask.as_bytes()).unwrap();
        assert!(answer(&mut BufReader::new(agent)));
    }
    // A few say nothing, and one has only begun.
    let quiet = agents.split_off(60);
    let mut begun = TcpStream::connect(&server.address).unwrap();
    begun.write_all(&ask.as_bytes()[..40]).unwrap();
    for agent in &mut agents {
        agent.write_all(ask.as_bytes()).unwrap();
    }
    let stopped = Command::new("kill")
        .args(["-TERM", &server.child.id().to_string()])
        .status();
    assert!(stopped.unwrap().success());
    let started = Instant::now();
    for agent in agents {
        let mut heard = String::new();
        BufReader::new(agent).read_to_string(&mut heard).unwrap();
        assert_eq!(responses(&heard)[0].0, 200, "{heard}");
    }
    assert_eq!(server.child.wait().unwrap().code(), Some(0));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "nobody is waited for"
    );
    drop((quiet, begun));
}

#[test]
fn what_will_be_refused_is_refused_before_the_body() {
    let server = start(&[]);
    let adler = token("1", "nav");
    let mut forged = adler.clone();
    let last = if forged.ends_with('0') { "1" } else { "0" };
    forged.replace_range(forged.len() - 1.., last);
    let bearer = |token: &str| format!("authorization: Bearer {token}\r\n");

    // Only the head is ever sent, and the answer comes all the same.
    for (first, header, status) in [
        ("POST /mcp", String::new(), 401),
        ("POST /mcp", bearer(&forged), 401),
        ("POST /mcp/2", bearer(&adler), 403),
        ("POST /review", bearer(&forged), 401),
        ("POST /elsewhere", bearer(&adler), 404),
        ("POST /metrics", bearer(&adler), 405),
        (
            "POST /mcp",
            format!("{}origin: http://evil.example\r\n", bearer(&adler)),
            403,
        ),
    ] {
        let head = format!("{first} HTTP/1.1\r\n{header}content-length: 1000000\r\n\r\n");
        let started = Instant::now();
        let reply = raw(&server, &head);
        assert_eq!(responses(&reply)[0].0, status, "{first} {header}");
        assert!(reply.contains("connection: close"), "{reply}");
        assert!(started.elapsed() < Duration::from_secs(5), "{first}");
    }

    // One that sends the body regardless still hears why it was refused.
    let body = "x".repeat(1_000_000);
    let reply = raw(&server, &post(Some(&forged), &body));
    assert_eq!(responses(&reply)[0].0, 401);

    let metrics = "GET /metrics HTTP/1.1\r\nconnection: close\r\n\r\n";
    let counted = raw(&server, metrics);
    let line = "laicai_requests_total{what=\"unread\",outcome=\"denied\"} 5";
    assert!(counted.contains(line), "{counted}");

    // And whoever may, sends as much as before, in as many pieces.
    let text = json!({ "text": "x".repeat(200_000) });
    let ask = post(Some(&adler), &call(1, "verify_claims", &text));
    let ask = ask.replace("host: laicai", "connection: close");
    let mut stream = TcpStream::connect(&server.address).unwrap();
    for piece in ask.as_bytes().chunks(30_000) {
        stream.write_all(piece).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert_eq!(responses(&reply)[0].0, 200);
}

#[cfg(unix)]
#[test]
fn running_out_of_files_shuts_nobody_out() {
    let mut few = Command::new("sh");
    few.args(["-c", "ulimit -n 40 && exec \"$0\" \"$@\"", LAICAI]);
    let server = start_with(few, &[]);
    let adler = token("1", "nav");
    let strangers: Vec<TcpStream> = (0..80)
        .map(|_| TcpStream::connect(&server.address).unwrap())
        .collect();
    for _ in 0..20 {
        assert_eq!(newcomer(&server, &adler), "200");
    }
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
    // Each answer follows its question. The log also notes how far the journal has got,
    // and where a signature stands in the middle of a flush: one question had two answers.
    let log = std::fs::read(archive).unwrap();
    let log = String::from_utf8_lossy(&log);
    let notes = log.matches(r#""event":"books""#).count();
    let midway = log.matches(r#"{"event":"more"}"#).count();
    assert!(notes > 0);
    let entries = format!("{} entries", 2 * answered + notes + midway);
    assert!(said.contains(&entries), "{said}");
}
