//! The market and the book together: orders as reservations, trades as
//! chains, and a market that starts again from its journal.

use laicai_book::{Book, Command, DurableBook, MemStorage, Reply, Transfer, TransferError};
use laicai_core::{CellId, Currency, InstrumentId, TransferId};
use laicai_market::{
    Accepted, Books, Broken, Kind, Market, Opening, Order, Place, Refusal, Refused, Side, Stop,
    Trade, Trader, Venue, code,
};
use proptest::prelude::*;

const MARKET: Market = Market {
    cell: CellId(1),
    currency: Currency::EUR,
    instrument: InstrumentId(7),
};
const DAY: u32 = 20_261_224;
const ANNA: Trader = Trader(1);
const BORIS: Trader = Trader(2);
const CHIDI: Trader = Trader(3);

/// A market just opened: everyone has the same cash and the same units.
fn open<B: Books>(books: &mut B, traders: u64, cash: u128, units: u128) -> Venue
where
    B::Error: std::fmt::Debug,
{
    let openings: Vec<Opening> = (1..=traders)
        .map(|t| Opening {
            trader: Trader(t),
            cash,
            units,
        })
        .collect();
    for command in MARKET.open(1, DAY, &openings) {
        let reply = books.submit(&command).unwrap();
        assert_eq!(reply, Reply::default());
    }
    Venue::new(MARKET)
}

fn ask(trader: Trader, key: u64, side: Side, price: u64, quantity: u64) -> Place {
    Place {
        trader,
        key,
        side,
        price,
        quantity,
        kind: Kind::Limit,
    }
}

fn place(venue: &mut Venue, book: &mut Book, ask: Place) -> Result<Accepted, Refusal> {
    let Ok(answer) = venue.place(book, 0, DAY, &ask);
    assert_eq!(venue.check(book), Ok(()));
    assert_eq!(book.check(), Ok(()));
    answer
}

/// What a trader owns outright and what of it is held for orders:
/// `[cash, cash held, units, units held]`.
fn holds(book: &Book, trader: Trader) -> [u128; 4] {
    let of = |side| {
        let a = book.account(MARKET.account(side, trader)).unwrap();
        [a.credits_posted - a.debits_posted, a.debits_pending]
    };
    let ([cash, cash_held], [units, units_held]) = (of(Side::Buy), of(Side::Sell));
    [cash, cash_held, units, units_held]
}

#[test]
fn an_order_that_waits_is_one_reservation_and_the_book_alone_says_so() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);

    let sell = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 250, 30)).unwrap();
    let buy = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 240, 10)).unwrap();
    assert_eq!((sell.resting, buy.resting), (30, 10));
    assert!(sell.trades.is_empty() && buy.trades.is_empty());

    // Anna's units and Boris's cash are held, and still theirs.
    assert_eq!(holds(&book, ANNA), [10_000, 0, 100, 30]);
    assert_eq!(holds(&book, BORIS), [10_000, 2_400, 100, 0]);
    assert_eq!(book.open_reservations().len(), 2);

    // Someone handed only the book finds the same two orders.
    let found = Venue::rebuild(MARKET, &book).unwrap();
    assert_eq!(found, venue);
    let waiting: Vec<Order> = found.orders().waiting(Side::Sell).copied().collect();
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (
            waiting[0].number,
            waiting[0].party,
            waiting[0].price,
            waiting[0].quantity
        ),
        (sell.number, ANNA.0, 250, 30)
    );
}

#[test]
fn a_trade_moves_cash_one_way_and_units_the_other() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    let sell = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 250, 30)).unwrap();
    let buy = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 250, 30)).unwrap();

    let trade = Trade {
        maker: sell.number,
        taker: buy.number,
        buyer: BORIS,
        seller: ANNA,
        price: 250,
        quantity: 30,
    };
    assert_eq!(buy.trades, [trade]);
    assert_eq!((buy.resting, buy.dropped, buy.stop), (0, 0, None));
    assert_eq!(holds(&book, ANNA), [10_000 + 7_500, 0, 70, 0]);
    assert_eq!(holds(&book, BORIS), [10_000 - 7_500, 0, 130, 0]);
    assert!(venue.orders().is_empty());
    assert_eq!(book.open_reservations().len(), 0);
}

#[test]
fn a_buyer_pays_the_price_that_was_waiting_and_keeps_the_difference() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 3, 10_000, 100);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 10)).unwrap();
    place(&mut venue, &mut book, ask(BORIS, 1, Side::Sell, 210, 10)).unwrap();

    // Chidi would pay up to 230 for 25. Ten trade at 200, ten at 210,
    // and five wait at 230 with only their own cash held.
    let buy = place(&mut venue, &mut book, ask(CHIDI, 1, Side::Buy, 230, 25)).unwrap();
    let prices: Vec<(u64, u64)> = buy.trades.iter().map(|t| (t.price, t.quantity)).collect();
    assert_eq!(prices, [(200, 10), (210, 10)]);
    assert_eq!(buy.resting, 5);
    assert_eq!(holds(&book, CHIDI), [10_000 - 4_100, 5 * 230, 120, 0]);
    assert_eq!(holds(&book, ANNA), [12_000, 0, 90, 0]);
    assert_eq!(holds(&book, BORIS), [12_100, 0, 90, 0]);

    // The seller's side of the same thing: selling into a higher bid gets
    // the bid's price.
    let sell = place(&mut venue, &mut book, ask(ANNA, 2, Side::Sell, 100, 5)).unwrap();
    assert_eq!(sell.trades[0].price, 230);
    assert_eq!(holds(&book, ANNA), [12_000 + 5 * 230, 0, 85, 0]);
    assert_eq!(holds(&book, CHIDI), [10_000 - 4_100 - 5 * 230, 0, 125, 0]);
}

#[test]
fn an_order_filled_in_part_keeps_its_place_in_the_queue() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 3, 10_000, 100);
    let first = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 10)).unwrap();
    let second = place(&mut venue, &mut book, ask(BORIS, 1, Side::Sell, 200, 10)).unwrap();

    // Four of Anna's ten trade. What is left of her order is a new
    // reservation, made after Boris's, and still ahead of his.
    place(&mut venue, &mut book, ask(CHIDI, 1, Side::Buy, 200, 4)).unwrap();
    assert_eq!(holds(&book, ANNA), [10_800, 0, 96, 6]);
    let next = place(&mut venue, &mut book, ask(CHIDI, 2, Side::Buy, 200, 8)).unwrap();
    let met: Vec<(u64, u64)> = next.trades.iter().map(|t| (t.maker, t.quantity)).collect();
    assert_eq!(met, [(first.number, 6), (second.number, 2)]);

    // And it keeps it across a restart, which reads the queue from the
    // reservations.
    let found = Venue::rebuild(MARKET, &book).unwrap();
    assert_eq!(found, venue);
}

#[test]
fn an_order_the_trader_cannot_cover_changes_nothing() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 1_000, 10);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 100, 10)).unwrap();
    let before = (venue.clone(), holds(&book, ANNA), holds(&book, BORIS));

    // Boris has 1,000. Eleven at 100 is more, although the ten on offer
    // would cost him exactly what he has.
    let short = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 11));
    assert_eq!(short, Err(Refusal::NotEnough));
    // Anna's ten units are all held for the order she has waiting.
    let twice = place(&mut venue, &mut book, ask(ANNA, 2, Side::Sell, 100, 1));
    assert_eq!(twice, Err(Refusal::NotEnough));
    assert_eq!(
        before,
        (venue.clone(), holds(&book, ANNA), holds(&book, BORIS))
    );

    // A refused order did not use up its key.
    let fits = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 10)).unwrap();
    assert_eq!(fits.trades.len(), 1);
}

#[test]
fn a_key_is_taken_once() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    let first = place(&mut venue, &mut book, ask(ANNA, 5, Side::Sell, 200, 10)).unwrap();
    let state = book.digest();

    // The same order again, and a different one under the same key: both
    // are told which order has the key, and the book is not touched.
    for again in [
        ask(ANNA, 5, Side::Sell, 200, 10),
        ask(ANNA, 5, Side::Buy, 1, 1),
    ] {
        let number = first.number;
        assert_eq!(
            place(&mut venue, &mut book, again),
            Err(Refusal::KeyTaken { number })
        );
    }
    assert_eq!(book.digest(), state);

    // It stays taken when the order is cancelled.
    let wait = place(&mut venue, &mut book, ask(BORIS, 8, Side::Buy, 1, 1)).unwrap();
    let Ok(gone) = venue.cancel(&mut book, 0, DAY, BORIS, wait.number);
    assert!(gone.is_ok());
    let number = wait.number;
    assert_eq!(
        place(&mut venue, &mut book, ask(BORIS, 8, Side::Buy, 1, 1)),
        Err(Refusal::KeyTaken { number })
    );

    // It stays taken when the order has traded, and it is one trader's key:
    // Boris has his own.
    place(&mut venue, &mut book, ask(BORIS, 5, Side::Buy, 200, 10)).unwrap();
    assert!(venue.orders().is_empty());
    let number = first.number;
    assert_eq!(
        place(&mut venue, &mut book, ask(ANNA, 5, Side::Sell, 200, 10)),
        Err(Refusal::KeyTaken { number })
    );
}

#[test]
fn an_order_that_does_nothing_leaves_nothing_held_and_still_takes_its_key() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    let mut ioc = ask(ANNA, 1, Side::Buy, 200, 10);
    ioc.kind = Kind::ImmediateOrCancel;
    let done = place(&mut venue, &mut book, ioc).unwrap();
    assert_eq!((done.trades.len(), done.resting, done.dropped), (0, 0, 10));
    assert_eq!(holds(&book, ANNA), [10_000, 0, 100, 0]);
    let number = done.number;
    assert_eq!(
        place(&mut venue, &mut book, ioc),
        Err(Refusal::KeyTaken { number })
    );
}

#[test]
fn only_its_owner_cancels_an_order_and_gets_back_all_that_was_held() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 3, 10_000, 100);
    let sell = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 10)).unwrap();
    place(&mut venue, &mut book, ask(CHIDI, 1, Side::Buy, 200, 4)).unwrap();

    let Ok(not_his) = venue.cancel(&mut book, 0, DAY, BORIS, sell.number);
    assert_eq!(not_his, Err(Refusal::NoSuchOrder));
    assert_eq!(holds(&book, ANNA), [10_800, 0, 96, 6]);

    let Ok(hers) = venue.cancel(&mut book, 0, DAY, ANNA, sell.number);
    assert_eq!(hers.map(|o| o.quantity), Ok(6));
    assert_eq!(holds(&book, ANNA), [10_800, 0, 96, 0]);
    assert_eq!(venue.check(&book), Ok(()));
    assert!(venue.orders().is_empty());

    let Ok(twice) = venue.cancel(&mut book, 0, DAY, ANNA, sell.number);
    assert_eq!(twice, Err(Refusal::NoSuchOrder));
}

#[test]
fn nobody_trades_with_themselves_and_the_newer_order_gives_way() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    place(&mut venue, &mut book, ask(BORIS, 1, Side::Sell, 200, 3)).unwrap();
    let own = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 201, 5)).unwrap();

    let buy = place(&mut venue, &mut book, ask(ANNA, 2, Side::Buy, 205, 10)).unwrap();
    assert_eq!(buy.trades.len(), 1);
    assert_eq!(
        (buy.resting, buy.dropped, buy.stop),
        (0, 7, Some(Stop::OwnOrder))
    );
    // Her offer is where it was, and none of her cash is held.
    assert_eq!(venue.orders().get(own.number).unwrap().quantity, 5);
    assert_eq!(holds(&book, ANNA), [10_000 - 600, 0, 103, 5]);
}

#[test]
fn an_order_that_meets_as_many_as_it_may_gives_up_the_rest() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 3, 10_000, 100).with_max_fills(2);
    for key in 1..=3 {
        place(&mut venue, &mut book, ask(ANNA, key, Side::Sell, 200, 1)).unwrap();
    }
    let buy = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 200, 3)).unwrap();
    assert_eq!(buy.trades.len(), 2);
    assert_eq!(
        (buy.resting, buy.dropped, buy.stop),
        (0, 1, Some(Stop::TooManyFills))
    );
    assert_eq!(holds(&book, BORIS), [10_000 - 400, 0, 102, 0]);
}

#[test]
fn what_the_order_book_refuses_never_reaches_the_books() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 3)).unwrap();
    let state = book.digest();
    let mut wait_only = ask(BORIS, 3, Side::Buy, 200, 1);
    wait_only.kind = Kind::PostOnly;
    for (bad, why) in [
        (ask(BORIS, 1, Side::Buy, 200, 0), Refused::NoQuantity),
        (ask(BORIS, 2, Side::Buy, 0, 1), Refused::NoPrice),
        (wait_only, Refused::WouldTrade),
    ] {
        assert_eq!(place(&mut venue, &mut book, bad), Err(Refusal::Order(why)));
    }
    assert_eq!(book.digest(), state);
}

#[test]
fn someone_who_is_not_a_trader_here_is_told_so() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    for stranger in [Trader(0), Trader(9), Trader(u64::MAX)] {
        assert_eq!(
            place(&mut venue, &mut book, ask(stranger, 1, Side::Buy, 200, 1)),
            Err(Refusal::UnknownTrader)
        );
    }
    assert!(venue.orders().is_empty());
}

#[test]
fn the_largest_order_there_can_be_is_refused_and_not_wrapped_round() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, u128::from(u64::MAX), u128::from(u64::MAX));
    let huge = ask(ANNA, 1, Side::Buy, u64::MAX, u64::MAX);
    assert_eq!(place(&mut venue, &mut book, huge), Err(Refusal::TooLarge));
    assert_eq!(holds(&book, ANNA)[1], 0);
    // All she has, at one each, is an order like any other.
    let all = ask(ANNA, 2, Side::Buy, 1, u64::MAX);
    assert_eq!(place(&mut venue, &mut book, all).unwrap().resting, u64::MAX);
    assert_eq!(holds(&book, ANNA)[1], u128::from(u64::MAX));
}

#[test]
fn a_book_that_does_not_hold_a_market_is_seen_for_what_it_is() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    let sell = place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 3)).unwrap();

    // The market in memory has an order the book does not.
    let mut ahead = venue.clone();
    let mut elsewhere = book.clone();
    place(&mut ahead, &mut elsewhere, ask(BORIS, 1, Side::Buy, 100, 1)).unwrap();
    assert_eq!(ahead.check(&book), Err(Broken::Drift));

    // A reservation into escrow that no order explains: no price on it.
    let (from, to) = (MARKET.account(Side::Sell, BORIS), MARKET.escrow(Side::Sell));
    let stray = Transfer::new(TransferId(77), from, to, 1, MARKET.ledger(Side::Sell), DAY);
    let reply = book.execute(&Command::CreateTransfers {
        now: book.clock(),
        transfers: vec![stray.pending(0)],
    });
    assert_eq!(reply, Reply::default());
    assert_eq!(
        Venue::rebuild(MARKET, &book),
        Err(Broken::Reservation(TransferId(77)))
    );
    assert_eq!(venue.check(&book), Err(Broken::Reservation(TransferId(77))));
    let _ = sell;
}

/// A reservation of one unit of Boris's into escrow, made by someone
/// other than the market, marked as an order with this number and price.
fn foreign(book: &mut Book, number: u64, price: u64, timeout: u64) -> TransferId {
    let (from, to) = (MARKET.account(Side::Sell, BORIS), MARKET.escrow(Side::Sell));
    let id = TransferId(1 << 100 | u128::from(book.clock()));
    let held = Transfer::new(id, from, to, 1, MARKET.ledger(Side::Sell), DAY)
        .with_code(code::ORDER)
        .with_user_data(u128::from(number) << 64 | u128::from(price))
        .pending(timeout);
    let reply = book.execute(&Command::CreateTransfers {
        now: book.clock(),
        transfers: vec![held],
    });
    assert_eq!(reply, Reply::default());
    id
}

#[test]
fn a_reservation_is_an_order_only_if_the_market_could_have_made_it() {
    let mut book = Book::new();
    let _ = open(&mut book, 2, 10_000, 100);
    let clock = book.clock();

    // As the market makes them: taken for an order.
    let mut as_made = book.clone();
    foreign(&mut as_made, clock, 100, 0);
    let found = Venue::rebuild(MARKET, &as_made).unwrap();
    assert_eq!(found.orders().len(), 1);

    // One that lapses by itself would leave the order book with an order
    // the book has let go. One numbered for a moment that has not come
    // would be in the way of the order that is given that number. One with
    // no number never was an order.
    for (number, timeout) in [(clock, 3), (clock + 1, 0), (clock + 50, 0), (0, 0)] {
        let mut odd = book.clone();
        let id = foreign(&mut odd, number, 100, timeout);
        let found = Venue::rebuild(MARKET, &odd);
        assert_eq!(found, Err(Broken::Reservation(id)), "{number} {timeout}");
    }
}

#[test]
fn a_market_opens_whole_or_not_at_all() {
    // More cash than the books can count. Had the deposits before the one
    // too many gone through, a journal would hold a market in which some
    // traders were never paid in.
    let big = i128::MAX.unsigned_abs() / 2 + 1;
    let openings = [ANNA, BORIS, CHIDI].map(|trader| Opening {
        trader,
        cash: big,
        units: 5,
    });
    let mut book = Book::new();
    let [accounts, deposits] = MARKET.open(1, DAY, &openings);
    assert_eq!(book.execute(&accounts), Reply::default());
    let reply = book.execute(&deposits);
    assert_ne!(reply, Reply::default());
    for trader in [ANNA, BORIS, CHIDI] {
        assert_eq!(holds(&book, trader), [0, 0, 0, 0]);
    }
}

#[test]
fn a_market_that_has_lost_an_order_is_stopped_by_the_book() {
    // If the market's own record of which reservation is which order
    // were ever wrong, the chain it builds names a reservation that is not
    // there, and the book refuses all of it.
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 200, 3)).unwrap();
    let before = (holds(&book, ANNA), holds(&book, BORIS));

    // The same waiting order, in a market over a book that never held it.
    let mut blank = Book::new();
    let _ = open(&mut blank, 3, 10_000, 100);
    let Ok(answer) = venue.place(&mut blank, 0, DAY, &ask(BORIS, 1, Side::Buy, 200, 3));
    assert_eq!(
        answer,
        Err(Refusal::Book(TransferError::PendingTransferNotFound))
    );
    assert_eq!(blank.check(), Ok(()));
    assert_eq!(holds(&blank, BORIS), [10_000, 0, 100, 0]);
    assert_eq!(before, (holds(&book, ANNA), holds(&book, BORIS)));
}

type Journalled = DurableBook<MemStorage>;

/// A history long enough to have orders waiting on both sides, some part
/// filled, one cancelled and one refused. `each` is called after every
/// command.
fn busy_day(
    venue: &mut Venue,
    books: &mut Journalled,
    mut each: impl FnMut(&Venue, &mut Journalled),
) {
    let mut key = 0;
    let mut go = |venue: &mut Venue, books: &mut Journalled, step: Option<Place>| {
        let answer = if let Some(mut ask) = step {
            key += 1;
            ask.key = key;
            venue.place(books, 0, DAY, &ask).unwrap().map(|a| a.number)
        } else {
            // The first order of the day, by then filled in part.
            let first = venue.orders().waiting(Side::Sell).next().unwrap().number;
            let gone = venue.cancel(books, 0, DAY, ANNA, first).unwrap();
            gone.map(|o| o.quantity)
        };
        each(venue, books);
        answer
    };
    go(venue, books, Some(ask(ANNA, 0, Side::Sell, 205, 10))).unwrap();
    go(venue, books, Some(ask(BORIS, 0, Side::Sell, 205, 10))).unwrap();
    go(venue, books, Some(ask(CHIDI, 0, Side::Buy, 200, 20))).unwrap();
    go(venue, books, Some(ask(CHIDI, 0, Side::Buy, 205, 4))).unwrap();
    go(venue, books, Some(ask(ANNA, 0, Side::Sell, 200, 5))).unwrap();
    let short = go(venue, books, Some(ask(BORIS, 0, Side::Buy, 300, 1_000)));
    assert_eq!(short, Err(Refusal::NotEnough));
    go(venue, books, Some(ask(BORIS, 0, Side::Buy, 199, 7))).unwrap();
    go(venue, books, Some(ask(BORIS, 0, Side::Sell, 205, 3))).unwrap();
    assert_eq!(go(venue, books, None), Ok(6));
    go(venue, books, Some(ask(ANNA, 0, Side::Sell, 199, 30))).unwrap();
}

#[test]
fn a_market_starts_again_from_its_journal_alone() {
    let (mut books, _) = DurableBook::open(MemStorage::default()).unwrap();
    let mut venue = open(&mut books, 3, 100_000, 100);
    busy_day(&mut venue, &mut books, |_, _| {});
    assert!(venue.orders().len() >= 3);
    assert_eq!(venue.check(books.book()), Ok(()));

    let bytes = books.journal_mut().storage().bytes.clone();
    let (mut again, torn) = DurableBook::open(MemStorage { bytes }).unwrap();
    assert_eq!(torn, 0);
    assert_eq!(again.book().digest(), books.book().digest());
    let mut found = Venue::rebuild(MARKET, again.book()).unwrap();
    assert_eq!(found, venue);

    // And it carries on: the next order meets the same queue in both.
    let next = ask(CHIDI, 99, Side::Buy, 205, 50);
    let there = found.place(&mut again, 0, DAY, &next).unwrap();
    let here = venue.place(&mut books, 0, DAY, &next).unwrap();
    assert_eq!(there, here);
    assert_ne!(here.unwrap().trades.len(), 0);
    assert_eq!(again.book().digest(), books.book().digest());
}

#[test]
fn a_crash_at_any_byte_leaves_the_orders_of_the_last_whole_command() {
    let (mut books, _) = DurableBook::open(MemStorage::default()).unwrap();
    let mut venue = open(&mut books, 3, 100_000, 100);
    // How long the journal was, what the market was and what the book
    // was, after each command.
    let mut moments = Vec::new();
    let mut note = |venue: &Venue, books: &mut Journalled| {
        let len = books.journal_mut().storage().bytes.len();
        moments.push((len, venue.clone(), books.book().digest()));
    };
    note(&venue, &mut books);
    busy_day(&mut venue, &mut books, &mut note);
    assert_eq!(moments.len(), 11);

    let bytes = books.journal_mut().storage().bytes.clone();
    let opened = moments[0].0;
    for cut in 0..=bytes.len() {
        let kept = bytes[..cut].to_vec();
        let (found, _) = DurableBook::open(MemStorage { bytes: kept }).unwrap();
        let market = Venue::rebuild(MARKET, found.book()).unwrap();
        if cut < opened {
            // The market was still being opened: nobody can be waiting.
            assert!(market.orders().is_empty(), "cut at {cut}");
            continue;
        }
        let (_, then, state) = moments.iter().rev().find(|m| m.0 <= cut).unwrap();
        assert_eq!(&market, then, "cut at {cut}");
        assert_eq!(found.book().digest(), *state, "cut at {cut}");
        assert_eq!(market.check(found.book()), Ok(()), "cut at {cut}");
    }
}

#[derive(Clone, Debug)]
enum Step {
    Place(Place),
    /// Cancel the order accepted `back` orders ago, as its owner or not.
    Cancel {
        back: usize,
        by: Trader,
    },
}

fn step() -> impl Strategy<Value = Step> {
    let side = prop_oneof![Just(Side::Buy), Just(Side::Sell)];
    let kind = prop_oneof![
        4 => Just(Kind::Limit),
        2 => Just(Kind::ImmediateOrCancel),
        1 => Just(Kind::PostOnly),
    ];
    // Keys repeat now and then, quantities reach past what anyone holds,
    // and trader 5 does not exist.
    let place = (1..=5u64, 1..=40u64, side, 95..=105u64, 0..=30u64, kind).prop_map(
        |(trader, key, side, price, quantity, kind)| {
            Step::Place(Place {
                trader: Trader(trader),
                key,
                side,
                price,
                quantity,
                kind,
            })
        },
    );
    let cancel = (0..6usize, 1..=4u64).prop_map(|(back, by)| Step::Cancel {
        back,
        by: Trader(by),
    });
    prop_oneof![6 => place, 1 => cancel]
}

proptest! {
    #[test]
    fn whatever_is_asked_the_market_and_the_book_agree_and_nothing_is_made_or_lost(
        steps in prop::collection::vec(step(), 1..80),
        max_fills in prop_oneof![Just(2usize), Just(1_000)],
    ) {
        const TRADERS: u64 = 4;
        const CASH: u128 = 2_000;
        const UNITS: u128 = 40;
        let mut book = Book::new();
        let mut venue = open(&mut book, TRADERS, CASH, UNITS).with_max_fills(max_fills);
        let mut accepted: Vec<u64> = Vec::new();
        for step in steps {
            let before = (venue.clone(), book.digest());
            match step {
                Step::Place(ask) => {
                    let Ok(answer) = venue.place(&mut book, 0, DAY, &ask);
                    match answer {
                        Ok(taken) => {
                            let traded: u64 = taken.trades.iter().map(|t| t.quantity).sum();
                            prop_assert_eq!(traded + taken.resting + taken.dropped, ask.quantity);
                            for t in &taken.trades {
                                prop_assert!(t.buyer != t.seller);
                                // Nobody does worse than the price they named.
                                match ask.side {
                                    Side::Buy => prop_assert!(t.price <= ask.price),
                                    Side::Sell => prop_assert!(t.price >= ask.price),
                                }
                            }
                            accepted.push(taken.number);
                        }
                        // The book is never surprised by what the market
                        // builds.
                        Err(Refusal::Book(e)) => {
                            prop_assert!(false, "the book refused {ask:?}: {e:?}");
                        }
                        // The book was asked and said no: only its clock
                        // has moved.
                        Err(Refusal::NotEnough | Refusal::UnknownTrader) => {
                            prop_assert_eq!(&venue, &before.0);
                        }
                        Err(_) => {
                            // Refused before the books were asked.
                            prop_assert_eq!((&venue, book.digest()), (&before.0, before.1));
                        }
                    }
                }
                Step::Cancel { back, by } => {
                    let number = accepted.iter().rev().nth(back).copied().unwrap_or(0);
                    let Ok(answer) = venue.cancel(&mut book, 0, DAY, by, number);
                    match answer {
                        Ok(order) => {
                            prop_assert_eq!((order.number, order.party), (number, by.0));
                        }
                        Err(Refusal::NoSuchOrder) => {
                            prop_assert_eq!((&venue, book.digest()), (&before.0, before.1));
                        }
                        Err(other) => {
                            prop_assert!(false, "cancelling {number}: {other:?}");
                        }
                    }
                }
            }
            prop_assert_eq!(venue.check(&book), Ok(()));
            prop_assert_eq!(book.check(), Ok(()));
            prop_assert!(!venue.orders().crossed());
            // Trading moves cash and units between traders. It makes none
            // and loses none.
            let all = (1..=TRADERS).map(|t| holds(&book, Trader(t)));
            let (cash, units) = all.fold((0, 0), |sum, h| (sum.0 + h[0], sum.1 + h[2]));
            prop_assert_eq!((cash, units), (CASH * u128::from(TRADERS), UNITS * u128::from(TRADERS)));
        }
        // A market read back from the book is the market that ran.
        prop_assert_eq!(Venue::rebuild(MARKET, &book), Ok(venue.with_max_fills(1_000)));
    }
}

#[test]
fn an_order_that_trades_and_is_covered_holds_nothing_of_its_own() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 3, 10_000, 100);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 90, 4)).unwrap();
    place(&mut venue, &mut book, ask(CHIDI, 1, Side::Sell, 95, 6)).unwrap();

    // The book's clock moves once for each transfer. Boris meets two
    // orders: he pays each, each gives into escrow, and escrow pays him
    // once. Five transfers, where holding his order first made eight.
    let before = book.clock();
    let buy = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 10)).unwrap();
    assert_eq!(book.clock() - before, 5);
    assert_eq!(buy.trades.len(), 2);
    assert_eq!(buy.resting, 0);
    // Paid at the waiting prices, and nothing of his is held.
    assert_eq!(holds(&book, BORIS), [10_000 - 360 - 570, 0, 110, 0]);
    assert_eq!(holds(&book, ANNA), [10_360, 0, 96, 0]);
    assert_eq!(holds(&book, CHIDI), [10_570, 0, 94, 0]);
    assert_eq!(book.open_reservations().len(), 0);

    // His key is taken all the same, by the first payment he made.
    let again = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 10));
    assert_eq!(again, Err(Refusal::KeyTaken { number: buy.number }));
    let first = book
        .transfer(TransferId(u128::from(BORIS.0) << 64 | 1))
        .unwrap();
    assert_eq!(first.debit, MARKET.account(Side::Buy, BORIS));
    assert_eq!(first.credit, MARKET.account(Side::Buy, ANNA));
}

#[test]
fn what_is_left_of_an_order_that_trades_waits_as_one_reservation() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 10_000, 100);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 90, 4)).unwrap();
    let buy = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 10)).unwrap();
    assert_eq!((buy.trades.len(), buy.resting), (1, 6));
    // He paid 360 for four, and 600 is held for the six that wait.
    assert_eq!(holds(&book, BORIS), [10_000 - 360, 600, 104, 0]);
    assert_eq!(book.open_reservations().len(), 1);
    assert_eq!(Venue::rebuild(MARKET, &book).unwrap(), venue);
}

#[test]
fn a_buyer_must_cover_his_own_price_though_he_would_pay_less() {
    let mut book = Book::new();
    let mut venue = open(&mut book, 2, 1_000, 10);
    place(&mut venue, &mut book, ask(ANNA, 1, Side::Sell, 90, 10)).unwrap();
    let before = (venue.clone(), holds(&book, ANNA), holds(&book, BORIS));

    // Ten at 90 is 900 and Boris has 1,000. But he said 101, and ten at
    // 101 is more than he has.
    let dear = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 101, 10));
    assert_eq!(dear, Err(Refusal::NotEnough));
    assert_eq!(
        before,
        (venue.clone(), holds(&book, ANNA), holds(&book, BORIS))
    );
    // At 100 he is covered to the cent, and pays 900.
    let fits = place(&mut venue, &mut book, ask(BORIS, 1, Side::Buy, 100, 10)).unwrap();
    assert_eq!(fits.trades.len(), 1);
    assert_eq!(holds(&book, BORIS), [100, 0, 20, 0]);
}

proptest! {
    /// The market pays straight away for an order that trades and is
    /// covered, and holds any other first. Held to a market that holds
    /// every order first, through the same asks at the same times, it
    /// gives the same answers, leaves everyone with the same and keeps the
    /// same orders waiting.
    #[test]
    fn paying_straight_away_and_holding_first_come_to_the_same(
        steps in prop::collection::vec(step(), 1..80),
        max_fills in prop_oneof![Just(2usize), Just(1_000)],
    ) {
        const TRADERS: u64 = 4;
        let (mut quick_book, mut plain_book) = (Book::new(), Book::new());
        let mut quick = open(&mut quick_book, TRADERS, 2_000, 40).with_max_fills(max_fills);
        let mut plain = open(&mut plain_book, TRADERS, 2_000, 40)
            .with_max_fills(max_fills)
            .holding_first();
        let mut accepted: Vec<u64> = Vec::new();
        for (i, step) in steps.into_iter().enumerate() {
            // Far enough apart that both books give an order the same
            // number, however many transfers each took to get there.
            let now = (i as u64 + 1) * 1_000_000;
            match step {
                Step::Place(ask) => {
                    let Ok(a) = quick.place(&mut quick_book, now, DAY, &ask);
                    let Ok(b) = plain.place(&mut plain_book, now, DAY, &ask);
                    prop_assert_eq!(&a, &b);
                    if let Ok(taken) = a {
                        accepted.push(taken.number);
                    }
                }
                Step::Cancel { back, by } => {
                    let number = accepted.iter().rev().nth(back).copied().unwrap_or(0);
                    let Ok(a) = quick.cancel(&mut quick_book, now, DAY, by, number);
                    let Ok(b) = plain.cancel(&mut plain_book, now, DAY, by, number);
                    prop_assert_eq!(a, b);
                }
            }
            prop_assert_eq!(quick.orders(), plain.orders());
            for t in 1..=TRADERS {
                prop_assert_eq!(holds(&quick_book, Trader(t)), holds(&plain_book, Trader(t)));
            }
            prop_assert_eq!(quick.check(&quick_book), Ok(()));
            prop_assert_eq!(plain.check(&plain_book), Ok(()));
        }
        prop_assert_eq!(quick_book.check(), Ok(()));
        prop_assert_eq!(plain_book.check(), Ok(()));
        let found = Venue::rebuild(MARKET, &quick_book).unwrap();
        prop_assert_eq!(found.orders(), quick.orders());
    }
}
