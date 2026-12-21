//! `laicai load`: a closed-loop load test against a running server.
//!
//! Each connection sends one request, waits for the answer, and sends the
//! next, so the figures are what that many patient agents would see. It
//! is a closed loop on purpose and says so: an open loop, where requests
//! arrive whether or not the last was answered, measures a different and
//! harsher thing.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// What one connection saw.
struct Seen {
    /// Microseconds from request written to reply read, per request.
    micros: Vec<u64>,
    /// Replies that were not a 200.
    failed: u64,
}

pub(crate) fn run(
    target: &str,
    token: &str,
    connections: u64,
    seconds: u64,
    tool: &str,
) -> Result<(), String> {
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{tool}","arguments":{{}}}}}}"#
    );
    let request = format!(
        "POST /mcp HTTP/1.1\r\nhost: laicai\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    let length = Duration::from_secs(seconds);
    let workers: Vec<_> = (0..connections)
        .map(|_| {
            let (target, request) = (target.to_owned(), request.clone());
            std::thread::spawn(move || drive(&target, request.as_bytes(), length))
        })
        .collect();
    let mut micros = Vec::new();
    let mut failed = 0;
    for worker in workers {
        let seen = worker
            .join()
            .map_err(|_| "a connection thread panicked")?
            .map_err(|e| format!("{target}: {e}"))?;
        micros.extend(seen.micros);
        failed += seen.failed;
    }
    if micros.is_empty() {
        return Err("no request was answered".into());
    }
    micros.sort_unstable();
    let at = |per_mille: usize| micros[(micros.len() - 1) * per_mille / 1000];
    println!(
        "{connections} connections, {seconds} s, `{tool}`, closed loop\n\
         {} requests, {failed} not answered with 200, {} per second\n\
         latency in µs: p50 {}, p90 {}, p99 {}, p99.9 {}, max {}",
        micros.len(),
        micros.len() as u64 / seconds.max(1),
        at(500),
        at(900),
        at(990),
        at(999),
        micros[micros.len() - 1],
    );
    Ok(())
}

/// One connection's loop.
fn drive(target: &str, request: &[u8], length: Duration) -> std::io::Result<Seen> {
    let mut stream = TcpStream::connect(target)?;
    stream.set_nodelay(true)?;
    let mut seen = Seen {
        micros: Vec::new(),
        failed: 0,
    };
    let mut reply = Vec::new();
    let mut chunk = [0; 16 << 10];
    let started = Instant::now();
    while started.elapsed() < length {
        let sent = Instant::now();
        stream.write_all(request)?;
        reply.clear();
        let ok = loop {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                return Ok(seen);
            }
            reply.extend_from_slice(&chunk[..n]);
            if let Some(whole) = whole_response(&reply) {
                break whole;
            }
        };
        seen.micros
            .push(u64::try_from(sent.elapsed().as_micros()).unwrap_or(u64::MAX));
        seen.failed += u64::from(!ok);
    }
    Ok(seen)
}

/// Whether `bytes` hold one whole response, and if so whether it is a 200.
fn whole_response(bytes: &[u8]) -> Option<bool> {
    let head = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let text = core::str::from_utf8(&bytes[..head]).ok()?;
    let length: usize = text
        .split("\r\n")
        .find_map(|line| line.strip_prefix("content-length: "))?
        .parse()
        .ok()?;
    (bytes.len() >= head + 4 + length).then(|| text.starts_with("HTTP/1.1 200"))
}
