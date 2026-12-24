//! Every short history of a small market, against the same market told
//! as plainly as it can be: a list of waiting orders and four numbers a
//! trader. Random histories find the common mistakes; this finds the ones
//! that need four particular orders in a particular sequence.

use laicai_book::Book;
use laicai_core::{CellId, Currency, InstrumentId};
use laicai_market::{Kind, Market, Opening, Place, Refusal, Refused, Side, Stop, Trader, Venue};

const MARKET: Market = Market {
    cell: CellId(1),
    currency: Currency::EUR,
    instrument: InstrumentId(7),
};
const DAY: u32 = 20_261_224;
const TRADERS: usize = 2;
/// Enough for most orders here and not for the dearest: two at a price
/// of two costs four.
const CASH: u128 = 3;
const UNITS: u128 = 2;

#[derive(Clone, Copy, Debug)]
enum Ask {
    Place {
        trader: usize,
        side: Side,
        price: u64,
        quantity: u64,
        kind: Kind,
    },
    /// The trader's first order over again, under the key it had.
    Again { trader: usize },
    /// Cancel the order that has waited longest, whoever's it is.
    Cancel { trader: usize },
}

/// What the market said, in words both tellings share. Orders are named
/// by the count of orders accepted before them.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Done {
        /// The waiting order met, the price, the quantity.
        trades: Vec<(usize, u64, u64)>,
        resting: u64,
        dropped: u64,
        own: bool,
    },
    Cancelled(u64),
    KeyTaken(usize),
    Refused(Refused),
    NotEnough,
    NoSuchOrder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    name: usize,
    trader: usize,
    side: Side,
    price: u64,
    quantity: u64,
}

/// The market, told plainly.
#[derive(Clone, Default)]
struct Plain {
    /// In the order they came.
    waiting: Vec<Waiting>,
    /// A trader's cash, cash held, units, units held.
    holds: [[u128; 4]; TRADERS],
    /// How many orders have been accepted.
    accepted: usize,
    /// The name of each trader's first accepted order.
    first: [Option<usize>; TRADERS],
}

impl Plain {
    fn new() -> Plain {
        Plain {
            holds: [[CASH, 0, UNITS, 0]; TRADERS],
            ..Plain::default()
        }
    }

    /// The waiting order an arriving one would meet next: the best price
    /// against it, and of those the one that came first.
    fn meets(&self, side: Side, price: u64) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, w) in self.waiting.iter().enumerate() {
            let agrees = match side {
                Side::Buy => w.side == Side::Sell && w.price <= price,
                Side::Sell => w.side == Side::Buy && w.price >= price,
            };
            let better = |b: usize| match side {
                Side::Buy => w.price < self.waiting[b].price,
                Side::Sell => w.price > self.waiting[b].price,
            };
            if agrees && best.is_none_or(better) {
                best = Some(i);
            }
        }
        best
    }

    fn place(&mut self, trader: usize, side: Side, price: u64, quantity: u64, kind: Kind) -> Said {
        if quantity == 0 {
            return Said::Refused(Refused::NoQuantity);
        }
        if price == 0 {
            return Said::Refused(Refused::NoPrice);
        }
        if kind == Kind::PostOnly && self.meets(side, price).is_some() {
            return Said::Refused(Refused::WouldTrade);
        }
        // The whole order must be covered at its own price, whatever it
        // would in fact trade at.
        let (have, needs) = match side {
            Side::Buy => (
                self.holds[trader][0] - self.holds[trader][1],
                u128::from(price) * u128::from(quantity),
            ),
            Side::Sell => (
                self.holds[trader][2] - self.holds[trader][3],
                u128::from(quantity),
            ),
        };
        if needs > have {
            return Said::NotEnough;
        }
        let name = self.accepted;
        self.accepted += 1;
        self.first[trader].get_or_insert(name);

        let (mut left, mut deals, mut own) = (quantity, Vec::new(), false);
        while left > 0 {
            let Some(i) = self.meets(side, price) else {
                break;
            };
            if self.waiting[i].trader == trader {
                own = true;
                break;
            }
            let met = self.waiting[i].clone();
            let moved = left.min(met.quantity);
            let cash = u128::from(met.price) * u128::from(moved);
            let units = u128::from(moved);
            let (buyer, seller) = match side {
                Side::Buy => (trader, met.trader),
                Side::Sell => (met.trader, trader),
            };
            self.holds[buyer][0] -= cash;
            self.holds[seller][0] += cash;
            self.holds[seller][2] -= units;
            self.holds[buyer][2] += units;
            // What the waiting order held for this much is held no more.
            match met.side {
                Side::Buy => self.holds[met.trader][1] -= cash,
                Side::Sell => self.holds[met.trader][3] -= units,
            }
            deals.push((met.name, met.price, moved));
            left -= moved;
            if moved == met.quantity {
                self.waiting.remove(i);
            } else {
                self.waiting[i].quantity -= moved;
            }
        }
        let rests = if own || kind == Kind::ImmediateOrCancel {
            0
        } else {
            left
        };
        if rests > 0 {
            match side {
                Side::Buy => self.holds[trader][1] += u128::from(price) * u128::from(rests),
                Side::Sell => self.holds[trader][3] += u128::from(rests),
            }
            self.waiting.push(Waiting {
                name,
                trader,
                side,
                price,
                quantity: rests,
            });
        }
        Said::Done {
            trades: deals,
            resting: rests,
            dropped: left - rests,
            own,
        }
    }

    fn cancel(&mut self, trader: usize) -> Said {
        let Some(oldest) = self.waiting.first().cloned() else {
            return Said::NoSuchOrder;
        };
        if oldest.trader != trader {
            return Said::NoSuchOrder;
        }
        match oldest.side {
            Side::Buy => {
                self.holds[trader][1] -= u128::from(oldest.price) * u128::from(oldest.quantity);
            }
            Side::Sell => self.holds[trader][3] -= u128::from(oldest.quantity),
        }
        self.waiting.remove(0);
        Said::Cancelled(oldest.quantity)
    }
}

/// The market itself, and what its order numbers are called in the plain
/// telling.
#[derive(Clone)]
struct Real {
    venue: Venue,
    book: Book,
    /// The number of each accepted order, by name.
    numbers: Vec<u64>,
    /// The key and the whole asking of each trader's first accepted order.
    first: [Option<Place>; TRADERS],
    keys: u64,
}

fn trader(i: usize) -> Trader {
    Trader(i as u64 + 1)
}

impl Real {
    fn new() -> Real {
        let mut book = Book::new();
        let openings: Vec<Opening> = (0..TRADERS)
            .map(|i| Opening {
                trader: trader(i),
                cash: CASH,
                units: UNITS,
            })
            .collect();
        for command in MARKET.open(1, DAY, &openings) {
            assert_eq!(book.execute(&command), laicai_book::Reply::default());
        }
        Real {
            venue: Venue::new(MARKET),
            book,
            numbers: Vec::new(),
            first: [None; TRADERS],
            keys: 0,
        }
    }

    fn name(&self, number: u64) -> usize {
        self.numbers.iter().position(|n| *n == number).unwrap()
    }

    fn place(&mut self, i: usize, ask: &Place) -> Said {
        let Ok(answer) = self.venue.place(&mut self.book, 0, DAY, ask);
        match answer {
            Ok(done) => {
                self.numbers.push(done.number);
                self.first[i].get_or_insert(*ask);
                let trade = |t: &laicai_market::Trade| (self.name(t.maker), t.price, t.quantity);
                assert_ne!(done.stop, Some(Stop::TooManyFills));
                Said::Done {
                    trades: done.trades.iter().map(trade).collect(),
                    resting: done.resting,
                    dropped: done.dropped,
                    own: done.stop == Some(Stop::OwnOrder),
                }
            }
            Err(Refusal::KeyTaken { number }) => Said::KeyTaken(self.name(number)),
            Err(Refusal::Order(why)) => Said::Refused(why),
            Err(Refusal::NotEnough) => Said::NotEnough,
            Err(other) => panic!("{ask:?}: {other}"),
        }
    }

    fn step(&mut self, ask: Ask) -> Said {
        match ask {
            Ask::Place {
                trader: i,
                side,
                price,
                quantity,
                kind,
            } => {
                self.keys += 1;
                let ask = Place {
                    trader: trader(i),
                    key: self.keys,
                    side,
                    price,
                    quantity,
                    kind,
                };
                self.place(i, &ask)
            }
            Ask::Again { trader: i } => match self.first[i] {
                Some(ask) => self.place(i, &ask),
                // Nothing of theirs was accepted yet: nothing to repeat.
                None => Said::NoSuchOrder,
            },
            Ask::Cancel { trader: i } => {
                // The order that has waited longest has the lowest number.
                let sides = [Side::Buy, Side::Sell];
                let waiting = sides.iter().flat_map(|s| self.venue.orders().waiting(*s));
                let oldest = waiting.map(|o| o.number).min().unwrap_or(0);
                let Ok(answer) = self.venue.cancel(&mut self.book, 0, DAY, trader(i), oldest);
                match answer {
                    Ok(order) => Said::Cancelled(order.quantity),
                    Err(Refusal::NoSuchOrder) => Said::NoSuchOrder,
                    Err(other) => panic!("cancel {oldest}: {other}"),
                }
            }
        }
    }

    fn holds(&self, i: usize) -> [u128; 4] {
        let of = |side| {
            let a = self.book.account(MARKET.account(side, trader(i))).unwrap();
            [a.credits_posted - a.debits_posted, a.debits_pending]
        };
        let ([cash, cash_held], [units, units_held]) = (of(Side::Buy), of(Side::Sell));
        [cash, cash_held, units, units_held]
    }

    /// The waiting orders as the plain telling lists them: in the order
    /// they came.
    fn waiting(&self) -> Vec<Waiting> {
        let sides = [Side::Buy, Side::Sell];
        let mut all: Vec<Waiting> = sides
            .iter()
            .flat_map(|s| self.venue.orders().waiting(*s))
            .map(|o| Waiting {
                name: self.name(o.number),
                trader: usize::try_from(o.party - 1).unwrap(),
                side: o.side,
                price: o.price,
                quantity: o.quantity,
            })
            .collect();
        all.sort_by_key(|w| w.name);
        all
    }
}

impl Plain {
    fn step(&mut self, ask: Ask) -> Said {
        match ask {
            Ask::Place {
                trader,
                side,
                price,
                quantity,
                kind,
            } => self.place(trader, side, price, quantity, kind),
            Ask::Again { trader } => match self.first[trader] {
                Some(name) => Said::KeyTaken(name),
                None => Said::NoSuchOrder,
            },
            Ask::Cancel { trader } => self.cancel(trader),
        }
    }
}

fn alphabet() -> Vec<Ask> {
    let mut asks = Vec::new();
    for trader in 0..TRADERS {
        for side in [Side::Buy, Side::Sell] {
            for price in [1, 2] {
                for quantity in [1, 2] {
                    let kind = Kind::Limit;
                    asks.push(Ask::Place {
                        trader,
                        side,
                        price,
                        quantity,
                        kind,
                    });
                }
            }
        }
        // One that takes what it can and leaves, and one that will only
        // wait. The first trader has these as a buyer and the second as a
        // seller, at the price likeliest to matter: all four each would
        // make the walk five times as long and meet nothing new.
        let (side, eager) = [(Side::Buy, 2), (Side::Sell, 1)][trader];
        for (kind, quantity) in [(Kind::ImmediateOrCancel, 2), (Kind::PostOnly, 1)] {
            asks.push(Ask::Place {
                trader,
                side,
                price: eager,
                quantity,
                kind,
            });
        }
        asks.push(Ask::Again { trader });
        asks.push(Ask::Cancel { trader });
    }
    // An order for nothing, once: it is refused before anything is looked at.
    asks.push(Ask::Place {
        trader: 0,
        side: Side::Buy,
        price: 1,
        quantity: 0,
        kind: Kind::Limit,
    });
    asks
}

/// What a walk met on its way.
#[derive(Default)]
struct Seen {
    histories: u64,
    trades: u64,
    /// Accepted, cancelled, key taken, refused, not enough, no such order.
    answers: [u64; 6],
}

struct Walk<'a> {
    asks: &'a [Ask],
    history: Vec<Ask>,
    seen: Seen,
}

impl Walk<'_> {
    /// Asks `ask` of both tellings, holds them to each other, and goes on
    /// to every history that starts this way and is `deeper` asks longer.
    fn ask(&mut self, ask: Ask, plain: &Plain, real: &Real, deeper: usize) {
        let (mut plain, mut real) = (plain.clone(), real.clone());
        self.history.push(ask);
        let (told, said) = (plain.step(ask), real.step(ask));
        assert_eq!(said, told, "after {:?}", self.history);
        assert_eq!(real.waiting(), plain.waiting, "after {:?}", self.history);
        for (i, holds) in plain.holds.iter().enumerate() {
            assert_eq!(real.holds(i), *holds, "after {:?}", self.history);
        }
        // The book's own check of itself is left to the random histories:
        // here it would double the time and the book has its own walk.
        assert_eq!(real.venue.check(&real.book), Ok(()), "{:?}", self.history);
        let answer = match &said {
            Said::Done { trades, .. } => {
                self.seen.trades += trades.len() as u64;
                0
            }
            Said::Cancelled(_) => 1,
            Said::KeyTaken(_) => 2,
            Said::Refused(_) => 3,
            Said::NotEnough => 4,
            Said::NoSuchOrder => 5,
        };
        self.seen.answers[answer] += 1;
        self.seen.histories += 1;
        if deeper > 0 {
            for next in self.asks {
                self.ask(*next, &plain, &real, deeper - 1);
            }
        }
        self.history.pop();
    }
}

#[test]
fn every_history_of_four_asks_ends_as_the_plain_telling_says() {
    let asks = alphabet();
    let (plain, real) = (Plain::new(), Real::new());
    // One thread for each first ask. They share nothing, so the walk is
    // the same walk however they are scheduled.
    let seen: Vec<Seen> = std::thread::scope(|scope| {
        let walks: Vec<_> = asks
            .iter()
            .map(|first| {
                let (asks, plain, real) = (&asks, &plain, &real);
                scope.spawn(move || {
                    let (history, seen) = (Vec::new(), Seen::default());
                    let mut walk = Walk {
                        asks,
                        history,
                        seen,
                    };
                    walk.ask(*first, plain, real, 3);
                    walk.seen
                })
            })
            .collect();
        let done = walks.into_iter().map(std::thread::ScopedJoinHandle::join);
        done.collect::<Result<_, _>>().unwrap()
    });
    let n = asks.len() as u64;
    let histories: u64 = seen.iter().map(|s| s.histories).sum();
    assert_eq!(histories, n + n.pow(2) + n.pow(3) + n.pow(4));
    // The walk is worth something only if it went everywhere: every kind
    // of answer was given, many times over, and orders met.
    for answer in 0..6 {
        let given: u64 = seen.iter().map(|s| s.answers[answer]).sum();
        assert!(given > 10_000, "answer {answer} was given {given} times");
    }
    let trades: u64 = seen.iter().map(|s| s.trades).sum();
    assert!(trades > 30_000, "{trades}");
}
