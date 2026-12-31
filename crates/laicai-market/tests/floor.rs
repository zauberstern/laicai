//! The floor: many desks, a few threads, and no sign of which did what.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, Mutex};
use std::thread;

use laicai_book::Book;
use laicai_core::{CellId, Currency, InstrumentId};
use laicai_market::floor::{piles, round};
use laicai_market::{Kind, Market, Opening, Place, Side, Trader, Venue};
use proptest::prelude::*;

proptest! {
    #[test]
    fn every_desk_does_its_own_asks_in_their_sequence_whoever_works(
        asks in prop::collection::vec((0..7_usize, any::<u8>()), 0..300),
        size in 1..80_usize,
        threads in 0..6_usize,
    ) {
        let mut desks = vec![Vec::new(); 7];
        let mut answers = Vec::new();
        for asks in asks.chunks(size) {
            answers.extend(round(&mut desks, asks, threads, |a| a.0, |desk, ask| {
                desk.push(*ask);
                (ask.0, desk.len(), ask.1)
            }));
        }
        // As one thread and a plain loop would have it.
        let mut plain = vec![Vec::new(); 7];
        let mut said = Vec::new();
        for ask in &asks {
            plain[ask.0].push(*ask);
            said.push((ask.0, plain[ask.0].len(), ask.1));
        }
        prop_assert_eq!(desks, plain);
        prop_assert_eq!(answers, said);
    }

    #[test]
    fn a_market_on_a_floor_is_the_market_it_is_alone(
        orders in prop::collection::vec(
            (0..4_usize, 1..4_u64, any::<bool>(), 95..105_u64, 1..50_u64),
            1..120,
        ),
        threads in 2..5_usize,
    ) {
        let open = || -> Vec<(Book, Venue)> {
            (1..=4).map(desk).collect()
        };
        let work = |(book, venue): &mut (Book, Venue), (key, ask): &(u64, Asked)| {
            let (_, trader, buys, price, quantity) = *ask;
            let side = if buys { Side::Buy } else { Side::Sell };
            let place = Place {
                trader: Trader(trader), key: *key, side, price, quantity, kind: Kind::Limit,
            };
            venue.place(book, 0, 20_260_105, &place)
        };
        let asks: Vec<(u64, Asked)> = (1..).zip(orders).collect();
        let (mut together, mut alone) = (open(), open());
        let answers = round(&mut together, &asks, threads, |a| a.1.0, work);
        for (ask, answer) in asks.iter().zip(answers) {
            prop_assert_eq!(answer, work(&mut alone[ask.1.0], ask));
        }
        for ((book, venue), (book_alone, venue_alone)) in together.iter().zip(&alone) {
            prop_assert_eq!(book.digest(), book_alone.digest());
            prop_assert_eq!(venue, venue_alone);
            prop_assert_eq!(venue.check(book), Ok(()));
        }
    }
}

type Asked = (usize, u64, bool, u64, u64);

fn desk(instrument: u32) -> (Book, Venue) {
    let market = Market {
        cell: CellId(1),
        currency: Currency::EUR,
        instrument: InstrumentId(instrument),
    };
    let traders: Vec<Opening> = (1..4)
        .map(|t| Opening {
            trader: Trader(t),
            cash: 30_000,
            units: 300,
        })
        .collect();
    let mut book = Book::new();
    for command in market.open(1, 20_260_105, &traders) {
        book.execute(&command);
    }
    (book, Venue::new(market))
}

#[test]
fn the_desk_with_the_most_to_do_goes_first() {
    // Desk 1 has three asks, desk 3 two, desks 0 and 2 one each.
    let asks = [0_usize, 1, 3, 1, 2, 3, 1];
    let taken = Mutex::new(Vec::new());
    round(
        &mut [0, 1, 2, 3],
        &asks,
        1,
        |a| *a,
        |desk, _| {
            taken.lock().unwrap().push(*desk);
        },
    );
    assert_eq!(taken.into_inner().unwrap(), [1, 1, 1, 3, 3, 0, 2]);
}

#[test]
fn desks_with_something_to_do_are_worked_at_the_same_time() {
    // Each waits for the other two to be there. One thread alone, or two,
    // would wait for ever.
    let together = Barrier::new(3);
    let met = AtomicUsize::new(0);
    round(
        &mut [(), (), ()],
        &[0, 1, 2],
        3,
        |a| *a,
        |(), _| {
            together.wait();
            met.fetch_add(1, Ordering::Relaxed);
        },
    );
    assert_eq!(met.into_inner(), 3);
}

#[test]
#[should_panic(expected = "the third is bad")]
fn a_desk_that_panics_is_not_passed_over() {
    let work = |(): &mut (), ask: &usize| assert_ne!(*ask, 2, "the third is bad");
    round(&mut [(), (), (), ()], &[0, 1, 2, 3], 4, |a| *a, work);
}

#[test]
#[should_panic(expected = "not the caller's desk")]
fn a_panic_on_another_thread_ends_the_round_too() {
    // Each thread has a desk before either of them goes on.
    let (both, caller) = (Barrier::new(2), thread::current().id());
    let work = |(): &mut (), _: &usize| {
        both.wait();
        assert_eq!(thread::current().id(), caller, "not the caller's desk");
    };
    round(&mut [(), ()], &[0, 1], 2, |a| *a, work);
}

#[test]
#[should_panic(expected = "index out of bounds")]
fn an_ask_for_a_desk_that_is_not_there_stops_the_round_before_it_starts() {
    round(
        &mut [()],
        &[0, 1],
        2,
        |a| *a,
        |(), _| unreachable!("nothing was to be worked"),
    );
}

#[test]
fn a_desk_has_a_second_thread_where_the_round_ends_sooner_for_it() {
    // Of 10,000 asks desk 0 has 7,000, desk 1 has 2,000 and desk 2 the rest.
    let asks: Vec<usize> = (0..10_000)
        .map(|n| match n % 10 {
            0..7 => 0,
            7 | 8 => 1,
            _ => 2,
        })
        .collect();
    let seconds = |asks: &[usize], threads| {
        let mut desks = [None; 3];
        let answers = piles(
            &mut desks,
            asks,
            threads,
            |a| *a,
            |desk, pile| {
                *desk = Some(pile.second);
                pile.iter().copied().collect()
            },
        );
        assert_eq!(answers, asks, "each answer is where its ask was");
        desks
    };
    assert_eq!(seconds(&asks, 4), [true, false, false].map(Some));
    assert_eq!(seconds(&asks, 1), [false; 3].map(Some));
    // Two desks of much the same length have a thread each.
    let even: Vec<usize> = (0..4_100).map(|n| usize::from(n >= 2_100)).collect();
    assert_eq!(seconds(&even, 2), [Some(false), Some(false), None]);
    // Too few for it to be worth starting one.
    assert_eq!(seconds(&asks[..100], 4), [false; 3].map(Some));
}

#[test]
#[should_panic(expected = "every ask has an answer")]
fn a_desk_that_leaves_an_ask_unanswered_is_not_passed_over() {
    piles(&mut [(), ()], &[0, 1, 1], 2, |a| *a, |(), _| vec![()]);
}
