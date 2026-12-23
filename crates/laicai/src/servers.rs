//! `serve --servers`: a line to each of the other vendors' servers.
//!
//! One thread per server keeps it running and asks it every minute what
//! it offers. Only that thread starts a server, and what a fresh one
//! offers is checked against the pins before the first call reaches it. A
//! server that fails is stopped, and is without tools until it is back.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laicai_wire::hub::{Call, Servers, Unanswered};
use laicai_wire::proxy::{self, Upstream};
use serde_json::{Value, json};

use crate::child::Child;
use crate::listen::Job;

/// How often a server is asked what it offers.
const EVERY: Duration = Duration::from_secs(60);
/// How long a server that failed is left alone.
const PAUSE: Duration = Duration::from_secs(5);
/// Calls that may wait for one server. It answers one at a time, and
/// everybody waiting holds a connection.
const WAITING: usize = 16;
/// How long the first agents wait for the servers to come up.
const FIRST: Duration = Duration::from_secs(10);

/// Reads the operator's file.
pub(crate) fn read(path: &str) -> Result<(Servers, BTreeMap<String, Vec<String>>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Servers::parse(&text).map_err(|e| format!("{path}: {e}"))
}

/// The servers, by name.
pub(crate) struct Lines {
    lines: BTreeMap<String, Arc<Line>>,
}

struct Line {
    name: String,
    command: Vec<String>,
    /// The server while it runs and its tools have been checked.
    up: Mutex<Up>,
    waiting: AtomicUsize,
    /// Held by whatever its runs have left going.
    running: Arc<()>,
    /// Wakes the thread that starts it.
    fell: Sender<()>,
}

#[derive(Default)]
struct Up {
    child: Option<Child>,
    asked: u64,
    /// What the hub answered when it was last told of the tools.
    turn: u64,
}

impl Lines {
    /// Starts them all and gives them a moment to say what they offer.
    pub(crate) fn open(
        commands: BTreeMap<String, Vec<String>>,
        jobs: &SyncSender<Job>,
    ) -> Result<Lines, String> {
        let (ready, came) = mpsc::channel();
        let mut lines = BTreeMap::new();
        for (name, command) in commands {
            let (fell, falls) = mpsc::channel();
            let line = Arc::new(Line {
                name: name.clone(),
                command,
                up: Mutex::default(),
                waiting: AtomicUsize::new(0),
                running: Arc::new(()),
                fell,
            });
            let (kept, jobs, ready) = (Arc::clone(&line), jobs.clone(), ready.clone());
            std::thread::Builder::new()
                .name(format!("keeper of {name}"))
                .spawn(move || kept.keep(&jobs, &falls, &ready))
                .map_err(|e| format!("could not start a thread for `{name}`: {e}"))?;
            lines.insert(name, line);
        }
        for _ in 0..lines.len() {
            if came.recv_timeout(FIRST).is_err() {
                break;
            }
        }
        Ok(Lines { lines })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Puts one call to its server and waits for what that says.
    pub(crate) fn ask(&self, call: &Call) -> Result<Value, Unanswered> {
        let line = self
            .lines
            .get(call.server())
            .ok_or_else(|| not_sent("there is no such server"))?;
        let ahead = line.waiting.fetch_add(1, Ordering::Relaxed);
        let said = if ahead < WAITING {
            line.ask(call)
        } else {
            Err(not_sent("too many calls are waiting for it"))
        };
        line.waiting.fetch_sub(1, Ordering::Relaxed);
        said
    }
}

fn not_sent(why: &str) -> Unanswered {
    Unanswered::NotSent(why.to_owned())
}

impl Line {
    fn lock(&self) -> MutexGuard<'_, Up> {
        self.up.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(&self, call: &Call) -> Result<Value, Unanswered> {
        let mut up = self.lock();
        if up.turn != call.turn() {
            return Err(not_sent("its tools changed meanwhile"));
        }
        up.asked += 1;
        let request = json!({
            "jsonrpc": "2.0", "id": up.asked, "method": "tools/call", "params": call.params(),
        });
        let child = up
            .child
            .as_mut()
            .ok_or_else(|| not_sent("it is not running just now"))?;
        child.ask(&request).map_err(|e| {
            // What it says next might belong to this question. It starts
            // over instead.
            up.child = None;
            let _ = self.fell.send(());
            Unanswered::Silent(e.to_string())
        })
    }

    /// Keeps the server running and its offer known, for as long as the
    /// process lives.
    fn keep(&self, jobs: &SyncSender<Job>, falls: &Receiver<()>, ready: &Sender<()>) {
        let mut said = None;
        loop {
            let trouble = self.look(jobs).err();
            let _ = ready.send(());
            if trouble != said {
                match &trouble {
                    Some(why) => eprintln!("laicai: server `{}`: {why}", self.name),
                    None => eprintln!("laicai: server `{}` is up", self.name),
                }
            }
            if trouble.is_some() {
                std::thread::sleep(PAUSE);
            } else {
                let _ = falls.recv_timeout(EVERY);
            }
            said = trouble;
        }
    }

    /// Starts the server if need be and tells the books what it offers.
    /// Nobody can call it meanwhile.
    fn look(&self, jobs: &SyncSender<Job>) -> Result<(), String> {
        let mut up = self.lock();
        let Up { child, asked, turn } = &mut *up;
        let offered = match child {
            Some(_) => Ok(()),
            None => {
                Child::start(&self.command, &self.running).map(|started| *child = Some(started))
            }
        }
        .and_then(|()| {
            let running = child.as_mut().ok_or("it is not running")?;
            proxy::offered(running, asked).map_err(|e| e.to_string())
        });
        if offered.is_err() {
            *child = None;
        }
        let (tools, trouble) = match offered {
            Ok(tools) => (tools, Ok(())),
            Err(why) => (Vec::new(), Err(why)),
        };
        let (reply, learned) = mpsc::channel();
        let job = Job::Learn {
            server: self.name.clone(),
            offered: tools,
            reply,
        };
        if jobs.send(job).is_ok() {
            *turn = learned.recv().unwrap_or_default();
        }
        trouble
    }
}
