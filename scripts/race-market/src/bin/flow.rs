//! Turns a day of Polymarket book events into the orders that could have
//! made them.
//!
//! The feed says, for a price in one market, how much is waiting there
//! now. This keeps its own order book and sends whatever moves that book
//! to what the feed says:
//!
//! * more at a price: a new limit order for the difference. If the book
//!   here still has orders across it, those are taken first;
//! * less at the best price: somebody traded. An order from the other
//!   side takes the difference and drops what is left;
//! * less at a price behind the best: the newest orders there are
//!   cancelled, and what was cancelled too much is sent again;
//! * an order that would meet more than a thousand others goes in as two
//!   or more, since laicai's market stops an order at a thousand.
//!
//! Which reductions at the best price were trades and which were
//! cancellations the feed does not say. All of them are trades here: the
//! most matching the day can have held.
//!
//! Usage: flow IN.rows OUT.ops [max rows]

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufWriter, Read, Write};

use race_market::{Digest, Kind, Op, maker, taker};

/// The most orders one order meets.
const MOST_MET: usize = 1_000;

#[derive(Default)]
struct Book {
    bids: BTreeMap<u32, VecDeque<(u64, u64)>>,
    asks: BTreeMap<u32, VecDeque<(u64, u64)>>,
}

impl Book {
    fn side(&mut self, buy: bool) -> &mut BTreeMap<u32, VecDeque<(u64, u64)>> {
        if buy { &mut self.bids } else { &mut self.asks }
    }

    fn best(&self, buy: bool) -> Option<u32> {
        if buy {
            self.bids.keys().next_back().copied()
        } else {
            self.asks.keys().next().copied()
        }
    }

    fn at(&self, buy: bool, price: u32) -> u64 {
        let side = if buy { &self.bids } else { &self.asks };
        side.get(&price).map_or(0, |q| q.iter().map(|o| o.1).sum())
    }

    /// How much waits in the first `most` orders of a side.
    fn first(&self, buy: bool, most: usize) -> u64 {
        let sum = |q: &mut dyn Iterator<Item = &(u64, u64)>| q.take(most).map(|o| o.1).sum();
        if buy {
            sum(&mut self.bids.values().rev().flatten())
        } else {
            sum(&mut self.asks.values().flatten())
        }
    }

    /// How much an order on `buy`'s side at `price` would meet.
    fn across(&self, buy: bool, price: u32) -> u64 {
        let sum = |q: &VecDeque<(u64, u64)>| q.iter().map(|o| o.1).sum::<u64>();
        if buy {
            self.asks.range(..=price).map(|(_, q)| sum(q)).sum()
        } else {
            self.bids.range(price..).map(|(_, q)| sum(q)).sum()
        }
    }
}

struct Flow<W: Write> {
    out: W,
    next: u64,
    ops: [u64; 3],
    digest: Digest,
}

impl<W: Write> Flow<W> {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn send(&mut self, op: Op) {
        self.ops[op.kind as usize] += 1;
        op.write(&mut self.out).unwrap();
    }

    fn limit(&mut self, book: &mut Book, inst: u16, buy: bool, price: u32, quantity: u64) {
        let id = self.id();
        let trader = maker(id);
        book.side(buy)
            .entry(price)
            .or_default()
            .push_back((id, quantity));
        self.send(Op {
            kind: Kind::Limit,
            buy,
            instrument: inst,
            price,
            quantity,
            id,
            trader,
        });
    }

    /// An order that takes `quantity` from the other side at `price` or
    /// better and leaves, or several that do so together.
    fn take(&mut self, book: &mut Book, inst: u16, buy: bool, price: u32, quantity: u64) {
        let mut left = quantity;
        while left > 0 {
            let met = book.first(!buy, MOST_MET).min(left);
            self.take_one(book, inst, buy, price, met);
            left -= met;
        }
    }

    fn take_one(&mut self, book: &mut Book, inst: u16, buy: bool, price: u32, quantity: u64) {
        let id = self.id();
        let trader = taker(id);
        self.send(Op {
            kind: Kind::Take,
            buy,
            instrument: inst,
            price,
            quantity,
            id,
            trader,
        });
        let mut left = quantity;
        while left > 0 {
            let Some(best) = book.best(!buy) else { break };
            if (buy && best > price) || (!buy && best < price) {
                break;
            }
            let level = book.side(!buy).get_mut(&best).unwrap();
            while left > 0 {
                let Some(front) = level.front_mut() else {
                    break;
                };
                let traded = left.min(front.1);
                self.digest
                    .trade(inst, front.0, id, u64::from(best), traded);
                front.1 -= traded;
                left -= traded;
                if front.1 == 0 {
                    level.pop_front();
                }
            }
            if level.is_empty() {
                book.side(!buy).remove(&best);
            }
        }
        // Every take is sized to what it meets, so that an engine with no
        // order that leaves its rest behind runs the same flow.
        assert_eq!(left, 0);
    }

    fn cancel(&mut self, inst: u16, id: u64) {
        self.send(Op {
            kind: Kind::Cancel,
            buy: false,
            instrument: inst,
            price: 0,
            quantity: 0,
            id,
            trader: maker(id),
        });
    }

    /// Makes what waits on `buy`'s side at `price` be `target`.
    fn set(&mut self, book: &mut Book, inst: u16, buy: bool, price: u32, target: u64) {
        let now = book.at(buy, price);
        if target > now {
            let mut more = target - now;
            let meets = book.across(buy, price).min(more);
            if meets > 0 {
                self.take(book, inst, buy, price, meets);
                more -= meets;
            }
            if more > 0 && book.across(buy, price) == 0 {
                self.limit(book, inst, buy, price, more);
            }
        } else if target < now {
            let mut less = now - target;
            if book.best(buy) == Some(price) {
                self.take(book, inst, !buy, price, less);
                return;
            }
            let mut again = 0;
            while less > 0 {
                let level = book.side(buy).get_mut(&price).unwrap();
                let (id, quantity) = level.pop_back().unwrap();
                if level.is_empty() {
                    book.side(buy).remove(&price);
                }
                self.cancel(inst, id);
                if quantity > less {
                    again = quantity - less;
                    less = 0;
                } else {
                    less -= quantity;
                }
            }
            if again > 0 {
                self.limit(book, inst, buy, price, again);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut rows = Vec::new();
    std::fs::File::open(&args[1])
        .unwrap()
        .read_to_end(&mut rows)
        .unwrap();
    let max: usize = args.get(3).map_or(usize::MAX, |n| n.parse().unwrap());
    let out = BufWriter::new(std::fs::File::create(&args[2]).unwrap());
    let mut flow = Flow {
        out,
        next: 0,
        ops: [0; 3],
        digest: Digest::default(),
    };
    let mut books: Vec<Book> = Vec::new();
    let (mut skipped, mut flips) = (0u64, 0u64);
    for row in rows.chunks_exact(16).take(max) {
        let inst = u32::from_le_bytes(row[0..4].try_into().unwrap()) as usize;
        let price = u32::from(u16::from_le_bytes([row[4], row[5]]));
        let size = u64::from_le_bytes(row[8..16].try_into().unwrap());
        if books.len() <= inst {
            books.resize_with(inst + 1, Book::default);
        }
        let book = &mut books[inst];
        let buy = match row[6] {
            0 => true,
            1 => false,
            // Between the best prices: whichever side has it here.
            _ if book.at(true, price) > 0 => true,
            _ if book.at(false, price) > 0 => false,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let inst = inst as u16;
        // A price that has changed sides: what waited on the old side went.
        if book.at(!buy, price) > 0 {
            flips += 1;
            flow.set(book, inst, !buy, price, 0);
        }
        flow.set(book, inst, buy, price, size);
    }
    flow.out.flush().unwrap();
    let waiting: usize = books
        .iter()
        .map(|b| {
            b.bids
                .values()
                .chain(b.asks.values())
                .map(VecDeque::len)
                .sum::<usize>()
        })
        .sum();
    println!(
        "limits {} takes {} cancels {} | trades {} quantity {} digest {:016x} | \
         skipped {skipped} side changes {flips} | instruments {} waiting at the end {waiting}",
        flow.ops[0],
        flow.ops[1],
        flow.ops[2],
        flow.digest.trades,
        flow.digest.quantity,
        flow.digest.hash(),
        books.len(),
    );
}
