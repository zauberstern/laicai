//! Another vendor's MCP server, run as a child process.
//!
//! It is spoken to over its stdin and stdout, the way an MCP client would
//! run it, and it is a stranger: it may say too much, or nothing.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{ChildStdout, Command, Stdio};
use std::sync::Arc;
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

/// Threads that runs of one server may have left behind, blocked on a
/// process that would not end. Each run has three.
const LEFT_BEHIND: usize = 9;

/// The server.
pub(crate) struct Child {
    process: Option<std::process::Child>,
    /// Lines for the thread that writes them. A server that has stopped
    /// reading holds that thread up and nobody else.
    to: SyncSender<Vec<u8>>,
    from: Receiver<io::Result<Value>>,
    patience: Duration,
    running: Arc<()>,
}

impl Child {
    /// Starts `command`. Every thread that serves it holds `running`, which
    /// is how a server that cannot be got rid of is not started for ever.
    pub(crate) fn start(command: &[String], running: &Arc<()>) -> Result<Child, String> {
        Child::start_with(command, running, PATIENCE)
    }

    fn start_with(
        command: &[String],
        running: &Arc<()>,
        patience: Duration,
    ) -> Result<Child, String> {
        if Arc::strong_count(running) > LEFT_BEHIND {
            return Err("earlier runs of it have not ended; end them, and it is started".into());
        }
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
            // A group of its own, so that what it starts ends with it.
            .process_group(0)
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let (to, from) = (process.stdin.take(), process.stdout.take());
        let from = from.ok_or("the server has no stdout")?;
        let mut stdin = to.ok_or("the server has no stdin")?;
        let (to, lines) = mpsc::sync_channel::<Vec<u8>>(AHEAD);
        std::thread::Builder::new()
            .name("to vendor".into())
            .spawn({
                let held = Arc::clone(running);
                move || {
                    for line in lines {
                        if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                            break;
                        }
                    }
                    drop(held);
                }
            })
            .map_err(|e| e.to_string())?;
        let (heard, answers) = mpsc::sync_channel(AHEAD);
        std::thread::Builder::new()
            .name("vendor".into())
            .spawn({
                let held = Arc::clone(running);
                move || {
                    listen(from, &heard);
                    drop(held);
                }
            })
            .map_err(|e| e.to_string())?;
        let mut child = Child {
            process: Some(process),
            to,
            from: answers,
            patience,
            running: Arc::clone(running),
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
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        self.to
            .try_send(line)
            .map_err(|_| io::Error::other("it stopped listening"))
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
        let Some(mut process) = self.process.take() else {
            return;
        };
        // Its whole group: the program in the command is often a wrapper,
        // and the server a child of it. Killing a group takes a system call
        // the standard library lacks, or the program for it.
        let group = format!("-{}", process.id());
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
        let _ = process.kill();
        // One that runs as somebody else cannot be killed from here. It
        // ends when it finds its input closed, or does not; either way
        // nobody waits for it but this thread.
        let _ = std::thread::Builder::new()
            .name("vendor's end".into())
            .spawn({
                let held = Arc::clone(&self.running);
                move || {
                    let _ = process.wait();
                    drop(held);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_stops_reading_is_not_waited_for_either() {
        let script =
            r#"read l; echo '{"jsonrpc":"2.0","id":"laicai-hello","result":{}}'; exec sleep 30"#;
        let deaf = ["sh", "-c", script].map(str::to_owned);
        let mut child =
            Child::start_with(&deaf, &Arc::new(()), Duration::from_millis(300)).unwrap();
        let started = Instant::now();
        // More than a pipe holds.
        let long = json!({ "id": 1, "method": "tools/call", "params": "x".repeat(500_000) });
        assert!(child.ask(&long).is_err());
        drop(child);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn what_a_wrapper_started_ends_with_it() {
        let wrapped = ["sh", "-c", "sleep 30 & wait"].map(str::to_owned);
        let running = Arc::new(());
        assert!(Child::start_with(&wrapped, &running, Duration::from_millis(100)).is_err());
        let until = Instant::now() + Duration::from_secs(10);
        while Arc::strong_count(&running) > 1 {
            assert!(Instant::now() < until, "something is still running");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_server_that_cannot_be_ended_is_not_started_for_ever() {
        let running = Arc::new(());
        let stuck = vec![Arc::clone(&running); LEFT_BEHIND];
        let refused = Child::start_with(&["true".to_owned()], &running, PATIENCE);
        assert!(refused.err().unwrap().contains("have not ended"));
        drop(stuck);
    }

    #[test]
    fn a_server_that_says_nothing_is_not_waited_for_for_ever() {
        let silent = ["sleep".to_owned(), "30".to_owned()];
        let started = Instant::now();
        let failed = Child::start_with(&silent, &Arc::new(()), Duration::from_millis(100));
        assert!(failed.err().unwrap().contains("too long"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
