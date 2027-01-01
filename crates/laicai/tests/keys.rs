//! Who holds which key, how a capability is taken back, and whose rules
//! the server runs by: the real binary, as an operator would run it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const ISSUER: &str = "4141414141414141414141414141414141414141414141414141414141414141";
const NOTARY: &str = "4242424242424242424242424242424242424242424242424242424242424242";

fn laicai(args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(LAICAI);
    command.args(args);
    for name in ["ISSUER_SEED", "ISSUER_PUBLIC", "NOTARY_SEED"] {
        command.env_remove(format!("LAICAI_{name}"));
    }
    command.envs(env.iter().copied());
    command
}

fn run(args: &[&str], env: &[(&str, &str)]) -> (bool, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = laicai(args, env).stdin(Stdio::null()).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap().trim().to_owned();
    (status.success(), text(stdout), text(stderr))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

struct Server(Child, String);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(extra: &[&str], env: &[(&str, &str)]) -> Server {
    let mut args = vec!["serve", "--listen", "127.0.0.1:0"];
    args.extend(extra);
    let mut child = laicai(&args, env).stderr(Stdio::piped()).spawn().unwrap();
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
    // Keep reading, or the server would block on a full pipe.
    std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::sink()));
    Server(child, address)
}

/// Asks for the net asset value and returns the status and the body.
fn nav(server: &Server, token: &str) -> (u16, String) {
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nav"}}"#;
    let mut stream = TcpStream::connect(&server.1).unwrap();
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nconnection: close\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    (reply[9..12].parse().unwrap(), reply)
}

#[test]
fn a_server_checks_capabilities_with_a_key_that_cannot_make_one() {
    let seed = ("LAICAI_ISSUER_SEED", ISSUER);
    let rest = [
        ("LAICAI_NOTARY_SEED", NOTARY),
        ("LAICAI_PSEUDONYM_SEED", NOTARY),
    ];
    let (ok, public, _) = run(&["issuer-key"], &[seed]);
    assert!(ok && public.len() == 64 && public != ISSUER, "{public}");
    let (_, token, said) = run(&["token", "--cell", "1"], &[seed]);
    assert!(said.contains("revoke token"), "{said}");

    let serve = ["serve", "--listen", "127.0.0.1:0"];
    let public = ("LAICAI_ISSUER_PUBLIC", public.as_str());
    // Without the public key it says what to do, and with the seed at hand
    // it does not start, whatever else it was given.
    let (ok, _, said) = run(&serve, &rest);
    assert!(!ok && said.contains("issuer-key"), "{said}");
    let (ok, _, said) = run(&serve, &[rest[0], rest[1], seed, public]);
    assert!(!ok && said.contains("must not hold it"), "{said}");

    let server = start(&[], &[rest[0], rest[1], public]);
    assert_eq!(nav(&server, &token).0, 200);
    let other = ("LAICAI_ISSUER_SEED", NOTARY);
    let (_, forged, _) = run(&["token", "--cell", "1"], &[other]);
    assert_eq!(nav(&server, &forged).0, 401);
}

#[test]
fn a_capability_is_taken_back_while_the_server_runs() {
    let list = scratch("revoked");
    let list = list.to_str().unwrap();
    let token = || run(&["token", "--cell", "1", "--demo-keys"], &[]);
    let ((_, stolen, said), (_, kept, _)) = (token(), token());
    assert_ne!(stolen, kept, "two issued in one second are two");

    let options = ["--demo-keys", "--revoked", list];
    let args = [&["serve", "--listen", "127.0.0.1:0"][..], &options].concat();
    let (ok, _, why) = run(&args, &[]);
    assert!(!ok && why.contains(list), "a list that is not there: {why}");
    std::fs::write(list, "# taken back\nholder somebody else").unwrap();
    let server = start(&options, &[]);
    assert_eq!(nav(&server, &stolen).0, 200);

    let (ok, line, _) = run(&["revoke", "--revoked", list, "--token", &stolen], &[]);
    assert!(ok);
    assert!(said.ends_with(&line), "{said} is not taken back by {line}");
    assert_eq!(nav(&server, &stolen).0, 401);
    assert_eq!(nav(&server, &kept).0, 200);
    let written = std::fs::read_to_string(list).unwrap();
    assert_eq!(
        written,
        format!("# taken back\nholder somebody else\n{line}\n")
    );

    // Damaged or gone, it lets nobody in until it is whole again.
    std::fs::write(list, "tokn 12").unwrap();
    assert_eq!(nav(&server, &kept).0, 503);
    std::fs::remove_file(list).unwrap();
    assert_eq!(nav(&server, &kept).0, 503);
    std::fs::write(list, "").unwrap();
    assert_eq!(nav(&server, &kept).0, 200);
    let (ok, _, _) = run(&["revoke", "--revoked", list, "--holder", "agent"], &[]);
    assert!(ok);
    assert_eq!(nav(&server, &kept).0, 401);
}

#[test]
fn an_office_serves_by_its_own_rules() {
    let rules = scratch("rules.cedar");
    let path = rules.to_str().unwrap();
    std::fs::write(
        &rules,
        r#"@id("only exposure here")
           permit (principal, action == Laicai::Action::"read_exposure", resource);"#,
    )
    .unwrap();
    let (ok, said, _) = run(&["check-policy", path], &[]);
    let line = |name: &str| said.lines().find(|l| l.starts_with(name)).unwrap();
    assert!(ok && !line("read_nav").contains("yes"), "{said}");
    assert_eq!(line("read_exposure").matches("yes").count(), 2);

    let (_, token, _) = run(&["token", "--cell", "1", "--demo-keys"], &[]);
    let server = start(&["--demo-keys", "--policy", path], &[]);
    let (_, reply) = nav(&server, &token);
    assert!(reply.contains(r#""isError":true"#), "{reply}");

    // Everything allowed is still not everything.
    std::fs::write(&rules, "permit (principal, action, resource);").unwrap();
    let (_, said, _) = run(&["check-policy", path], &[]);
    let post = said.lines().find(|l| l.starts_with("post_booking"));
    let words: Vec<&str> = post.unwrap().split_whitespace().collect();
    assert_eq!(words, ["post_booking", "no", "yes"]);

    std::fs::write(
        &rules,
        "permit (principal, action, resource) when { principal.cel };",
    )
    .unwrap();
    let serve = [
        "serve",
        "--listen",
        "127.0.0.1:0",
        "--demo-keys",
        "--policy",
        path,
    ];
    let (ok, _, said) = run(&serve, &[]);
    assert!(!ok && said.contains(path), "{said}");

    // The shipped rules are where to start from.
    let (_, shipped, _) = run(&["policy"], &[]);
    std::fs::write(&rules, shipped).unwrap();
    assert!(run(&["check-policy", path], &[]).0);
}

const RITA: &str = r#"permit (principal is Laicai::Agent, action == Laicai::Action::"read_nav", resource)
    when { principal == Laicai::Agent::"rita" };"#;

#[test]
fn nothing_is_called_proved_without_the_solver() {
    let rules = scratch("unproved.cedar");
    std::fs::write(&rules, RITA).unwrap();
    let check = ["check-policy", rules.to_str().unwrap(), "--prove"];
    let (ok, said, why) = run(&check, &[("CVC5", "/no/such/solver")]);
    assert!(!ok && said.is_empty(), "{said}");
    assert!(why.contains("cannot start cvc5"), "{why}");

    // One that answers and then stops, or answers nonsense.
    for broken in ["/bin/true", "/bin/cat"] {
        let (ok, said, why) = run(&check, &[("CVC5", broken)]);
        assert!(!ok && said.is_empty(), "{broken}: {said}");
        assert!(why.contains("nothing is proved"), "{broken}: {why}");
    }
}

#[test]
#[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
fn a_policy_is_proved_for_every_name() {
    let rules = scratch("proved.cedar");
    std::fs::write(&rules, RITA).unwrap();
    let path = rules.to_str().unwrap();
    // One agent is asked about, and it is not her.
    let (_, sampled, _) = run(&["check-policy", path], &[]);
    assert!(!sampled.contains("yes"), "{sampled}");
    let (ok, said, why) = run(&["check-policy", path, "--prove"], &[]);
    assert!(ok, "{why}");
    assert_eq!(said.matches("  proved  ").count(), 6, "{said}");
    assert!(
        said.contains(r#"yes to an agent "rita", read_nav"#),
        "{said}"
    );

    std::fs::write(
        &rules,
        "permit (principal, action, resource) when { 9223372036854775807 + 1 > 0 };",
    )
    .unwrap();
    let (ok, said, _) = run(&["check-policy", path, "--prove"], &[]);
    assert!(
        !ok && said.contains("fails, and so the gateway refuses"),
        "{said}"
    );
}
