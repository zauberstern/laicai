//! Another vendor's MCP server, run as a child process.
//!
//! It is spoken to over its stdin and stdout, the way an MCP client would
//! run it, and it is a stranger: it may say too much, or nothing.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use laicai_wire::proxy::Upstream;
use laicai_wire::rpc::LEGACY;
use serde_json::{Value, json};

/// The longest line taken from the server.
const MAX_REPLY: u64 = 8 << 20;
/// How long an answer may take.
const PATIENCE: Duration = Duration::from_secs(60);
/// Answers read ahead of the question they belong to. There should be
/// none; past this many the server waits.
const AHEAD: usize = 16;

/// The server.
pub(crate) struct Child {
    process: std::process::Child,
    to: ChildStdin,
    from: Receiver<io::Result<Value>>,
    patience: Duration,
}

impl Child {
    pub(crate) fn start(command: &[String]) -> Result<Child, String> {
        Child::start_with(command, PATIENCE)
    }

    fn start_with(command: &[String], patience: Duration) -> Result<Child, String> {
        let (program, arguments) = command
            .split_first()
            .ok_or("which server? give its command after `--`")?;
        let mut run = Command::new(program);
        // The seeds that sign the log and make the pseudonyms are in the
        // environment. They are nothing to a vendor.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("LAICAI_") {
                run.env_remove(name);
            }
        }
        let mut process = run
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let (to, from) = (process.stdin.take(), process.stdout.take());
        let from = from.ok_or("the server has no stdout")?;
        let (heard, answers) = mpsc::sync_channel(AHEAD);
        std::thread::Builder::new()
            .name("vendor".into())
            .spawn(move || listen(from, &heard))
            .map_err(|e| e.to_string())?;
        let mut child = Child {
            process,
            to: to.ok_or("the server has no stdin")?,
            from: answers,
            patience,
        };
        // Servers from before the 2026 revision expect a handshake and
        // answer nothing until they have had one. Newer ones refuse it,
        // which does no harm.
        let hello = json!({
            "jsonrpc": "2.0", "id": "laicai-hello", "method": "initialize",
            "params": {
                "protocolVersion": LEGACY, "capabilities": {},
                "clientInfo": { "name": "laicai", "version": env!("CARGO_PKG_VERSION") },
            },
        });
        child
            .ask(&hello)
            .and_then(|_| {
                child.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            })
            .map_err(|e| format!("{program}: {e}"))?;
        Ok(child)
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        serde_json::to_writer(&mut self.to, message)?;
        self.to.write_all(b"\n")?;
        self.to.flush()
    }
}

/// Passes on what the server answers until it stops or says too much.
/// Its notifications, its requests to a client and anything else it prints
/// are not answers.
fn listen(from: ChildStdout, heard: &SyncSender<io::Result<Value>>) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = from
            .by_ref()
            .take(MAX_REPLY + 1)
            .read_until(b'\n', &mut line);
        let passed = match read {
            Ok(0) => return,
            Ok(_) if line.len() as u64 > MAX_REPLY => {
                let _ = heard.send(Err(io::Error::other("it sent a line too long to take")));
                return;
            }
            Ok(_) => match serde_json::from_slice::<Value>(&line) {
                Ok(reply) if reply.get("id").is_some() && reply.get("method").is_none() => {
                    heard.send(Ok(reply))
                }
                _ => Ok(()),
            },
            Err(e) => {
                let _ = heard.send(Err(e));
                return;
            }
        };
        if passed.is_err() {
            return;
        }
    }
}

impl Upstream for Child {
    fn ask(&mut self, request: &Value) -> io::Result<Value> {
        self.send(request)?;
        let until = Instant::now() + self.patience;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.from.recv_timeout(left) {
                Ok(Ok(reply)) if reply.get("id") == request.get("id") => return Ok(reply),
                // Late, for a question nobody is waiting on any more.
                Ok(Ok(_)) => {}
                Ok(Err(e)) => return Err(e),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::other("it took too long to answer"));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("it stopped answering"));
                }
            }
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_says_nothing_is_not_waited_for_for_ever() {
        let silent = ["sleep".to_owned(), "30".to_owned()];
        let started = Instant::now();
        let failed = Child::start_with(&silent, Duration::from_millis(100));
        assert!(failed.err().unwrap().contains("too long"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
