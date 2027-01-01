//! Runs one engine through a file of asks and says how long it took and
//! what traded.
//!
//! Usage: race ENGINE FILE.ops [--ops N] [--times] [--dir DIR] [--writers N] [--round N]

use std::sync::Barrier;
use std::time::Instant;

use laicai_book::{Book, DurableBook, FileStorage};
use laicai_core::{CellId, Currency, InstrumentId};
use laicai_market::floor;
use laicai_market::tandem::in_tandem;
use laicai_market::{
    Kind as OrderKind, Market, Numbered, Opening, Order, Orders, Place, Plan, Side, Trader, Venue,
};
use race_market::{Digest, Kind, Line, Op, Tally, Times, load};

trait Engine {
    /// Gets an instrument ready for the traders who will come to it. This
    /// is before the clock starts: the race is the orders, and an engine
    /// that keeps money is not timed while it is being given some.
    fn open(&mut self, _instrument: u16, _traders: &[u32]) {}

    fn run(&mut self, op: &Op, digest: &mut Digest);
}

fn side(buy: bool) -> Side {
    if buy { Side::Buy } else { Side::Sell }
}

/// laicai's order book alone: who meets whom. No money.
#[derive(Default)]
struct LaicaiOrders {
    books: Vec<Orders>,
    plan: Plan,
}

impl Engine for LaicaiOrders {
    fn run(&mut self, op: &Op, digest: &mut Digest) {
        let at = usize::from(op.instrument);
        if self.books.len() <= at {
            self.books.resize_with(at + 1, Orders::new);
        }
        let book = &mut self.books[at];
        let kind = match op.kind {
            Kind::Cancel => {
                book.cancel(op.id);
                return;
            }
            Kind::Limit => OrderKind::Limit,
            Kind::Take => OrderKind::ImmediateOrCancel,
        };
        let order = Order {
            number: op.id,
            party: u64::from(op.trader),
            side: side(op.buy),
            price: u64::from(op.price),
            quantity: op.quantity,
        };
        book.take_into(&order, kind, usize::MAX, &mut self.plan)
            .unwrap();
        for fill in &self.plan.fills {
            digest.trade(
                op.instrument,
                fill.maker.number,
                op.id,
                fill.maker.price,
                fill.quantity,
            );
        }
    }
}

const DAY: u32 = 20_260_309;

fn market() -> Market {
    Market {
        cell: CellId(1),
        currency: Currency::USD,
        instrument: InstrumentId(1),
    }
}

fn openings(traders: &[u32]) -> Vec<Opening> {
    // More than a day of this market can move, and far inside what the
    // books can count.
    traders
        .iter()
        .map(|t| Opening {
            trader: Trader(u64::from(*t)),
            cash: 1 << 100,
            units: 1 << 100,
        })
        .collect()
}

/// What laicai's order numbers are in the file's.
/// laicai numbers an order itself, by its book's clock. A client that
/// has its own numbers keeps both, as this does: one table a venue.
#[derive(Default)]
struct Numbers {
    /// The laicai number of each of the file's orders that waits.
    of: Numbered<u64>,
    /// And back.
    back: Numbered<u64>,
}

fn place(op: &Op) -> Place {
    Place {
        trader: Trader(u64::from(op.trader)),
        key: op.id,
        side: side(op.buy),
        price: u64::from(op.price),
        quantity: op.quantity,
        kind: match op.kind {
            Kind::Take => OrderKind::ImmediateOrCancel,
            _ => OrderKind::Limit,
        },
    }
}

/// One instrument of laicai's market: its book, its venue, its numbers.
struct Desk<B> {
    books: B,
    venue: Venue,
    numbers: Numbers,
}

impl<B: laicai_market::Books> Desk<B>
where
    B::Error: std::fmt::Debug,
{
    fn open(mut books: B, traders: &[u32]) -> Desk<B> {
        for command in market().open(1, DAY, &openings(traders)) {
            let reply = books.submit(&command).unwrap();
            assert_eq!(reply, laicai_book::Reply::default());
        }
        Desk {
            books,
            venue: Venue::new(market()),
            numbers: Numbers::default(),
        }
    }

    #[inline]
    fn run(&mut self, op: &Op, digest: &mut impl Tally) {
        run_op(&mut self.books, &mut self.venue, &mut self.numbers, op, digest);
    }
}

#[inline]
fn run_op<B: laicai_market::Books>(
    books: &mut B,
    venue: &mut Venue,
    numbers: &mut Numbers,
    op: &Op,
    digest: &mut impl Tally,
) where
    B::Error: std::fmt::Debug,
{
    if op.kind == Kind::Cancel {
        let number = numbers.of.remove(&op.id).unwrap();
        let trader = Trader(u64::from(op.trader));
        venue
            .cancel(books, 0, DAY, trader, number)
            .unwrap()
            .unwrap();
        numbers.back.remove(&number);
        return;
    }
    let done = venue.place(books, 0, DAY, &place(op)).unwrap().unwrap();
    assert!(done.stop.is_none(), "{op:?} {done:?}");
    for t in &done.trades {
        let maker = numbers.back[&t.maker];
        digest.trade(op.instrument, maker, op.id, t.price, t.quantity);
    }
    for t in &done.trades {
        // A maker that is used up is forgotten.
        if venue.orders().get(t.maker).is_none() {
            if let Some(id) = numbers.back.remove(&t.maker) {
                numbers.of.remove(&id);
            }
        }
    }
    if done.resting > 0 {
        numbers.of.insert(op.id, done.number);
        numbers.back.insert(done.number, op.id);
    }
}

macro_rules! venue_engine {
    ($name:ident, $books:ty, $open:expr) => {
        struct $name {
            venues: Vec<Option<Desk<$books>>>,
            dir: String,
        }

        impl Engine for $name {
            fn open(&mut self, instrument: u16, traders: &[u32]) {
                let at = usize::from(instrument);
                if self.venues.len() <= at {
                    self.venues.resize_with(at + 1, || None);
                }
                self.venues[at] = Some(Desk::open($open(&self.dir, at), traders));
            }

            fn run(&mut self, op: &Op, digest: &mut Digest) {
                let at = usize::from(op.instrument);
                self.venues[at].as_mut().unwrap().run(op, digest);
            }
        }
    };
}

venue_engine!(LaicaiVenue, Book, |_: &String, _| Book::new());
venue_engine!(
    LaicaiDurable,
    DurableBook<FileStorage>,
    |dir: &String, at: usize| {
        let path = std::path::PathBuf::from(dir).join(format!("venue-{at}.journal"));
        let _ = std::fs::remove_file(&path);
        DurableBook::open(FileStorage::open(&path).unwrap())
            .unwrap()
            .0
    }
);

/// lobster 0.7: a BTreeMap of prices over an arena of orders.
#[derive(Default)]
struct Lobster {
    books: Vec<lobster::OrderBook>,
}

impl Engine for Lobster {
    fn run(&mut self, op: &Op, digest: &mut Digest) {
        use lobster::{OrderEvent, OrderType, Side as S};
        let at = usize::from(op.instrument);
        if self.books.len() <= at {
            self.books.resize_with(at + 1, lobster::OrderBook::default);
        }
        let id = u128::from(op.id);
        let event = match op.kind {
            Kind::Cancel => OrderType::Cancel { id },
            _ => OrderType::Limit {
                id,
                side: if op.buy { S::Bid } else { S::Ask },
                qty: op.quantity,
                price: u64::from(op.price),
            },
        };
        match self.books[at].execute(event) {
            OrderEvent::Filled { fills, .. } | OrderEvent::PartiallyFilled { fills, .. } => {
                for f in &fills {
                    digest.trade(op.instrument, f.order_2 as u64, op.id, f.price, f.qty);
                }
            }
            _ => {}
        }
    }
}

/// orderbook-rs 0.16: concurrent maps of price levels.
#[derive(Default)]
struct OrderbookRs {
    books: Vec<orderbook_rs::OrderBook<()>>,
}

impl Engine for OrderbookRs {
    fn run(&mut self, op: &Op, digest: &mut Digest) {
        use orderbook_rs::prelude::{Id, Side as S, TimeInForce};
        let at = usize::from(op.instrument);
        while self.books.len() <= at {
            self.books.push(orderbook_rs::OrderBook::new("UP"));
        }
        let book = &self.books[at];
        let id = Id::sequential(op.id);
        if op.kind == Kind::Cancel {
            book.cancel_order(id).unwrap();
            return;
        }
        let side = if op.buy { S::Buy } else { S::Sell };
        let (_, result) = book
            .add_limit_order_with_result(
                id,
                u128::from(op.price),
                op.quantity,
                side,
                TimeInForce::Gtc,
                None,
            )
            .unwrap();
        if let Some(result) = result {
            for t in result.match_result.trades().as_vec() {
                let maker = t.maker_order_id().as_u64().unwrap();
                digest.trade(
                    op.instrument,
                    maker,
                    op.id,
                    t.price().as_u128() as u64,
                    t.quantity().as_u64(),
                );
            }
        }
    }
}

/// matchcore 0.4: price levels in maps over slabs, one thread. It numbers a
/// book's commands itself, one after the other, and an order after the
/// command that brought it, so the file's numbers are kept beside it in
/// plain arrays.
#[derive(Default)]
struct Matchcore {
    /// Each book, and the file's number for each of its commands.
    books: Vec<(matchcore::OrderBook, Vec<u64>)>,
    /// The book's number for each of the file's orders.
    of: Vec<u64>,
}

impl Engine for Matchcore {
    fn run(&mut self, op: &Op, digest: &mut Digest) {
        use matchcore::{
            CancelCmd, Command, CommandKind, CommandMeta, CommandOutcome, CommandReport,
            LimitOrder, NewOrder, OrderFlags, OrderId, OrderKind as K, Price, Quantity,
            QuantityPolicy, SequenceNumber, Side as S, SubmitCmd, TimeInForce, Timestamp,
        };
        let at = usize::from(op.instrument);
        while self.books.len() <= at {
            self.books.push((matchcore::OrderBook::new("UP"), Vec::new()));
        }
        let (book, ids) = &mut self.books[at];
        let number = ids.len() as u64;
        ids.push(op.id);
        let id = usize::try_from(op.id).unwrap();
        let kind = if op.kind == Kind::Cancel {
            CommandKind::Cancel(CancelCmd {
                order_id: OrderId(self.of[id]),
                order_kind: K::Limit,
            })
        } else {
            if self.of.len() <= id {
                self.of.resize(id + 1, 0);
            }
            self.of[id] = number;
            let side = if op.buy { S::Buy } else { S::Sell };
            let stays = if op.kind == Kind::Take {
                TimeInForce::Ioc
            } else {
                TimeInForce::Gtc
            };
            CommandKind::Submit(SubmitCmd {
                order: NewOrder::Limit(LimitOrder::new(
                    Price(u64::from(op.price)),
                    QuantityPolicy::Standard {
                        quantity: Quantity(op.quantity),
                    },
                    OrderFlags::new(side, false, stays),
                )),
            })
        };
        let outcome = book.execute(&Command {
            meta: CommandMeta {
                sequence_number: SequenceNumber(number),
                timestamp: Timestamp(0),
            },
            kind,
        });
        match outcome {
            CommandOutcome::Applied(CommandReport::Submit(done)) => {
                if let Some(met) = done.target_order().match_result() {
                    for t in met.trades() {
                        digest.trade(
                            op.instrument,
                            ids[t.maker_order_id().0 as usize],
                            op.id,
                            t.price().0,
                            t.quantity().0,
                        );
                    }
                }
            }
            CommandOutcome::Applied(_) => {}
            CommandOutcome::Rejected(why) => panic!("{op:?} {why:?}"),
        }
    }
}

fn engine(name: &str, dir: &str) -> Box<dyn Engine> {
    match name {
        "laicai-orders" => Box::new(LaicaiOrders::default()),
        "laicai-venue" => Box::new(LaicaiVenue {
            venues: Vec::new(),
            dir: dir.into(),
        }),
        "laicai-durable" => Box::new(LaicaiDurable {
            venues: Vec::new(),
            dir: dir.into(),
        }),
        "lobster" => Box::new(Lobster::default()),
        "orderbook-rs" => Box::new(OrderbookRs::default()),
        "matchcore" => Box::new(Matchcore::default()),
        other => panic!("no engine called {other}"),
    }
}

/// Who comes to each instrument, lowest number first.
fn roster(ops: &[Op]) -> Vec<Vec<u32>> {
    let mut pairs: Vec<(u16, u32)> = ops.iter().map(|op| (op.instrument, op.trader)).collect();
    pairs.sort_unstable();
    pairs.dedup();
    let mut roster = vec![Vec::new(); pairs.last().map_or(0, |p| usize::from(p.0) + 1)];
    for (instrument, trader) in pairs {
        roster[usize::from(instrument)].push(trader);
    }
    roster
}

/// Opens the instruments that are `mine`, waits at `gate` for everyone
/// else to be as ready, runs their orders, waits there again for everyone
/// to be done, and returns what traded.
fn run(
    name: &str,
    dir: &str,
    ops: &[Op],
    roster: &[Vec<u32>],
    mine: impl Fn(u16) -> bool,
    gate: &Barrier,
    times: Option<&mut Times>,
) -> Digest {
    let mut engine = engine(name, dir);
    for (instrument, traders) in roster.iter().enumerate() {
        let instrument = instrument as u16;
        if mine(instrument) && !traders.is_empty() {
            engine.open(instrument, traders);
        }
    }
    gate.wait();
    let mut digest = Digest::default();
    match times {
        Some(times) => {
            for op in ops.iter().filter(|op| mine(op.instrument)) {
                let before = Instant::now();
                engine.run(op, &mut digest);
                times.add(before.elapsed().as_nanos() as u64);
            }
        }
        None => {
            for op in ops.iter().filter(|op| mine(op.instrument)) {
                engine.run(op, &mut digest);
            }
        }
    }
    // The clock stops here. Giving gigabytes of books back to the machine
    // is no part of the day, and no other engine is timed doing it.
    gate.wait();
    digest
}

/// laicai's market with a desk for each instrument and no thread tied to
/// one: the orders are taken a round at a time (`laicai_market::floor`).
/// The clock takes in the sorting of them.
fn on_a_floor(ops: &[Op], roster: &[Vec<u32>], writers: usize, size: usize) -> (Digest, u64) {
    let mut desks: Vec<_> = roster
        .iter()
        .map(|traders| (Desk::open(Book::new(), traders), Line::default()))
        .collect();
    let started = Instant::now();
    for ops in ops.chunks(size) {
        let desk_of = |op: &Op| usize::from(op.instrument);
        floor::piles(&mut desks, ops, writers, desk_of, |(desk, line), pile| {
            if !pile.second {
                return pile.iter().map(|op| desk.run(op, line)).collect();
            }
            // One thread matches and the other books.
            let Desk {
                books,
                venue,
                numbers,
            } = desk;
            let coming = pile.iter().filter(|op| op.kind != Kind::Cancel);
            let coming = coming.map(|op| (Trader(u64::from(op.trader)), op.id));
            in_tandem(books, &market(), coming, |books| {
                pile.iter()
                    .map(|op| run_op(books, venue, numbers, op, line))
                    .collect()
            })
        });
    }
    let nanos = started.elapsed().as_nanos() as u64;
    let mut digest = Digest::default();
    for (at, (_, line)) in desks.iter().enumerate() {
        digest.put(at, line);
    }
    (digest, nanos)
}

/// Gives each of `writers` threads the instruments that fall to it by
/// number.
fn with_shares(
    name: &str,
    dir: &str,
    ops: &[Op],
    roster: &[Vec<u32>],
    writers: u16,
    mut times: Option<&mut Times>,
) -> (Digest, u64) {
    // The clock starts when every writer has its instruments open, and
    // stops when every one has run its orders.
    let gate = Barrier::new(usize::from(writers) + 1);
    let mut all = Digest::default();
    let mut nanos = 0;
    std::thread::scope(|scope| {
        let (name, dir, ops, roster, gate) = (name, dir, ops, roster, &gate);
        let workers: Vec<_> = (0..writers)
            .map(|w| {
                let times = if w == 0 { times.take() } else { None };
                scope.spawn(move || run(name, dir, ops, roster, |i| i % writers == w, gate, times))
            })
            .collect();
        gate.wait();
        let started = Instant::now();
        gate.wait();
        nanos = started.elapsed().as_nanos() as u64;
        for worker in workers {
            all.absorb(&worker.join().unwrap());
        }
    });
    (all, nanos)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let most = flag("--ops").map_or(usize::MAX, |n| n.parse().unwrap());
    let ops = load(&args[2], most).unwrap();
    let roster = roster(&ops);
    let dir = flag("--dir").cloned().unwrap_or_else(|| "/tmp".into());
    // Instruments share nothing, so each can have a writer of its own.
    // With --writers N, N threads each take the instruments that fall to
    // them and read past the rest.
    let writers: u16 = flag("--writers").map_or(1, |n| n.parse().unwrap());
    let timed = args.iter().any(|a| a == "--times");
    let mut times = Times::default();
    let (digest, nanos) = if args[1] == "laicai-floor" {
        let size = flag("--round").map_or(floor::ROUND, |n| n.parse().unwrap());
        on_a_floor(&ops, &roster, usize::from(writers), size)
    } else {
        with_shares(
            &args[1],
            &dir,
            &ops,
            &roster,
            writers,
            timed.then_some(&mut times),
        )
    };
    let name = if writers == 1 {
        args[1].clone()
    } else {
        format!("{}x{writers}", args[1])
    };
    println!(
        "{{\"engine\":\"{name}\",\"ops\":{},\"nanos\":{nanos},\"trades\":{},\"quantity\":{},\"digest\":\"{:016x}\",\
         \"p50\":{},\"p99\":{},\"p999\":{},\"p9999\":{},\"max\":{}}}",
        ops.len(),
        digest.trades,
        digest.quantity,
        digest.hash(),
        times.at(500, 1000),
        times.at(990, 1000),
        times.at(999, 1000),
        times.at(9999, 10000),
        times.max,
    );
}
