//! laicai's book on the other side of a socket.
//!
//! TigerBeetle and PostgreSQL are servers, and SQLite and laicai's book are
//! libraries. So that nobody has to guess what the difference is worth, this
//! puts the book, with its history on disk, into a process of its own that
//! takes one request at a time over TCP, as large as the others' batches,
//! and waits for the next one as laicai's real server does.
//! It is a harness: laicai's real server also decides who may do what, and
//! signs and logs what it answers.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use laicai_wire::wait::{Wait, Watchers};

use crate::Move;
use crate::engines::Engine;

pub const OPEN: u64 = 1;
pub const POST: u64 = 2;
pub const BALANCES: u64 = 3;
pub const STATEMENT: u64 = 4;

pub fn connect(place: &str) -> TcpStream {
    let server = TcpStream::connect(place).expect("the server is there");
    server.set_nodelay(true).expect("a socket");
    server
}

/// Sends a request and waits for the answer to it.
pub fn ask(server: &mut TcpStream, what: u64, words: &[u64]) -> Vec<u64> {
    send(server, what, words);
    let (what, answer) = receive(server).expect("an answer");
    assert_eq!(what, 0, "the server did as it was asked");
    answer
}

fn send(to: &mut TcpStream, what: u64, words: &[u64]) {
    let mut bytes = Vec::with_capacity(16 + 8 * words.len());
    for word in [what, words.len() as u64].iter().chain(words) {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    to.write_all(&bytes).expect("a socket");
}

/// What the other side says next, unless it has hung up.
fn receive(from: &mut TcpStream) -> Option<(u64, Vec<u64>)> {
    let mut head = [0; 16];
    from.read_exact(&mut head).ok()?;
    let [what, count] = [0, 1].map(|at| u64::from_le_bytes(head.as_chunks().0[at]));
    let count = usize::try_from(count).expect("it fits in memory");
    let mut bytes = vec![0; 8 * count];
    from.read_exact(&mut bytes).ok()?;
    let words = bytes.as_chunks().0.iter().map(|w| u64::from_le_bytes(*w));
    Some((what, words.collect()))
}

/// Whether there is something to read, or never will be.
fn arrived(client: &mut TcpStream) -> Option<()> {
    client.set_nonblocking(true).expect("a socket");
    let found = client.peek(&mut [0]);
    client.set_nonblocking(false).expect("a socket");
    let none = |e: std::io::Error| e.kind() == std::io::ErrorKind::WouldBlock;
    (!found.is_err_and(none)).then_some(())
}

pub fn serve(place: &str, port: &str) {
    let mut engine = Engine::connect("pages", place);
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("a port");
    let watchers = Watchers::here();
    for client in listener.incoming() {
        let mut client = client.expect("a client");
        client.set_nodelay(true).expect("a socket");
        let mut wait = Wait::new(&watchers);
        loop {
            wait.until(&mut client, arrived, |client| {
                // Fails if the client is gone, and so does what comes next.
                let _ = client.peek(&mut [0]);
            });
            let Some((what, words)) = receive(&mut client) else {
                break;
            };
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
            send(&mut client, 0, &answer);
        }
    }
}
