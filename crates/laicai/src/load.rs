//! `laicai load`: a closed-loop load test against a running server.
//!
//! Each connection sends one request, waits for the answer, and sends the
//! next, so the figures are what that many patient agents would see. That
//! is a closed loop, and it flatters the slow end: while the server stands
//! still nobody asks, so one long pause is one slow request however many
//! would have come in it. With `--per-second` every request has a time at
//! which it is due, whether or not the last was answered, and what is
//! measured is from then.
//!
//! A percentile of a sample is not the percentile. Beside each stands the
//! interval between two of the measured latencies that has the true one in
//! it 95 times in 100, whatever the latencies are distributed like, as long
//! as the requests have nothing to do with each other. Those behind one
//! pause or in one growing queue do, and then it is too narrow. Where there were too few requests to
//! say where it ends, it says so.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use laicai_flow::Tool;

use crate::args::Args;

/// The most requests a second that can be asked for.
const FASTEST: u64 = 1_000_000;

/// What one connection saw.
struct Seen {
    /// Microseconds from request written to reply read, per request.
    micros: Vec<u64>,
    /// Replies that were not a 200.
    failed: u64,
}

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let tool = args.flag("--tool").unwrap_or("nav");
    if Tool::from_name(tool).is_none() {
        return Err(format!("no tool named `{tool}`"));
    }
    let target = args.flag("--target").ok_or("--target is required")?;
    let token = args.flag("--token").ok_or("--token is required")?;
    let connections = args.number_or("--connections", 8)?.max(1);
    let seconds = args.number_or("--seconds", 5)?.max(1);
    let per_second = args.number("--per-second")?.map(|rate: u64| rate.max(1));
    if per_second.is_some_and(|rate| rate > FASTEST) {
        return Err(format!("--per-second is no more than {FASTEST}"));
    }
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{tool}","arguments":{{}}}}}}"#
    );
    let request = format!(
        "POST /mcp HTTP/1.1\r\nhost: laicai\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    let length = Duration::from_secs(seconds);
    let started = Instant::now();
    let workers: Vec<_> = (0..connections)
        .map(|n| {
            let (target, request) = (target.to_owned(), request.clone());
            let due = per_second.map(|rate| Due {
                first: Duration::from_nanos(1_000_000_000 * n / rate),
                every: Duration::from_nanos(1_000_000_000 * connections / rate),
            });
            std::thread::spawn(move || drive(&target, request.as_bytes(), length, due))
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
    // With requests due faster than they are answered this is longer than
    // was asked for.
    let whole = started.elapsed().as_millis().max(1);
    if micros.is_empty() {
        return Err("no request was answered".into());
    }
    micros.sort_unstable();
    let mut spread = String::new();
    for (name, per_mille) in [("p50", 500), ("p90", 900), ("p99", 990), ("p99.9", 999)] {
        let _ = write!(spread, "{name} {}, ", quantile(&micros, per_mille));
    }
    let how = per_second.map_or("closed loop".to_owned(), |rate| {
        format!("{rate} due per second, measured from when each was due")
    });
    println!(
        "{connections} connections, {seconds} s, `{tool}`, {how}\n\
         {} requests, {failed} not answered with 200, {} per second\n\
         latency in µs, with 95% intervals: {spread}max {}",
        micros.len(),
        micros.len() as u128 * 1000 / whole,
        micros[micros.len() - 1],
    );
    Ok(())
}

/// When a connection's requests are due.
#[derive(Clone, Copy)]
struct Due {
    first: Duration,
    every: Duration,
}

/// A quantile of `sorted` with its interval, for people.
fn quantile(sorted: &[u64], per_mille: usize) -> String {
    let at = sorted[(sorted.len() * per_mille).div_ceil(1000).max(1) - 1];
    let (low, high) = ranks(sorted.len(), per_mille);
    let low = low.map_or("0".to_owned(), |rank| sorted[rank - 1].to_string());
    match high {
        Some(rank) => format!("{at} ({low} to {})", sorted[rank - 1]),
        None => format!("{at} ({low} or more: too few requests to say)"),
    }
}

/// The ranks, from 1, of the two of `n` sorted samples that have the
/// quantile between them with at least 95 in 100, no more than 2.5 of what
/// is left on either side. None where there is no such sample.
///
/// How many of `n` samples are below the quantile is a binomial count, and
/// this adds up its tails. The weights are whole numbers, taken from the
/// likeliest count outwards until they are nought.
fn ranks(n: usize, per_mille: usize) -> (Option<usize>, Option<usize>) {
    let (n, p) = (n as u128, per_mille as u128);
    let q = 1000 - p;
    let likeliest = ((n + 1) * p / 1000).min(n);
    let mut below = vec![1u128 << 90];
    // k to k - 1: k q / ((n - k + 1) p), and the other way round above.
    for k in (1..=likeliest).rev() {
        let weight = below[below.len() - 1] / ((n - k + 1) * p) * (k * q);
        if weight == 0 {
            break;
        }
        below.push(weight);
    }
    let lowest = likeliest + 1 - below.len() as u128;
    let mut weights: Vec<u128> = below.into_iter().rev().collect();
    for k in likeliest..n {
        let weight = weights[weights.len() - 1] / ((k + 1) * q) * ((n - k) * p);
        if weight == 0 {
            break;
        }
        weights.push(weight);
    }
    let all: u128 = weights.iter().sum();
    // Below the sample of rank r with r or more under the quantile.
    let tail = |weights: &mut dyn Iterator<Item = &u128>| {
        let mut sum = 0;
        weights
            .take_while(|weight| {
                sum += **weight;
                sum * 40 <= all
            })
            .count() as u128
    };
    let low = lowest + tail(&mut weights.iter());
    let high = lowest + weights.len() as u128 - tail(&mut weights.iter().rev());
    let rank = |rank: u128| usize::try_from(rank).ok();
    (
        rank(low).filter(|low| *low > 0),
        rank(high).filter(|_| high <= n),
    )
}

/// One connection's loop.
fn drive(
    target: &str,
    request: &[u8],
    length: Duration,
    due: Option<Due>,
) -> std::io::Result<Seen> {
    let mut stream = TcpStream::connect(target)?;
    stream.set_nodelay(true)?;
    let mut seen = Seen {
        micros: Vec::new(),
        failed: 0,
    };
    let mut reply = Vec::new();
    let mut chunk = [0; 16 << 10];
    let started = Instant::now();
    let mut next = due.map(|due| due.first);
    loop {
        let sent = match (due, &mut next) {
            (Some(due), Some(next)) => {
                let at = started + *next;
                if *next >= length {
                    break;
                }
                *next += due.every;
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                at
            }
            _ if started.elapsed() >= length => break,
            _ => Instant::now(),
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_of_a_quantile_is_the_one_of_the_tables() {
        // The interval of a median by the binomial, as the tables of the
        // sign test have it: 2 and 9 of 10, 6 and 15 of 20, 40 and 61 of
        // 100.
        assert_eq!(ranks(10, 500), (Some(2), Some(9)));
        assert_eq!(ranks(20, 500), (Some(6), Some(15)));
        assert_eq!(ranks(100, 500), (Some(40), Some(61)));
        // Five are too few for a median, and 2000 for the last thousandth.
        assert_eq!(ranks(5, 500), (None, None));
        assert_eq!(ranks(2_000, 999).1, None);
        assert!(ranks(4_000, 999).1.is_some());
        // As many below as above, however many there are.
        for n in [50, 1_001, 1_000_000] {
            let (low, high) = ranks(n, 500);
            assert_eq!(low.unwrap() + high.unwrap(), n + 1);
        }
        let (low, high) = ranks(5_000_000, 990);
        let (low, high) = (low.unwrap(), high.unwrap());
        assert!(low < 4_950_000 && high > 4_950_000 && high - low < 1_000);
    }

    #[test]
    fn the_interval_has_the_quantile_as_often_as_it_says() {
        // Numbers from 0 to 999 as they come, and their 90th percentile.
        let mut state = 7u64;
        let mut dice = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % 1000
        };
        let (low, high) = ranks(300, 900);
        let mut has = 0;
        for _ in 0..4_000 {
            let mut sample: Vec<u64> = (0..300).map(|_| dice()).collect();
            sample.sort_unstable();
            has += u32::from(sample[low.unwrap() - 1] < 900 && sample[high.unwrap() - 1] >= 899);
        }
        assert!((3_760..=3_960).contains(&has), "{has} of 4000");
    }
}
