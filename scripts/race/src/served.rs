//! laicai's book on the other side of a socket.
//!
//! TigerBeetle and PostgreSQL are servers, and SQLite and laicai's book are
//! libraries. So that nobody has to guess what the difference is worth, this
//! puts the book, with its history on disk, into a process of its own that
//! takes one request at a time, as large as the others' batches. They come
//! over a Unix socket, as PostgreSQL's do here, and both ends wait for the
//! next message as laicai's real server does.
//! It is a harness: laicai's real server also decides who may do what, and
//! signs and logs what it answers.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::LazyLock;

use laicai_wire::wait::{Wait, Watchers};

use crate::Move;
use crate::engines::Engine;

pub const OPEN: u64 = 1;
pub const POST: u64 = 2;
pub const BALANCES: u64 = 3;
pub const STATEMENT: u64 = 4;

static WATCHERS: LazyLock<Watchers> = LazyLock::new(Watchers::here);

/// One end of a connection, on which the two take turns.
pub struct Line {
    socket: UnixStream,
    /// Whether to read is to wait. Changing that takes a call to the kernel,
    /// so it stays as it was last needed.
    sleeps: bool,
    /// What messages are read into.
    bytes: Vec<u8>,
}

impl Line {
    pub fn to(place: &str) -> Line {
        Line::over(UnixStream::connect(place).expect("the server is there"))
    }

    fn over(socket: UnixStream) -> Line {
        Line {
            socket,
            sleeps: true,
            bytes: vec![0; 4096],
        }
    }

    /// Sends a request and waits for the answer to it.
    pub fn ask(&mut self, what: u64, words: &[u64]) -> Vec<u64> {
        self.send(what, words);
        let answer = self.receive(&mut Wait::soon(&WATCHERS));
        let (what, answer) = answer.expect("an answer");
        assert_eq!(what, 0, "the server did as it was asked");
        answer
    }

    fn send(&mut self, what: u64, words: &[u64]) {
        let mut bytes = Vec::with_capacity(16 + 8 * words.len());
        for word in [what, words.len() as u64].iter().chain(words) {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        if bytes.len() > self.bytes.len() {
            // It may not fit in at once.
            self.sleep(true);
        }
        self.socket.write_all(&bytes).expect("a socket");
    }

    /// What the other side says next, unless it has hung up.
    fn receive(&mut self, wait: &mut Wait) -> Option<(u64, Vec<u64>)> {
        let watch = |line: &mut Line| {
            line.sleep(false);
            line.look()
        };
        let some = wait.until(self, watch, |line| {
            line.sleep(true);
            line.look().unwrap_or(0)
        });
        // The two take turns, so there is never more than one message.
        let mut bytes = self.bytes[..some].to_vec();
        let whole = |bytes: &[u8]| {
            let count = bytes.as_chunks().0.get(1).map(|w| u64::from_le_bytes(*w));
            let count = count.map(|n| usize::try_from(n).expect("it fits in memory"));
            count.map_or(16, |n| 16 + 8 * n)
        };
        while bytes.len() < whole(&bytes) {
            self.sleep(true);
            let had = bytes.len();
            bytes.resize(whole(&bytes), 0);
            self.socket.read_exact(&mut bytes[had..]).ok()?;
        }
        let mut words = bytes.as_chunks().0.iter().map(|w| u64::from_le_bytes(*w));
        Some((words.next()?, words.skip(1).collect()))
    }

    /// Reads what there is. Nothing is read once the other side has hung up.
    fn look(&mut self) -> Option<usize> {
        match self.socket.read(&mut self.bytes) {
            Err(e) if e.kind() == ErrorKind::WouldBlock => None,
            read => Some(read.unwrap_or(0)),
        }
    }

    fn sleep(&mut self, sleeps: bool) {
        if self.sleeps != sleeps {
            self.socket.set_nonblocking(!sleeps).expect("a socket");
            self.sleeps = sleeps;
        }
    }
}

pub fn serve(place: &str, socket: &str) {
    // One that was killed leaves its socket behind.
    let _ = std::fs::remove_file(socket);
    // Whoever connects before the book is there waits for it, and no longer.
    let listener = UnixListener::bind(socket).expect("a socket");
    let mut engine = Engine::connect("pages", place);
    for client in listener.incoming() {
        let mut client = Line::over(client.expect("a client"));
        let mut wait = Wait::new(&WATCHERS);
        while let Some((what, words)) = client.receive(&mut wait) {
            let answer = match what {
                // One request is one batch, and is durable once answered.
                OPEN => {
                    engine.open_these(&words);
                    Vec::new()
                }
                POST => {
                    let batch = words.as_chunks().0.iter();
                    let batch = batch.map(|[id, debit, credit, cents]| Move {
                        id: *id,
                        debit: *debit,
                        credit: *credit,
                        cents: *cents,
                    });
                    engine.post(&batch.collect::<Vec<_>>());
                    Vec::new()
                }
                BALANCES => {
                    let small = |b: &i128| i64::try_from(*b).expect("it fits").cast_unsigned();
                    engine.balances(&words).iter().map(small).collect()
                }
                STATEMENT => {
                    let lines = engine.statement(words[0]).unwrap_or_default();
                    lines.iter().flat_map(|(id, cents)| [*id, *cents]).collect()
                }
                _ => panic!("nobody asks that"),
            };
            client.send(0, &answer);
        }
    }
}
