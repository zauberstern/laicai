//! The one thread that writes: takes jobs, stores what they add, and lets the answers go.

use std::sync::{atomic::Ordering, mpsc::Sender};
use std::time::{Duration, Instant};

use laicai_book::{Command, Mark};
use laicai_flow::Grant;
use laicai_wire::hub::{Hub, Step};
use laicai_wire::metrics::{self, Outcome};
use laicai_wire::reply::Receipts;
use laicai_wire::wait::{Wait, Watchers};
use laicai_wire::{Host, Standing, Taken};

use super::Job;
use super::room::Seen;
use crate::queue::Queue;

/// Answers that may share one sync. It bounds how long the first of them
/// waits for the last.
const BATCH: usize = 256;

/// Where several agents wait, how long the first of them may wait for the
/// others, unless the sync itself takes longer: then half of the time still
/// goes into answers.
const SHARE: Duration = Duration::from_millis(1);

/// The host as the hub sees it between two syncs: it keeps what it is
/// given, and nothing has reached the disk until [`Held::flush`] returns.
struct Held<H> {
    pub(super) host: H,
    pub(super) archive: Vec<u8>,
    pub(super) commands: Vec<Command>,
}

impl<H: Host> Host for Held<H> {
    fn now(&mut self) -> u64 {
        self.host.now()
    }

    fn mark(&self) -> Option<Mark> {
        self.host.mark()
    }

    fn standing(&mut self, grant: &Grant) -> Standing {
        self.host.standing(grant)
    }

    fn arrived(&mut self) -> Vec<(String, String)> {
        self.host.arrived()
    }

    fn filed(&mut self, name: &str, outcome: &Result<Taken, String>) {
        self.host.filed(name, outcome);
    }

    fn persist(&mut self, archive: &[u8], commands: &[Command]) -> std::io::Result<()> {
        self.archive.extend_from_slice(archive);
        self.commands.extend_from_slice(commands);
        Ok(())
    }
}

impl<H: Host> Held<H> {
    pub(super) fn flush(&mut self) -> std::io::Result<()> {
        self.host.persist(&self.archive, &self.commands)?;
        self.archive.clear();
        self.commands.clear();
        Ok(())
    }
}

/// An answer worked out and not yet let go.
struct Ready {
    pub(super) what: &'static str,
    pub(super) outcome: Outcome,
    /// When the request had been read, and how long it then waited.
    pub(super) asked: Instant,
    pub(super) waited: Duration,
    pub(super) send: Box<dyn FnOnce(&Receipts)>,
}

impl Ready {
    pub(super) fn new<T: 'static>(
        what: &'static str,
        outcome: Outcome,
        (asked, waited): (Instant, Duration),
        reply: Sender<T>,
        answer: T,
    ) -> Ready {
        Ready {
            what,
            outcome,
            asked,
            waited,
            send: Box::new(move |_| drop(reply.send(answer))),
        }
    }
}

/// The one thread that touches the books.
pub(super) fn books(
    mut hub: Hub,
    host: impl Host,
    queue: &Queue<Job>,
    watchers: &Watchers,
    seen: &Seen,
) {
    let mut wait = Wait::new(watchers);
    let mut held = Held {
        host,
        archive: Vec::new(),
        commands: Vec::new(),
    };
    let mut ready = Vec::new();
    let mut last_sync = Duration::ZERO;
    while let Some(first) = queue.next(&mut wait) {
        let (began, somebody) = (Instant::now(), first.0);
        let mut several = false;
        let mut next = Some(first);
        while let Some((who, job)) = next {
            ready.push(work(job, &mut hub, &mut held).unwrap_or_else(|e| stop(&e)));
            several |= who != somebody;
            let enough = ready.len() >= BATCH || several && began.elapsed() > last_sync.max(SHARE);
            next = if enough { None } else { queue.try_next() };
        }
        let answered = Instant::now();
        // The log's word on the journal goes last, once for the whole flush.
        hub.gateway().vouch();
        let gateway = hub.gateway();
        // One signature for everything since the last flush.
        let receipts = gateway.receipts(|gateway| {
            held.persist(&gateway.take_archive(), &gateway.drain_commands())?;
            held.flush()
        });
        let receipts = receipts.unwrap_or_else(|e| stop(&e));
        if let Some(mark) = held.mark() {
            gateway
                .settle(mark)
                .unwrap_or_else(|e| stop(&std::io::Error::other(e)));
        }
        last_sync = answered.elapsed();
        seen.sessions.store(hub.sessions(), Ordering::Relaxed);
        // Counted first, and then let go: who has an answer finds it counted.
        let mut counts = seen.lock();
        for Ready {
            what,
            outcome,
            asked,
            waited,
            ..
        } in &ready
        {
            counts.observe(what, *outcome, micros(asked.elapsed()), micros(*waited));
        }
        drop(counts);
        for answer in ready.drain(..) {
            (answer.send)(&receipts);
        }
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// Does one job, all but letting the answer go.
fn work(job: Job, hub: &mut Hub, held: &mut Held<impl Host>) -> std::io::Result<Ready> {
    let started = |asked: Instant| (asked, asked.elapsed());
    Ok(match job {
        Job::Learn {
            server,
            offered,
            reply,
        } => {
            let started = started(Instant::now());
            let turn = hub.learn(&server, offered, held)?;
            Ready::new("tools/learn", Outcome::Answered, started, reply, turn)
        }
        Job::Send { from, reply } => {
            let started = started(from.at);
            let step = hub.let_go(&from.who, &from.message, held)?;
            let outcome = match &step {
                Ok(Step::Done(reply)) => Outcome::of(reply.as_ref()),
                Ok(Step::Send(_)) => Outcome::Sent,
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            Ready::new(what, outcome, started, reply, step)
        }
        Job::Told {
            asked,
            said,
            at,
            reply,
        } => {
            let started = started(at);
            let answer = hub.told(*asked, said, held)?;
            let outcome = match &answer {
                Ok(reply) => Outcome::of(Some(reply)),
                Err(_) => Outcome::Denied,
            };
            Ready::new(metrics::ANOTHER_SERVER, outcome, started, reply, answer)
        }
        Job::Review {
            who,
            ask,
            at,
            reply,
        } => {
            let started = started(at);
            let answer = hub.decide(&who, ask, held)?;
            let outcome = match &answer {
                Ok(said) if said["status"] == "refused" => Outcome::Refused,
                Ok(_) => Outcome::Answered,
                Err(_) => Outcome::Denied,
            };
            Ready::new("review", outcome, started, reply, answer)
        }
        Job::Call { from, reply } => {
            let started = started(from.at);
            let answer = hub.reply(&from.who, &from.message, held);
            let outcome = match &answer {
                Ok(Some(reply)) => reply.outcome(),
                Ok(None) => Outcome::Answered,
                Err(_) => Outcome::Denied,
            };
            let what = metrics::what(&from.message);
            let send = Box::new(move |receipts: &Receipts| {
                let answer = answer.map(|said| said.map(|said| said.seal(receipts)));
                drop(reply.send(answer));
            });
            Ready {
                what,
                outcome,
                asked: from.at,
                waited: started.1,
                send,
            }
        }
    })
}

/// The record could not be kept, so no answer may leave, now or later.
fn stop(e: &std::io::Error) -> ! {
    eprintln!("laicai: storage failed, stopping: {e}");
    std::process::exit(1);
}
