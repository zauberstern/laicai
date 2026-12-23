//! Company logins against the real server: a provider of our own signs the
//! tokens, and a client finds its way in as the MCP specification has it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");

struct Server(Child, String);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(dir: &Path) -> Server {
    let mut child = Command::new(LAICAI)
        .args(["serve", "--listen", "127.0.0.1:0", "--demo-keys", "--sso"])
        .arg(dir.join("sso.json"))
        .arg("--revoked")
        .arg(dir.join("revoked"))
        .arg("--archive")
        .arg(dir.join("log"))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut errors = BufReader::new(child.stderr.take().unwrap());
    let mut said = String::new();
    let address = loop {
        let mut line = String::new();
        assert!(errors.read_line(&mut line).unwrap() > 0, "{said}");
        said.push_str(&line);
        if let Some((_, rest)) = line.split_once("http://") {
            break rest.split_once("/mcp").unwrap().0.to_owned();
        }
    };
    std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::sink()));
    Server(child, address)
}

/// One request on a connection of its own: the status, and all of the reply.
fn ask(server: &Server, line: &str, token: Option<&str>, body: &Value) -> (u16, String) {
    let bearer = token.map_or(String::new(), |t| format!("authorization: Bearer {t}\r\n"));
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut stream = TcpStream::connect(&server.1).unwrap();
    write!(
        stream,
        "{line} HTTP/1.1\r\nconnection: close\r\n{bearer}content-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    (reply[9..12].parse().unwrap(), reply)
}

fn call(tool: &str, arguments: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments } })
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(char::from(LETTERS[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

fn token(key: &SigningKey, subject: &str, client: &str, groups: &Value) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let claims = json!({
        "iss": "https://login.example", "aud": "https://laicai.example/mcp",
        "sub": subject, "client_id": client, "groups": groups, "exp": now.as_secs() + 600,
    });
    let part = |v: &Value| base64(v.to_string().as_bytes());
    let signed = format!(
        "{}.{}",
        part(&json!({ "alg": "EdDSA", "typ": "at+jwt" })),
        part(&claims)
    );
    let signature = base64(&key.sign(signed.as_bytes()).to_bytes());
    format!("{signed}.{signature}")
}

fn publish(dir: &Path, key: &SigningKey) {
    let x = base64(key.verifying_key().as_bytes());
    let set = json!({ "keys": [{ "kty": "OKP", "crv": "Ed25519", "x": x }] });
    std::fs::write(dir.join("keys.json"), set.to_string()).unwrap();
}

fn office() -> (PathBuf, SigningKey) {
    let dir = std::env::temp_dir().join(format!("laicai-sso-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let key = SigningKey::from_bytes(&[9; 32]);
    publish(&dir, &key);
    let agent = |group: &str, cell: u32| {
        json!({ "when": { "groups": group, "client_id": "copilot" }, "cell": cell,
                "tools": ["nav", "propose_booking"] })
    };
    let rules = json!({
        "issuer": "https://login.example", "resource": "https://laicai.example/mcp",
        "scopes": ["laicai"], "keys": "keys.json",
        "grants": [
            agent("adler", 1), agent("brandt", 2),
            { "when": { "groups": "adler", "client_id": "desk" }, "cell": 1, "review": true },
        ],
    });
    std::fs::write(dir.join("sso.json"), rules.to_string()).unwrap();
    std::fs::write(dir.join("revoked"), "").unwrap();
    (dir, key)
}

#[test]
fn people_and_agents_come_in_by_the_companys_own_login() {
    let (dir, key) = office();
    let server = start(&dir);
    let nav = call("nav", &json!({}));

    // A client that knows nothing is told where to ask.
    let (status, reply) = ask(&server, "POST /mcp", None, &nav);
    assert_eq!(status, 401);
    let place = "/.well-known/oauth-protected-resource/mcp";
    assert!(
        reply.contains(&format!(
            "www-authenticate: Bearer resource_metadata=\"https://laicai.example{place}\", scope=\"laicai\"\r\n"
        )),
        "{reply}"
    );
    let (status, reply) = ask(&server, &format!("GET {place}"), None, &Value::Null);
    let about: Value = serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(status, 200);
    assert_eq!(about["resource"], "https://laicai.example/mcp");
    assert_eq!(
        about["authorization_servers"],
        json!(["https://login.example"])
    );

    // The agent works under the login of the person who runs it.
    let agent = token(&key, "u-17", "copilot", &json!(["adler"]));
    assert_eq!(ask(&server, "POST /mcp", Some(&agent), &nav).0, 200);
    let fee =
        json!({ "kind": "fee", "amount": "10.00", "currency": "EUR", "effective": "2026-06-02" });
    let proposal = call("propose_booking", &json!({ "id": 7, "reading": fee }));
    assert_eq!(ask(&server, "POST /mcp", Some(&agent), &proposal).0, 200);

    // It cannot approve with the token it proposed with. The person can,
    // from the program that is for that.
    let yes = json!({ "reservation": 7, "decision": "approve", "reviewed": true });
    assert_eq!(ask(&server, "POST /review", Some(&agent), &yes).0, 403);
    let person = token(&key, "u-17", "desk", &json!(["adler"]));
    assert_eq!(ask(&server, "POST /mcp", Some(&person), &nav).0, 403);
    let (status, reply) = ask(&server, "POST /review", Some(&person), &yes);
    assert_eq!(status, 200, "{reply}");
    let log = std::fs::read(dir.join("log")).unwrap();
    let log = String::from_utf8_lossy(&log);
    assert!(log.contains(r#""agent":"u-17""#) && log.contains(r#""by":"u-17""#));

    // Somebody with two clients says which.
    let both = token(&key, "u-18", "copilot", &json!(["adler", "brandt"]));
    assert_eq!(ask(&server, "POST /mcp", Some(&both), &nav).0, 400);
    let one = ask(&server, "POST /mcp/1", Some(&both), &nav);
    let two = ask(&server, "POST /mcp/2", Some(&both), &nav);
    assert_eq!((one.0, two.0), (200, 200));
    let worth = |reply: &str| {
        let body: Value = serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
        body["result"]["structuredContent"]["data"]["nav"].clone()
    };
    assert_ne!(worth(&one.1), worth(&two.1));
    assert_eq!(ask(&server, "POST /mcp/3", Some(&both), &nav).0, 403);

    // Taken back by name, like any other.
    std::fs::write(dir.join("revoked"), "holder u-18\n").unwrap();
    assert_eq!(ask(&server, "POST /mcp/1", Some(&both), &nav).0, 401);

    // The provider changes its key, and what the old one signed is void,
    // sessions under way included. Without keys nobody comes in by login.
    let next = SigningKey::from_bytes(&[10; 32]);
    publish(&dir, &next);
    assert_eq!(ask(&server, "POST /mcp", Some(&agent), &nav).0, 401);
    let agent = token(&next, "u-17", "copilot", &json!(["adler"]));
    assert_eq!(ask(&server, "POST /mcp", Some(&agent), &nav).0, 200);
    std::fs::write(dir.join("keys.json"), "<html>").unwrap();
    assert_eq!(ask(&server, "POST /mcp", Some(&agent), &nav).0, 503);
}
