//! `serve --servers`: real child processes behind a real socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

/// A vendor in a dozen lines of shell. `slow` takes its time, `env` says
/// how much of laicai's environment it can see, `die` drops dead.
const VENDOR: &str = r#"
while read -r line; do
  id=$(printf %s "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
  say() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$1"; }
  case "$line" in
    *laicai-hello*) echo '{"jsonrpc":"2.0","id":"laicai-hello","result":{}}' ;;
    *tools/list*) say '{"tools":[{"name":"slow"},{"name":"env"},{"name":"die"}]}' ;;
    *'"name":"slow"'*) sleep 3; say '{"content":[{"type":"text","text":"done"}]}' ;;
    *'"name":"env"'*) say "{\"content\":[{\"type\":\"text\",\"text\":\"$(env | grep -c LAICAI_)\"}]}" ;;
    *'"name":"die"'*) exit 1 ;;
  esac
done
"#;

struct Server {
    child: Child,
    address: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(args: &[&str]) -> Server {
        let mut child = Command::new(LAICAI)
            .args(["serve", "--listen", "127.0.0.1:0", "--demo-keys"])
            .args(args)
            .env("LAICAI_SECRET_OF_SOME_KIND", "seed")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let address = lines
            .find_map(|line| {
                let line = line.unwrap();
                Some(
                    line.split_once("http://")?
                        .1
                        .split_once("/mcp")?
                        .0
                        .to_owned(),
                )
            })
            .expect("the server says where it listens");
        // Whatever else it has to say has to go somewhere.
        std::thread::spawn(move || lines.for_each(drop));
        Server { child, address }
    }

    fn http(&self, method: &str, path: &str, token: &str, body: &Value) -> (u16, Value) {
        let body = body.to_string();
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nhost: laicai\r\nconnection: close\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        (
            head[9..12].parse().unwrap(),
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }

    fn ask(&self, token: &str, method: &str, params: &Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (status, reply) = self.http("POST", "/mcp", token, &body);
        assert_eq!(status, 200);
        reply["result"].clone()
    }

    fn call(&self, token: &str, tool: &str) -> Value {
        self.ask(
            token,
            "tools/call",
            &json!({ "name": tool, "arguments": {} }),
        )
    }
}

fn run(args: &[&str]) -> String {
    let out = Command::new(LAICAI).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn several_servers_are_reached_through_one() {
    let dir = std::env::temp_dir().join(format!("laicai-servers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (script, rules, archive) = (file("vendor.sh"), file("servers.json"), file("answers.log"));
    let _ = std::fs::remove_file(&archive);
    std::fs::write(&script, VENDOR).unwrap();

    // A vendor in shell, laicai itself as another, and one that is not there.
    let token = |cell: &str| {
        run(&[
            "token",
            "--demo-keys",
            "--cell",
            cell,
            "--agent",
            "copilot",
            "--tools",
            "nav,exposure,transactions,custody,calculate,verify_claims,servers",
        ])
    };
    let vendor = ["sh", &script];
    let inner = token("2");
    let books = [LAICAI, "serve", "--demo-keys", "--token", &inner];
    let pins = |command: &[&str], rule: &dyn Fn(&str) -> &'static str| {
        let args = [&["proxy", "--pin", "--"], command].concat();
        let pins: Value = serde_json::from_str(&run(&args)).unwrap();
        let tools = pins["tools"].as_object().unwrap().iter();
        tools
            .map(|(name, pin)| (name.clone(), json!({ "pin": pin, "rule": rule(name) })))
            .collect::<serde_json::Map<_, _>>()
    };
    let shell = pins(&vendor, &|name| {
        if name == "env" { "review" } else { "allow" }
    });
    let servers = json!({ "servers": {
        "shell": { "command": vendor, "clients": [1], "agents": "any", "tools": shell },
        "books": { "command": books, "clients": [1], "agents": ["copilot"], "tools": pins(&books, &|_| "allow") },
        "gone": { "command": ["/nonexistent/server"], "clients": "any", "agents": "any", "tools": shell },
    }});
    std::fs::write(&rules, servers.to_string()).unwrap();

    let server = Server::start(&["--servers", &rules, "--archive", &archive]);
    let (adler, brandt) = (token("1"), token("2"));
    let listed = |token: &str, prefix: &str| {
        let listing = server.ask(token, "tools/list", &json!({}));
        let tools = listing["tools"].as_array().unwrap().clone();
        tools
            .iter()
            .filter(|t| t["name"].as_str().unwrap().starts_with(prefix))
            .count()
    };
    assert_eq!(
        (listed(&adler, "shell__"), listed(&adler, "gone__")),
        (3, 0)
    );
    assert_eq!(listed(&adler, "books__"), 6);
    assert_eq!(listed(&brandt, "shell__") + listed(&brandt, "books__"), 0);

    // Two servers, one door: its own books and another set.
    let own = server.call(&adler, "nav");
    let other = server.call(&adler, "books__nav");
    assert_ne!(
        own["structuredContent"]["data"]["nav"],
        other["structuredContent"]["data"]["nav"]
    );
    assert!(other["_meta"]["laicai/receipt"]["signature"].is_string());

    // While one vendor dawdles, everybody else is answered.
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| server.call(&adler, "shell__slow"));
        std::thread::sleep(Duration::from_millis(500));
        let started = Instant::now();
        server.call(&brandt, "nav");
        server.call(&adler, "books__nav");
        assert!(!slow.is_finished(), "the vendor was to take three seconds");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(slow.join().unwrap()["content"][0]["text"], "done");
    });

    // A call that waits for a person, who lets it go. The vendor sees none
    // of laicai's environment, where the seeds are.
    assert_eq!(server.call(&adler, "shell__env")["isError"], true);
    let ben = run(&["token", "--demo-keys", "--cell", "1", "--reviewer", "ben"]);
    let (_, waiting) = server.http("GET", "/review", &ben, &Value::Null);
    let decision =
        json!({ "call": waiting["calls"][0]["call"], "decision": "release", "reviewed": true });
    let (status, said) = server.http("POST", "/review", &ben, &decision);
    assert_eq!((status, &said["status"]), (200, &json!("released")));
    let seen = server.call(&adler, "shell__env");
    assert_eq!(seen["content"][0]["text"], "0", "{seen}");

    // One that drops dead is reported, and is started again.
    let died = server.call(&adler, "shell__die");
    assert!(
        died["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no answer came")
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    while listed(&adler, "shell__") == 0 || server.call(&adler, "shell__slow")["isError"] == true {
        assert!(Instant::now() < deadline, "it did not come back");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn servers_need_the_door_that_many_agents_use() {
    let token = run(&["token", "--demo-keys", "--cell", "1"]);
    let out = Command::new(LAICAI)
        .args(["serve", "--demo-keys", "--token", &token, "--servers", "x"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--listen"));
}
