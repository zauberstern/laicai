//! One instrument on two threads is the market it is on one.

use laicai_book::{Account, Book, Command, Reply, Transfer, TransferError, code};
use laicai_core::{CellId, Currency, InstrumentId, TransferId};
use laicai_market::tandem::in_tandem;
use laicai_market::{
    Accepted, Books, Kind, Market, Opening, Order, Place, Refusal, Side, Trader, Venue,
};
use proptest::prelude::*;

const DAY: u32 = 20_260_105;

const MARKET: Market = Market {
    cell: CellId(1),
    currency: Currency::EUR,
    instrument: InstrumentId(7),
};

#[derive(Clone, Copy, Debug)]
enum Ask {
    Place(Place),
    /// The order that many places back, if it was one and waits.
    Cancel(usize),
}

#[derive(Debug, PartialEq)]
enum Said {
    Placed(Result<Accepted, Refusal>),
    Cancelled(Result<Order, Refusal>),
}

fn open(cash: u128, units: u128) -> (Book, Venue) {
    let trader = |t| Opening {
        trader: Trader(t),
        cash,
        units,
    };
    let mut book = Book::new();
    for command in MARKET.open(1, DAY, &(1..=6).map(trader).collect::<Vec<_>>()) {
        assert_eq!(book.execute(&command), Reply::default());
    }
    (book, Venue::new(MARKET))
}

fn work<B: Books>(books: &mut B, venue: &mut Venue, asks: &[Ask]) -> Vec<Said>
where
    B::Error: std::fmt::Debug,
{
    let mut numbers = Vec::new();
    let mut said = Vec::new();
    for ask in asks {
        let mut number = (0, Trader(1));
        said.push(match ask {
            Ask::Place(place) => {
                let answer = venue.place(books, 0, DAY, place).unwrap();
                if let Ok(accepted) = &answer {
                    number = (accepted.number, place.trader);
                }
                Said::Placed(answer)
            }
            Ask::Cancel(back) => {
                let at = numbers.len().checked_sub(back + 1);
                let (number, trader) = at.map_or(number, |at| numbers[at]);
                Said::Cancelled(venue.cancel(books, 0, DAY, trader, number).unwrap())
            }
        });
        numbers.push(number);
    }
    said
}

fn coming(asks: &[Ask]) -> impl Iterator<Item = (Trader, u64)> {
    asks.iter().filter_map(|ask| match ask {
        Ask::Place(place) => Some((place.trader, place.key)),
        Ask::Cancel(_) => None,
    })
}

/// Mostly keys that rise, some that came before, and a trader nobody knows.
fn asks() -> impl Strategy<Value = Vec<Ask>> {
    let kind = prop::sample::select(vec![
        Kind::Limit,
        Kind::Limit,
        Kind::Limit,
        Kind::ImmediateOrCancel,
        Kind::PostOnly,
    ]);
    let rare = |one: u32| (0..one).prop_map(|n| n == 0);
    let place = (
        1..=7_u64,
        any::<bool>(),
        95..105_u64,
        0..60_u64,
        kind,
        rare(400),
        rare(50),
    );
    let ask = prop_oneof![
        3 => place.prop_map(Err),
        1 => (0..12_usize).prop_map(Ok),
    ];
    prop::collection::vec(ask, 1..6000).prop_map(|asks| {
        (0..)
            .zip(asks)
            .map(|(n, ask)| match ask {
                Ok(back) => Ask::Cancel(back),
                Err((trader, buys, price, quantity, kind, again, large)) => Ask::Place(Place {
                    trader: Trader(if trader == 7 && n % 90 > 0 { 6 } else { trader }),
                    key: if again { n / 2 } else { n + 1 },
                    side: if buys { Side::Buy } else { Side::Sell },
                    price,
                    quantity: if large { quantity * 1000 } else { quantity },
                    kind,
                }),
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn two_threads_leave_the_market_that_one_does(
        asks in asks(),
        // From always short to never.
        wealth in prop::sample::select(vec![500_u128, 20_000, 2_000_000, 1 << 100, 1 << 124]),
        rounds in 1..4_usize,
    ) {
        let (mut book, mut venue) = open(wealth, wealth / 100);
        let (mut plain, mut alone) = open(wealth, wealth / 100);
        for asks in asks.chunks(asks.len().div_ceil(rounds)) {
            let said = in_tandem(&mut book, &MARKET, coming(asks), |books| {
                work(books, &mut venue, asks)
            });
            prop_assert_eq!(said, work(&mut plain, &mut alone, asks));
        }
        prop_assert_eq!(book.digest(), plain.digest());
        prop_assert_eq!(&venue, &alone);
        prop_assert_eq!(venue.check(&book), Ok(()));
    }
}

/// A book that says on which thread it was written.
struct Seen {
    book: Book,
    elsewhere: usize,
    here: std::thread::ThreadId,
}

impl Books for Seen {
    type Error = std::convert::Infallible;

    fn book(&mut self) -> &Book {
        &self.book
    }

    fn submit(&mut self, command: &Command) -> Result<Reply, Self::Error> {
        self.elsewhere += usize::from(std::thread::current().id() != self.here);
        Ok(self.book.execute(command))
    }
}

/// Orders that wait, of traders who have plenty.
fn quiet(count: u64) -> Vec<Ask> {
    let place = |n| Place {
        trader: Trader(1 + n % 6),
        key: n,
        side: Side::Buy,
        price: 90 + n % 7,
        quantity: 1 + n % 5,
        kind: Kind::Limit,
    };
    (1..=count).map(|n| Ask::Place(place(n))).collect()
}

fn seen(cash: u128) -> (Seen, Venue) {
    let (book, venue) = open(cash, 1_000);
    let here = std::thread::current().id();
    (
        Seen {
            book,
            elsewhere: 0,
            here,
        },
        venue,
    )
}

#[test]
fn orders_that_are_covered_are_all_booked_on_the_other_thread() {
    let (mut books, mut venue) = seen(1 << 90);
    let asks = quiet(5_000);
    in_tandem(&mut books, &MARKET, coming(&asks), |books| {
        work(books, &mut venue, &asks)
    });
    assert_eq!(books.elsewhere, 5_000);
}

#[test]
fn an_order_that_may_not_be_covered_is_judged_before_the_next() {
    let (mut books, mut venue) = seen(100_000);
    let asks = quiet(5_000);
    let said = in_tandem(&mut books, &MARKET, coming(&asks), |books| {
        work(books, &mut venue, &asks)
    });
    let refused = Said::Placed(Err(Refusal::NotEnough));
    assert!(said.contains(&refused), "six times 100,000 is not enough");
    assert!((1..5_000).contains(&books.elsewhere), "{}", books.elsewhere);
    assert_eq!(venue.check(&books.book), Ok(()));
}

/// The same on two threads as on one, a round at a time.
fn both(mut two: (Book, Venue), mut one: (Book, Venue), rounds: &[Vec<Ask>]) -> Vec<Said> {
    let mut all = Vec::new();
    for asks in rounds {
        let said = in_tandem(&mut two.0, &MARKET, coming(asks), |books| {
            work(books, &mut two.1, asks)
        });
        assert_eq!(said, work(&mut one.0, &mut one.1, asks));
        all.extend(said);
    }
    assert_eq!(two.0.digest(), one.0.digest());
    all
}

#[test]
fn a_key_used_in_an_earlier_round_is_taken() {
    let rounds = [quiet(100), quiet(150)];
    let said = both(open(1 << 90, 1_000), open(1 << 90, 1_000), &rounds);
    let taken = |said: &&Said| matches!(said, Said::Placed(Err(Refusal::KeyTaken { .. })));
    assert_eq!(said.iter().filter(taken).count(), 100);
}

#[test]
fn totals_that_grow_too_large_are_refused_as_they_are_on_one_thread() {
    // Two traders sell each other the same units for the same money, until
    // what has gone through their accounts cannot be counted.
    let rich = || open(1 << 124, 1 << 62);
    let asks = (0..80_u64).map(|n| {
        let buys = n % 2 == 1;
        Ask::Place(Place {
            trader: Trader(1 + (n / 2 + n) % 2),
            key: n + 1,
            side: if buys { Side::Buy } else { Side::Sell },
            price: 1 << 62,
            quantity: 1 << 61,
            kind: Kind::Limit,
        })
    });
    // In short rounds, so that the totals are large before the books leave.
    let asks: Vec<Ask> = asks.collect();
    let rounds: Vec<_> = asks.chunks(2).map(<[Ask]>::to_vec).collect();
    let said = both(rich(), rich(), &rounds);
    assert!(
        said.contains(&Said::Placed(Err(Refusal::TooLarge))),
        "{said:?}"
    );
}

#[test]
fn what_was_accepted_before_a_panic_is_booked() {
    let (mut book, mut venue) = open(1 << 90, 1_000);
    let asks = quiet(20);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        in_tandem(&mut book, &MARKET, coming(&asks), |books| {
            work(books, &mut venue, &asks);
            panic!("something else went wrong");
        });
    }));
    assert!(stopped.is_err());
    assert_eq!(venue.orders().len(), 20);
    assert_eq!(venue.check(&book), Ok(()));
}

#[test]
fn a_clock_at_its_end_is_refused_as_it_is_on_one_thread() {
    let asks = quiet(2);
    let place = |ask: &Ask| match ask {
        Ask::Place(place) => *place,
        Ask::Cancel(_) => unreachable!("they are all placed"),
    };
    let (late, next) = (place(&asks[0]), place(&asks[1]));
    let (mut book, mut venue) = open(1 << 90, 1_000);
    let (mut plain, mut alone) = open(1 << 90, 1_000);
    let said = in_tandem(&mut book, &MARKET, coming(&asks), |books| {
        [
            venue.place(books, u64::MAX, DAY, &late),
            venue.place(books, 0, DAY, &next),
        ]
    });
    let Ok(first) = alone.place(&mut plain, u64::MAX, DAY, &late);
    assert!(first.is_err());
    assert_eq!(said, [Ok(first), alone.place(&mut plain, 0, DAY, &next)]);
    assert_eq!(book.digest(), plain.digest());
}

/// What the books say when somebody takes all of a trader's cash out.
fn withdraw<B: Books>(books: &mut B, id: u128) -> Vec<(usize, TransferError)>
where
    B::Error: std::fmt::Debug,
{
    let command = Command::CreateTransfers {
        now: books.time(),
        transfers: vec![Transfer::new(
            TransferId(id),
            MARKET.account(Side::Buy, Trader(1)),
            MARKET.outside(Side::Buy),
            100_000,
            MARKET.ledger(Side::Buy),
            DAY,
        )],
    };
    books.submit(&command).unwrap().transfer_errors
}

/// A bid by the first trader.
fn bid(key: u64, quantity: u64) -> Place {
    Place {
        trader: Trader(1),
        key,
        side: Side::Buy,
        price: 90,
        quantity,
        kind: Kind::Limit,
    }
}

#[test]
fn a_command_that_is_no_order_is_judged_before_the_next() {
    // In front of it: nothing, an order that is none, and a key used before.
    for before in [None, Some(bid(8, 0)), Some(bid(1, 1))] {
        let (mut book, mut venue) = open(100_090, 1_000);
        let Ok(first) = venue.place(&mut book, 0, DAY, &bid(1, 1));
        assert!(first.is_ok());
        let coming = [1, 8, 9].map(|key| (Trader(1), key)).into_iter();
        in_tandem(&mut book, &MARKET, coming, |books| {
            if let Some(refused) = before {
                let Ok(answer) = venue.place(books, 0, DAY, &refused);
                assert!(answer.is_err());
            }
            assert_eq!(withdraw(books, 7), []);
            assert_eq!(withdraw(books, 8), [(0, TransferError::ExceedsCredits)]);
            let Ok(answer) = venue.place(books, 0, DAY, &bid(9, 1));
            assert_eq!(answer, Err(Refusal::NotEnough));
        });
    }
}

#[test]
fn an_order_that_somebody_else_gave_up_is_not_cancelled() {
    let (mut book, mut venue) = open(100_000, 1_000);
    let Ok(waits) = venue.place(&mut book, 0, DAY, &bid(1, 1));
    let number = waits.unwrap().number;
    let reserved = book.transfer(TransferId(1 << 64 | 1)).unwrap();
    let mut void = Transfer {
        id: TransferId(7),
        pending_id: Some(reserved.id),
        ..reserved
    };
    (void.flags.pending, void.flags.void_pending) = (false, true);
    in_tandem(&mut book, &MARKET, std::iter::empty(), |books| {
        let now = books.time();
        let transfers = vec![void];
        let Ok(reply) = books.submit(&Command::CreateTransfers { now, transfers });
        assert_eq!(reply, Reply::default());
        let Ok(answer) = venue.cancel(books, 0, DAY, Trader(1), number);
        let gone = TransferError::PendingTransferAlreadyVoided;
        assert_eq!(answer, Err(Refusal::Book(gone)));
    });
}

#[test]
fn a_trader_with_nowhere_to_put_units_is_refused_them() {
    let (mut book, mut venue) = open(100_000, 1_000);
    let cash = MARKET.account(Side::Buy, Trader(9));
    let ledger = MARKET.ledger(Side::Buy);
    let account = Account::new(cash, MARKET.cell, ledger, code::CASH).non_negative();
    let from = MARKET.outside(Side::Buy);
    let pay = Transfer::new(TransferId(7), from, cash, 1_000, ledger, DAY);
    let commands = [
        Command::CreateAccounts {
            now: book.clock(),
            accounts: vec![account],
        },
        Command::CreateTransfers {
            now: book.clock() + 1,
            transfers: vec![pay],
        },
    ];
    for command in commands {
        assert_eq!(book.execute(&command), Reply::default());
    }
    let offer = Place {
        side: Side::Sell,
        ..bid(1, 1)
    };
    let Ok(answer) = venue.place(&mut book, 0, DAY, &offer);
    assert!(answer.is_ok());
    let buys = Place {
        trader: Trader(9),
        ..bid(1, 1)
    };
    in_tandem(&mut book, &MARKET, [(Trader(9), 1)].into_iter(), |books| {
        let Ok(answer) = venue.place(books, 0, DAY, &buys);
        let nowhere = TransferError::CreditAccountNotFound;
        assert_eq!(answer, Err(Refusal::Book(nowhere)));
    });
}

#[test]
#[should_panic(expected = "this was certain")]
fn a_ledger_that_refuses_what_was_certain_stops_the_market() {
    let (mut book, mut venue) = open(1 << 90, 1_000);
    let asks = quiet(100);
    work(&mut book, &mut venue, &asks);
    // The keys were used, and these say otherwise.
    let other = (1..=6).map(|t| (Trader(t), 1_000));
    in_tandem(&mut book, &MARKET, other, |books| {
        work(books, &mut venue, &asks)
    });
}
