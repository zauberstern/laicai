//! Turns real orders and cancellations into the race's asks.
//!
//! `orders.py` and `cme.py` write one row for each order an exchange accepted
//! and one for each order that left without being filled. This sends them, in
//! their order, to a book of its own that starts empty, and writes what
//! every engine in the race can be asked to do and must then agree on:
//!
//! * an order that may only wait, and would meet nothing, is a limit
//!   order. One that would meet something is dropped, as the exchange
//!   refuses it;
//! * any other order first takes what it meets, as an order sized to
//!   exactly that, and if it is one that waits, what is left of it is a
//!   limit order;
//! * an order that would meet its own trader's order cancels that order
//!   first, which is the exchange's rule. Engines have different rules
//!   here, and this way none of them is asked;
//! * an order that would meet more than a thousand others goes in as two
//!   or more, since laicai's market stops an order at a thousand;
//! * an order leaving is a cancellation, if it is still in this book.
//!
//! The book starts empty where the exchange's did not, so the trades made
//! here are not the trades of that day. The orders and the cancellations
//! are.
//!
//! Usage: replay IN.rows OUT.ops [most asks [rows to pass over first]]
//!
//! With rows passed over, the book still starts empty: a later stretch of
//! the day is another session, and a cancellation of an order from before
//! it finds nothing.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufWriter, Read, Write};

use race_market::{Digest, Kind, Op};

/// How many waiting orders laicai's market lets one order meet.
const MOST_MET: usize = 1_000;

struct Waiting {
    id: u64,
    oid: u64,
    left: u64,
    trader: u32,
}

#[derive(Default)]
struct Book {
    bids: BTreeMap<u32, VecDeque<Waiting>>,
    asks: BTreeMap<u32, VecDeque<Waiting>>,
    /// Where each of the record's orders that waits is: side, price and
    /// its number in the race's file.
    at: HashMap<u64, (bool, u32, u64)>,
}

impl Book {
    fn side(&mut self, buy: bool) -> &mut BTreeMap<u32, VecDeque<Waiting>> {
        if buy { &mut self.bids } else { &mut self.asks }
    }

    /// The best price on `buy`'s side that an order from the other side
    /// with this limit would meet.
    fn meets(&self, buy: bool, limit: u32) -> Option<u32> {
        if buy {
            self.bids
                .keys()
                .next_back()
                .copied()
                .filter(|p| *p >= limit)
        } else {
            self.asks.keys().next().copied().filter(|p| *p <= limit)
        }
    }

    fn remove(&mut self, buy: bool, price: u32, id: u64) {
        let side = self.side(buy);
        let level = side.get_mut(&price).unwrap();
        let place = level.iter().position(|w| w.id == id).unwrap();
        level.remove(place);
        if level.is_empty() {
            side.remove(&price);
        }
    }
}

#[derive(Default)]
struct Counts {
    orders: u64,
    refused: u64,
    own: u64,
    split: u64,
    gone: u64,
    unknown: u64,
    again: u64,
    money: u128,
}

struct Replay<W: Write> {
    out: W,
    next: u64,
    ops: [u64; 3],
    digest: Digest,
    counts: Counts,
}

impl<W: Write> Replay<W> {
    fn send(
        &mut self,
        kind: Kind,
        buy: bool,
        inst: u16,
        price: u32,
        quantity: u64,
        trader: u32,
    ) -> u64 {
        self.next += 1;
        self.ops[kind as usize] += 1;
        Op {
            kind,
            buy,
            instrument: inst,
            price,
            quantity,
            id: self.next,
            trader,
        }
        .write(&mut self.out)
        .unwrap();
        self.next
    }

    fn cancel(&mut self, inst: u16, id: u64, trader: u32) {
        self.ops[Kind::Cancel as usize] += 1;
        Op {
            kind: Kind::Cancel,
            buy: false,
            instrument: inst,
            price: 0,
            quantity: 0,
            id,
            trader,
        }
        .write(&mut self.out)
        .unwrap();
    }

    fn order(&mut self, book: &mut Book, inst: u16, row: &Row) {
        let (buy, limit, trader) = (row.buy, row.price, row.user);
        if book.at.contains_key(&row.oid) {
            self.counts.again += 1;
            return;
        }
        if row.tif == 0 {
            if book.meets(!buy, limit).is_some() {
                self.counts.refused += 1;
                return;
            }
            self.rest(book, inst, row, row.size);
            return;
        }
        self.counts.orders += 1;
        let mut left = row.size;
        while left > 0 {
            // One order of at most a thousand fills: what it meets, with
            // the trader's own orders in the way taken out first.
            let (mut met, mut fills, mut worst) = (0u64, 0usize, limit);
            let mut own: Vec<(u32, u64, u64)> = Vec::new();
            let mut taken: Vec<(u32, u64, u64, u64)> = Vec::new();
            let mut price = book.meets(!buy, limit);
            'walk: while let Some(at) = price {
                let side = if buy { &book.asks } else { &book.bids };
                for waiting in &side[&at] {
                    if met == left || fills == MOST_MET {
                        break 'walk;
                    }
                    if waiting.trader == trader {
                        own.push((at, waiting.id, waiting.oid));
                        continue;
                    }
                    let traded = waiting.left.min(left - met);
                    taken.push((at, waiting.id, waiting.oid, traded));
                    met += traded;
                    fills += 1;
                    worst = at;
                }
                price = if buy && at < limit {
                    side.range(at + 1..=limit).next().map(|(p, _)| *p)
                } else if buy {
                    None
                } else {
                    side.range(limit..at).next_back().map(|(p, _)| *p)
                };
            }
            for (at, id, oid) in &own {
                book.remove(!buy, *at, *id);
                book.at.remove(oid);
                self.cancel(inst, *id, trader);
                self.counts.own += 1;
            }
            if taken.is_empty() {
                if own.is_empty() {
                    break;
                }
                continue;
            }
            let taker = self.send(Kind::Take, buy, inst, worst, met, trader);
            for (at, id, oid, traded) in taken {
                self.digest.trade(inst, id, taker, u64::from(at), traded);
                self.counts.money += u128::from(at) * u128::from(traded);
                let side = book.side(!buy);
                let level = side.get_mut(&at).unwrap();
                let front = level.front_mut().unwrap();
                assert_eq!(front.id, id);
                front.left -= traded;
                if front.left == 0 {
                    level.pop_front();
                    if level.is_empty() {
                        side.remove(&at);
                    }
                    book.at.remove(&oid);
                }
            }
            left -= met;
            if left > 0 && fills == MOST_MET {
                self.counts.split += 1;
            }
        }
        if left > 0 && row.tif == 1 {
            self.rest(book, inst, row, left);
        }
    }

    fn rest(&mut self, book: &mut Book, inst: u16, row: &Row, quantity: u64) {
        self.counts.money += u128::from(row.price) * u128::from(quantity);
        let id = self.send(Kind::Limit, row.buy, inst, row.price, quantity, row.user);
        book.side(row.buy)
            .entry(row.price)
            .or_default()
            .push_back(Waiting {
                id,
                oid: row.oid,
                left: quantity,
                trader: row.user,
            });
        book.at.insert(row.oid, (row.buy, row.price, id));
    }

    fn leave(&mut self, book: &mut Book, inst: u16, row: &Row) {
        let Some((buy, price, id)) = book.at.remove(&row.oid) else {
            self.counts.unknown += 1;
            return;
        };
        book.remove(buy, price, id);
        self.cancel(inst, id, row.user);
        self.counts.gone += 1;
    }
}

struct Row {
    leaving: bool,
    buy: bool,
    /// 0 may only wait, 1 waits with what is left, 2 takes and leaves.
    tif: u8,
    inst: u16,
    price: u32,
    size: u64,
    oid: u64,
    user: u32,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut rows = Vec::new();
    std::fs::File::open(&args[1])
        .unwrap()
        .read_to_end(&mut rows)
        .unwrap();
    let most: u64 = args.get(3).map_or(u64::MAX, |n| n.parse().unwrap());
    let skip: usize = args.get(4).map_or(0, |n| n.parse().unwrap());
    let mut replay = Replay {
        out: BufWriter::new(std::fs::File::create(&args[2]).unwrap()),
        next: 0,
        ops: [0; 3],
        digest: Digest::default(),
        counts: Counts::default(),
    };
    let mut books: Vec<Book> = Vec::new();
    let mut read = 0u64;
    for b in rows.chunks_exact(32).skip(skip) {
        // An order can become a few asks, so stop a little short.
        if replay.ops.iter().sum::<u64>() + 8 > most {
            break;
        }
        read += 1;
        let row = Row {
            leaving: b[0] == 1,
            buy: b[1] == 1,
            tif: b[2],
            inst: u16::from_le_bytes([b[3], b[28]]),
            price: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            size: u64::from_le_bytes(b[8..16].try_into().unwrap()),
            oid: u64::from_le_bytes(b[16..24].try_into().unwrap()),
            user: u32::from_le_bytes(b[24..28].try_into().unwrap()),
        };
        let at = usize::from(row.inst);
        if books.len() <= at {
            books.resize_with(at + 1, Book::default);
        }
        if row.leaving {
            replay.leave(&mut books[at], row.inst, &row);
        } else if row.size > 0 && row.price > 0 {
            replay.order(&mut books[at], row.inst, &row);
        }
    }
    replay.out.flush().unwrap();
    // What an engine with 64-bit balances must be able to add up.
    assert!(
        replay.counts.money < 400_000_000_000_000_000,
        "too much money for a 64-bit balance"
    );
    let waiting: usize = books.iter().map(|b| b.at.len()).sum();
    let c = &replay.counts;
    println!(
        "{read} rows read | limits {} takes {} cancels {} | trades {} quantity {} digest {:016x} | \
         post-only refused {} own orders cancelled {} orders split at a thousand {} | \
         left by cancellation {} cancellations of orders not here {} opened twice {} | \
         instruments {} waiting at the end {waiting}",
        replay.ops[0],
        replay.ops[1],
        replay.ops[2],
        replay.digest.trades,
        replay.digest.quantity,
        replay.digest.hash(),
        c.refused,
        c.own,
        c.split,
        c.gone,
        c.unknown,
        c.again,
        books.len(),
    );
}
