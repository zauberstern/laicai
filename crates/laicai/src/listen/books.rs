//! The thread that has the books, and the one that has the disk.

use std::sync::{Arc, atomic::Ordering};
use std::time::{Duration, Instant};

use laicai_book::{Command, Mark};
use laicai_flow::Grant;
use laicai_wire::hub::{Hub, Step};
use laicai_wire::metrics::{self, Outcome};
use laicai_wire::reply::{Pledge, Receipts};
use laicai_wire::wait::{Wait, Watchers};
use laicai_wire::{Host, Standing, Taken};

use super::Job;
use super::keeping::{At, Keeper};
use super::room::Seen;
use crate::disk::Files;
use crate::queue::Queue;
use crate::threads::sync::mpsc::Sender;
use crate::threads::{now, since};

/// Answers that may share one sync. It bounds how long the first of them
/// waits for the last.
const BATCH: usize = if cfg!(test) { 4 } else { 256 };

/// Where several agents wait, how long the first of them may wait for the
/// others while the disk has nothing to do, unless a sync takes longer: then as
/// long as that.
const SHARE: Duration = Duration::from_millis(1);

/// What part of a sync the disk may stand idle for those it just answered, and
/// the longest it may, whatever the last sync took.
const MOMENT: u32 = 4;
const LONGEST: Duration = Duration::from_millis(5);

/// How the books see the disk while they gather answers for its next flush.
#[derive(Debug)]
struct Round {
    at: At,
    /// Since when the disk has had nothing to do and somebody has waited.
    free: Instant,
    /// How many have come since its last sync, while and after those it
    /// covered were told.
    again: usize,
    /// How much longer the disk may stand idle for the rest of them.
    patience: Duration,
}

impl Round {
    fn new(at: At, free: Instant, patience: Duration) -> Round {
        Round {
            at,
            free,
            again: 0,
            patience,
        }
    }

    /// The disk is `at` something, perhaps something else than before. If it
    /// has just come free, `patience` is asked for.
    fn look(&mut self, at: At, patience: impl FnOnce() -> Duration) {
        let was = std::mem::replace(&mut self.at, at);
        if was != At::Nothing && at == At::Nothing {
            (self.free, self.patience) = (now(), patience());
        }
    }

    /// Somebody has come.
    fn count(&mut self) {
        self.again += usize::from(self.at != At::Keeping);
    }
}

/// How much longer the disk may stand idle after a sync that `took` so long, if
/// it has done so for `idle` by now. A disk that never synced waits for nobody.
fn moment(took: Duration, idle: Option<Duration>) -> Duration {
    let most = (took / MOMENT).min(LONGEST);
    most.saturating_sub(idle.unwrap_or(most))
}

/// The host as the hub sees it between two flushes: it keeps what it is given
/// for the [`Keeper`].
struct Held<H> {
    host: H,
    archive: Vec<u8>,
    commands: Vec<Command>,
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

/// An answer worked out and not yet let go.
struct Ready {
    what: &'static str,
    outcome: Outcome,
    /// When the request had been read, and how long it then waited.
    asked: Instant,
    waited: Duration,
    send: Box<dyn FnOnce(&Receipts) + Send>,
}

impl Ready {
    fn new<T: Send + 'static>(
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

/// Answers, what has to be on the disk before they may go, and the receipts
/// that this releases.
pub(super) struct Flush {
    archive: Vec<u8>,
    commands: Vec<Command>,
    pledge: Pledge,
    ready: Vec<Ready>,
}

/// Where flushes go: a disk, and in tests something slower.
pub(super) trait Keeps: Send + 'static {
    fn keep(&mut self, archive: &[u8], commands: &[Command]) -> std::io::Result<Option<Mark>>;
}

impl Keeps for Files {
    fn keep(&mut self, archive: &[u8], commands: &[Command]) -> std::io::Result<Option<Mark>> {
        Files::keep(self, archive, commands)?;
        Ok(self.mark())
    }
}

/// Starts the thread that puts flushes on the disk and lets their answers go.
pub(super) fn keeper(
    mut files: impl Keeps,
    queue: &Arc<Queue<Job>>,
    watchers: &Arc<Watchers>,
    seen: &Arc<Seen>,
) -> std::io::Result<Keeper<Flush, Option<Mark>>> {
    let (seen, nudged) = (Arc::clone(seen), Arc::clone(queue));
    let keep = move |flush: Flush| {
        let Flush {
            archive,
            commands,
            pledge,
            ready,
        } = flush;
        let kept = pledge.redeem(|| files.keep(&archive, &commands));
        let (receipts, mark) = kept.unwrap_or_else(|e| stop(&e));
        (mark, (receipts, ready))
    };
    let tell = move |(receipts, ready): (Receipts, Vec<Ready>)| {
        // Counted first, and then let go: who has an answer finds it counted.
        let mut counts = seen.lock();
        for answer in &ready {
            let (took, waited) = (micros(answer.asked.elapsed()), micros(answer.waited));
            counts.observe(answer.what, answer.outcome, took, waited);
        }
        drop(counts);
        for answer in ready {
            (answer.send)(&receipts);
        }
    };
    Keeper::start(keep, tell, move || nudged.nudge(), Arc::clone(watchers))
}

/// The one thread that touches the books. It goes on answering while the
/// [`keeper`] has a flush on its way to the disk. What it answers from may
/// not be on the disk yet; but its answers go there after it, and nobody
/// hears them before. Should the disk fail, the process ends and nobody has.
pub(super) fn books(
    mut hub: Hub,
    host: impl Host,
    queue: &Queue<Job>,
    mut keeper: Keeper<Flush, Option<Mark>>,
    watchers: &Watchers,
    seen: &Seen,
) {
    let mut wait = Wait::new(watchers);
    // How many the last flush answers, and how long it took to.
    let mut last = (0, Duration::ZERO);
    let mut held = Held {
        host,
        archive: Vec::new(),
        commands: Vec::new(),
    };
    loop {
        let (answered, mut worked) = (last, Duration::ZERO);
        let ready = gather(queue, &mut keeper, &mut wait, answered, |job| {
            let began = Instant::now();
            let ready = work(job, &mut hub, &mut held).unwrap_or_else(|e| stop(&e));
            worked += began.elapsed();
            ready
        });
        if ready.is_empty() {
            return;
        }
        last = (ready.len(), worked);
        seen.sessions.store(hub.sessions(), Ordering::Relaxed);
        let gateway = hub.gateway();
        // The log's word on the journal goes last, once for the whole flush,
        // and one signature covers everything since the last.
        gateway.vouch();
        held.archive.extend(gateway.take_archive());
        held.commands.extend(gateway.drain_commands());
        keeper.hand_over(Flush {
            archive: std::mem::take(&mut held.archive),
            commands: std::mem::take(&mut held.commands),
            pledge: gateway.pledge(),
            ready,
        });
        // History may only know what the journal does. When it comes to
        // that, the books stand still until this flush is on the disk.
        let settled = if gateway.must_settle() {
            let mark = keeper.rest().flatten();
            mark.map_or(Ok(()), |mark| gateway.settle(mark))
        } else {
            gateway.settle_meanwhile()
        };
        settled.unwrap_or_else(|e| stop(&std::io::Error::other(e)));
    }
}

/// Does `work` for whoever is in the queue until it is time for a flush, and
/// returns what came of it: nothing if the queue is closed. While the disk is
/// busy there is no hurry, and more answers can share the next flush.
///
/// Whoever is answered often asks again at once. Those the last flush
/// `answered` are given a moment for it, if a sync takes longer than answering
/// them and all that are ready. Else a few clients on a slow disk would fall
/// into two halves that wait for each other's syncs. Once the [`moment`] is over
/// nobody is waited for: they are not coming.
fn gather<T, R, F: Send + 'static, M: Send + 'static>(
    queue: &Queue<T>,
    keeper: &mut Keeper<F, M>,
    wait: &mut Wait<'_>,
    (answered, worked): (usize, Duration),
    mut work: impl FnMut(T) -> R,
) -> Vec<R> {
    let mut ready = Vec::new();
    let Some((somebody, first)) = queue.next(wait) else {
        return ready;
    };
    let patience = |keeper: &Keeper<F, M>| moment(keeper.took(), keeper.idle());
    let mut round = Round::new(keeper.at(), now(), patience(keeper));
    round.count();
    let mut several = false;
    ready.push(work(first));
    let each = worked / u32::try_from(answered.max(1)).unwrap_or(u32::MAX);
    let few = |all: usize, took: Duration| {
        each.saturating_mul(u32::try_from(all).unwrap_or(u32::MAX)) < took
    };
    loop {
        round.look(keeper.at(), || patience(keeper));
        let busy = round.at != At::Nothing;
        if ready.len() >= BATCH {
            keeper.rest();
            return ready;
        }
        let next = if busy {
            queue.next_while(|| keeper.is_busy(), wait)
        } else if several && since(round.free) > keeper.took().max(SHARE) {
            None
        } else {
            queue.try_next().or_else(|| {
                let few = few(answered + ready.len(), keeper.took());
                let (more, from) = (round.again < answered && few, now());
                let next = more.then(|| queue.next_within(round.patience)).flatten();
                round.patience = round.patience.saturating_sub(since(from));
                next
            })
        };
        match next {
            Some((who, job)) => {
                several |= who != somebody;
                // The sync may have ended while nobody was there.
                round.look(keeper.at(), || patience(keeper));
                round.count();
                ready.push(work(job));
            }
            // The disk has just come free, and there may be more.
            None if busy => {}
            None => return ready,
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

#[cfg(test)]
mod tests {
    use laicai_core::Digest;

    use super::*;
    use crate::threads::sync::{Mutex, mpsc};
    use crate::threads::{in_many_orders, thread};

    #[test]
    fn the_disk_stands_idle_for_a_quarter_of_a_sync_and_never_for_long() {
        let ms = Duration::from_millis;
        assert_eq!(moment(ms(8), Some(ms(0))), ms(2));
        assert_eq!(moment(ms(8), Some(ms(1))), ms(1));
        assert_eq!(moment(ms(8), Some(ms(3))), ms(0));
        assert_eq!(moment(ms(8), None), ms(0));
        assert_eq!(moment(ms(2_000), Some(ms(1))), ms(4));
        assert_eq!(moment(ms(2_000), Some(ms(400))), ms(0));
    }

    #[test]
    fn who_comes_back_is_counted_from_the_end_of_the_sync() {
        in_many_orders(1, || {
            let ms = Duration::from_millis;
            let mut round = Round::new(At::Keeping, now(), ms(0));
            round.count();
            assert_eq!(round.again, 0);
            round.look(At::Telling, || unreachable!("the disk is not free"));
            round.count();
            let told = round.free;
            round.look(At::Nothing, || ms(2));
            round.count();
            assert_eq!((round.again, round.patience), (2, ms(2)));
            assert!(round.free > told);
            round.look(At::Nothing, || unreachable!("it was free before"));
            assert_eq!(round.patience, ms(2));
        });
    }

    /// Two clients who ask again once they are answered, on a disk that is
    /// slower than they are. Of all flushes, how many answer both.
    #[test]
    fn those_just_answered_are_waited_for_and_nobody_once_they_are_back() {
        let shared = Arc::new(std::sync::Mutex::new((0, 0)));
        let count = Arc::clone(&shared);
        in_many_orders(300, move || {
            let queue = Arc::new(Queue::default());
            let watchers = Arc::new(Watchers::new(1));
            let nudged = Arc::clone(&queue);
            // Some 25 milliseconds, so there is time for them to come back.
            let keep = |flush: Vec<mpsc::Sender<()>>| {
                for _ in 0..100 {
                    now();
                }
                ((), flush)
            };
            let tell = |flush: Vec<mpsc::Sender<()>>| {
                for reply in flush {
                    reply.send(()).unwrap();
                }
            };
            let free = move || nudged.nudge();
            let mut keeper = Keeper::start(keep, tell, free, Arc::clone(&watchers)).unwrap();
            let clients = [1, 2].map(|who| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || {
                    for _ in 0..6 {
                        let (reply, answer) = mpsc::channel();
                        queue.push(Digest([who; 32]), reply);
                        answer.recv().unwrap();
                    }
                })
            });
            let (jobs, count) = (Arc::clone(&queue), Arc::clone(&count));
            let books = thread::spawn(move || {
                let mut wait = Wait::new(&watchers);
                let mut answered = 0;
                loop {
                    let mut came = now();
                    let last = (answered, Duration::ZERO);
                    let ready = gather(&jobs, &mut keeper, &mut wait, last, |job| {
                        came = now();
                        job
                    });
                    answered = ready.len();
                    if answered == 0 {
                        break;
                    }
                    if answered == 2 {
                        let idle = keeper
                            .idle()
                            .map_or(Duration::ZERO, |idle| idle.min(since(came)));
                        assert!(idle < LONGEST / 10 * 7, "{idle:?} for nobody");
                    }
                    let mut count = count.lock().unwrap();
                    (count.0, count.1) = (count.0 + 1, count.1 + usize::from(answered == 2));
                    drop(count);
                    keeper.hand_over(ready);
                }
            });
            for client in clients {
                client.join().unwrap();
            }
            queue.close();
            books.join().unwrap();
        });
        let (flushes, both) = *shared.lock().unwrap();
        assert!(both * 10 > flushes * 8, "{both} of {flushes} answer both");
    }

    #[test]
    fn everything_is_kept_once_in_its_sequence_and_one_flush_at_a_time() {
        in_many_orders(3_000, || {
            let queue = Arc::new(Queue::default());
            let watchers = Arc::new(Watchers::new(1));
            let disk = Arc::new(Mutex::new(Vec::new()));
            let (nudged, kept) = (Arc::clone(&queue), Arc::clone(&disk));
            let keep = move |flush: Vec<(u8, u8, mpsc::Sender<()>)>| {
                let mut kept = kept.try_lock().expect("one flush at a time");
                thread::yield_now();
                kept.extend(flush.iter().map(|(who, n, _)| (*who, *n)));
                (kept.len(), flush)
            };
            let tell = |flush: Vec<(u8, u8, mpsc::Sender<()>)>| {
                for (_, _, reply) in flush {
                    let _ = reply.send(());
                }
            };
            let mut keeper =
                Keeper::start(keep, tell, move || nudged.nudge(), Arc::clone(&watchers)).unwrap();
            let jobs = Arc::clone(&queue);
            let books = thread::spawn(move || {
                let mut wait = Wait::new(&watchers);
                let (mut done, mut last) = (0, 0);
                loop {
                    let answered = (last, Duration::ZERO);
                    let ready = gather(&jobs, &mut keeper, &mut wait, answered, |job| job);
                    if ready.is_empty() {
                        break;
                    }
                    assert!(ready.len() <= BATCH);
                    last = ready.len();
                    done += last;
                    keeper.hand_over(ready);
                    // Now and then the books need to know how far it is.
                    if done % 3 == 0 {
                        assert_eq!(keeper.rest(), Some(done));
                        assert!(!keeper.is_busy());
                    }
                }
            });
            let askers = [1, 2].map(|who| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || {
                    // Two at once, and then one that waits for its answer.
                    let answers = [0, 1, 2].map(|n| {
                        let (reply, answer) = mpsc::channel();
                        queue.push(Digest([who; 32]), (who, n, reply));
                        if n == 1 {
                            answer.recv().unwrap();
                        }
                        answer
                    });
                    answers[2].recv().unwrap();
                })
            });
            for asker in askers {
                asker.join().unwrap();
            }
            queue.close();
            books.join().unwrap();
            let kept = disk.lock().unwrap();
            for who in [1, 2] {
                let its = kept.iter().filter(|(whose, _)| *whose == who);
                assert!(its.map(|(_, n)| *n).eq(0..3), "{kept:?}");
            }
        });
    }
}
