//! What the gateway has been doing, in numbers a monitoring system reads.
//!
//! Counters by method and outcome, and one latency histogram. The text
//! format is Prometheus's, which everything scrapes. Nothing here reads
//! a clock: the host measures and tells.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

/// Upper bounds of the latency buckets, in microseconds, with the label
/// each has in seconds. A call takes tens of microseconds; the top
/// buckets are for the day something is wrong.
const BUCKETS: [(u64, &str); 12] = [
    (25, "0.000025"),
    (50, "0.00005"),
    (100, "0.0001"),
    (250, "0.00025"),
    (500, "0.0005"),
    (1_000, "0.001"),
    (2_500, "0.0025"),
    (5_000, "0.005"),
    (10_000, "0.01"),
    (50_000, "0.05"),
    (250_000, "0.25"),
    (u64::MAX, "+Inf"),
];

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// Answered.
    Answered,
    /// Answered with a refusal: the tool said no, with a reason.
    Refused,
    /// A protocol error: unknown method, bad parameters, unparseable.
    Error,
    /// Let go to another vendor's server. Its answer is counted apart.
    Sent,
    /// Turned away before the gateway: no token, a bad one, no room.
    Denied,
}

impl Outcome {
    /// How a reply ended, read off the reply itself.
    pub fn of(reply: Option<&Value>) -> Outcome {
        match reply {
            Some(reply) if reply.get("error").is_some() => Outcome::Error,
            Some(reply) if reply["result"]["isError"] == true => Outcome::Refused,
            _ => Outcome::Answered,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Outcome::Answered => "answered",
            Outcome::Refused => "refused",
            Outcome::Error => "error",
            Outcome::Sent => "sent",
            Outcome::Denied => "denied",
        }
    }
}

/// The counters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    requests: BTreeMap<(String, Outcome), u64>,
    buckets: [u64; BUCKETS.len()],
    micros: u64,
}

impl Metrics {
    /// Counts one request. `what` is the tool for a tool call and the
    /// method for anything else; see [`what`].
    pub fn observe(&mut self, what: &str, outcome: Outcome, micros: u64) {
        *self.requests.entry((what.to_owned(), outcome)).or_default() += 1;
        let slot = BUCKETS.iter().position(|(bound, _)| micros <= *bound);
        self.buckets[slot.unwrap_or(BUCKETS.len() - 1)] += 1;
        self.micros = self.micros.saturating_add(micros);
    }

    /// Requests counted so far.
    pub fn total(&self) -> u64 {
        self.buckets.iter().sum()
    }

    /// The Prometheus text exposition, with `sessions` as a gauge.
    pub fn render(&self, sessions: usize) -> String {
        let mut out = String::from(
            "# HELP laicai_requests_total Requests by what was asked and how it ended.\n\
             # TYPE laicai_requests_total counter\n",
        );
        for ((what, outcome), count) in &self.requests {
            let _ = writeln!(
                out,
                "laicai_requests_total{{what=\"{what}\",outcome=\"{}\"}} {count}",
                outcome.label()
            );
        }
        out.push_str(
            "# HELP laicai_request_seconds Time from request read to reply ready.\n\
             # TYPE laicai_request_seconds histogram\n",
        );
        let mut running = 0;
        for ((_, label), count) in BUCKETS.iter().zip(self.buckets) {
            running += count;
            let _ = writeln!(
                out,
                "laicai_request_seconds_bucket{{le=\"{label}\"}} {running}"
            );
        }
        let _ = writeln!(
            out,
            "laicai_request_seconds_sum {}.{:06}\nlaicai_request_seconds_count {running}",
            self.micros / 1_000_000,
            self.micros % 1_000_000
        );
        let _ = writeln!(
            out,
            "# HELP laicai_sessions Agents holding a session.\n\
             # TYPE laicai_sessions gauge\nlaicai_sessions {sessions}"
        );
        out
    }
}

/// What calls to other vendors' tools are counted under. The time is the
/// gateway's own, without the vendor's.
pub const ANOTHER_SERVER: &str = "another_server";

/// The name a request is counted under: the tool for `tools/call`, the
/// method otherwise, and `other` for anything this server does not know,
/// so a client cannot mint label values.
pub fn what(message: &Value) -> &'static str {
    const METHODS: [&str; 5] = [
        "server/discover",
        "initialize",
        "ping",
        "tools/list",
        "notifications/initialized",
    ];
    let method = message.get("method").and_then(Value::as_str);
    if method == Some("tools/call") {
        if crate::hub::addressed(message) {
            return ANOTHER_SERVER;
        }
        return message["params"]["name"]
            .as_str()
            .and_then(laicai_flow::Tool::from_name)
            .map_or("other", laicai_flow::Tool::name);
    }
    METHODS
        .into_iter()
        .find(|known| method == Some(known))
        .unwrap_or("other")
}
