//! Who may be connected, and who is shown out when it is full.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use laicai_core::Digest;
use laicai_wire::metrics::Metrics;

use super::BREATH;
use crate::threads::sync::{Mutex, MutexGuard, PoisonError, atomic::AtomicUsize};
use crate::threads::thread::{self, Thread};

/// The counters. Whoever wants to read them does not go through the books
/// for it: it needs no token.
#[derive(Default)]
pub(super) struct Seen {
    pub(super) metrics: Mutex<Metrics>,
    pub(super) sessions: AtomicUsize,
}

impl Seen {
    pub(super) fn lock(&self) -> MutexGuard<'_, Metrics> {
        self.metrics.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Who is connected, and who among them is keeping the server waiting.
#[derive(Default)]
pub(super) struct Room {
    pub(super) seats: Mutex<Seats>,
}

#[derive(Default)]
pub(super) struct Seats {
    pub(super) taken: BTreeMap<u64, Seat>,
    pub(super) next: u64,
    /// Whether the server is stopping, and takes nobody any more.
    pub(super) closing: bool,
}

pub(super) struct Seat {
    pub(super) stream: Arc<TcpStream>,
    /// Whose capability it last sent that was honoured, if any was.
    pub(super) holder: Option<Digest>,
    /// Whether a request of its is being answered. Otherwise it is the
    /// client's turn, to take the answer or to send its next request.
    pub(super) at_work: bool,
    /// Since when that has been so.
    pub(super) since: Instant,
    /// The thread that waits outside with its request, to be told when the
    /// seat is gone.
    pub(super) outside: Option<Thread>,
}

impl Room {
    pub(super) fn lock(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Seats a connection and returns its number. In a full room somebody
    /// is shown out for it; `None` if everybody there is an agent at work, or
    /// the server is stopping.
    pub(super) fn seat(&self, stream: &Arc<TcpStream>, most: usize) -> Option<u64> {
        let mut seats = self.lock();
        if seats.closing || seats.taken.len() >= most && !seats.show_out() {
            return None;
        }
        let number = seats.next;
        seats.next += 1;
        seats.taken.insert(
            number,
            Seat {
                stream: Arc::clone(stream),
                holder: None,
                at_work: false,
                since: Instant::now(),
                outside: None,
            },
        );
        Some(number)
    }

    /// Shows somebody out, if anybody can be.
    pub(super) fn show_out(&self) -> bool {
        self.lock().show_out()
    }

    /// Notes that a request is being answered, or no longer is: from then on
    /// the client is to take the answer and ask again. Returns whether the
    /// seat is still this connection's.
    pub(super) fn at_work(&self, number: u64, at_work: bool) -> bool {
        let mut seats = self.lock();
        let Some(seat) = seats.taken.get_mut(&number) else {
            return false;
        };
        (seat.at_work, seat.since) = (at_work, Instant::now());
        seat.outside = None;
        true
    }

    /// Notes that this thread waits with a request nobody is at work on yet.
    /// It is unparked if the seat is taken away. Returns whether it is still
    /// this connection's.
    pub(super) fn outside(&self, number: u64) -> bool {
        let here = self.at_work(number, false);
        if let Some(seat) = self.lock().taken.get_mut(&number) {
            seat.outside = Some(thread::current());
        }
        here
    }

    /// Whether the seat is still this connection's.
    pub(super) fn has(&self, number: u64) -> bool {
        self.lock().taken.contains_key(&number)
    }

    /// Notes whose capability the client has shown.
    pub(super) fn proved(&self, number: u64, holder: Digest) {
        if let Some(seat) = self.lock().taken.get_mut(&number) {
            seat.holder = Some(holder);
        }
    }

    /// Whether this is the last request a connection may make.
    pub(super) fn closing(&self) -> bool {
        self.lock().closing
    }

    /// Takes nobody any more and waits for everybody to go. What a client
    /// has sent by now is answered, and nothing it sends later. Returns how
    /// many were still there when the time was up.
    pub(super) fn empty(&self, within: Duration) -> usize {
        let mut seats = self.lock();
        seats.closing = true;
        for seat in seats.taken.values() {
            // Its thread reads what has arrived, and then an end.
            let _ = seat.stream.shutdown(Shutdown::Read);
        }
        drop(seats);
        let until = Instant::now() + within;
        loop {
            let left = self.lock().taken.len();
            if left == 0 || Instant::now() >= until {
                return left;
            }
            thread::sleep(BREATH);
        }
    }

    pub(super) fn leave(&self, number: u64) {
        self.lock().taken.remove(&number);
    }
}

impl Seats {
    /// Shows out one of the crowd with the most seats. Those without a proven
    /// capability are one crowd, and the first to go between equals. Of a
    /// crowd, whoever has kept the server waiting longest goes; an agent's
    /// call that is being answered is let finish, a stranger's is not.
    pub(super) fn show_out(&mut self) -> bool {
        let mut seats_of = BTreeMap::new();
        for seat in self.taken.values() {
            *seats_of.entry(seat.holder).or_insert(0_usize) += 1;
        }
        let next = self
            .taken
            .iter()
            .filter(|(_, seat)| seat.holder.is_none() || !seat.at_work)
            .map(|(number, seat)| {
                let crowd = Reverse(seats_of.get(&seat.holder));
                let known = seat.holder.is_some();
                (crowd, known, seat.at_work, seat.since, *number)
            })
            .min();
        let Some(out) = next.and_then(|(.., number)| self.taken.remove(&number)) else {
            return false;
        };
        // Its thread wakes to a closed connection and ends.
        let _ = out.stream.shutdown(Shutdown::Both);
        if let Some(outside) = out.outside {
            outside.unpark();
        }
        true
    }
}
