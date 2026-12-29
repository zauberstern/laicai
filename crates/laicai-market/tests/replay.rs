//! A strategy's account, on days written by hand.

use std::collections::BTreeMap;

use laicai_book::Book;
use laicai_core::AccountId;
use laicai_market::replay::{Closed, Day, DayError, MILLION, Price, Replay, Terms, code};
use proptest::prelude::*;

const DOLLAR: u64 = 1_000_000_000;

fn price(high: u64, low: u64, close: u64) -> Price {
    Price {
        high: high * DOLLAR,
        low: low * DOLLAR,
        close: close * DOLLAR,
        funding: 0,
    }
}

fn day(date: u32, prices: &[(u32, Price)], wants: Option<&[(u32, i64)]>) -> Day {
    Day {
        date,
        prices: prices.iter().copied().collect(),
        wants: wants.map(|w| w.iter().copied().collect()),
    }
}

/// A thousand dollars, nothing to pay, five in a hundred for margin.
fn free() -> Terms {
    Terms {
        purse: 1_000 * MILLION,
        fee: 0,
        ..Terms::default()
    }
}

fn play(terms: Terms, days: &[Day]) -> (Replay, Vec<Closed>) {
    let mut replay = Replay::new(terms);
    let closed = days.iter().map(|d| replay.day(d).unwrap()).collect();
    replay.book().check().unwrap();
    (replay, closed)
}

const HALF: i64 = 500_000;

#[test]
fn what_is_wanted_at_a_close_earns_from_the_next_day() {
    // Up a tenth on the day it is bought: not ours. Up a tenth the day
    // after: half the account made it, and the short half lost a fifth.
    let days = [
        day(
            20_260_101,
            &[(1, price(110, 90, 100)), (2, price(10, 9, 10))],
            Some(&[(1, HALF), (2, -HALF)]),
        ),
        day(
            20_260_102,
            &[(1, price(120, 100, 110)), (2, price(12, 10, 12))],
            None,
        ),
        day(
            20_260_103,
            &[(1, price(110, 110, 110)), (2, price(12, 12, 12))],
            None,
        ),
    ];
    let (replay, closed) = play(free(), &days);
    assert_eq!(closed[0].after, 1_000 * MILLION);
    assert_eq!(closed[1].after, (1_000 + 50 - 100) * MILLION);
    assert_eq!(closed[2].after, closed[1].after);
    assert_eq!(replay.traded(), 1_000 * u128::from(MILLION));
}

#[test]
fn every_dollar_is_a_booking_and_the_margin_is_held() {
    let mut first = price(100, 100, 100);
    let days = [
        day(20_260_101, &[(1, first)], Some(&[(1, HALF)])),
        day(
            20_260_102,
            &[(1, {
                first.funding = 1_000_000;
                first
            })],
            None,
        ),
    ];
    let (replay, closed) = play(
        Terms {
            fee: 1_000,
            ..free()
        },
        &days,
    );
    // Fifty cents to trade five hundred dollars, fifty cents of funding.
    assert_eq!(closed[1].after, 999 * MILLION);
    assert_eq!((replay.fees(), replay.funding()), (500_000, -500_000));
    assert_eq!(replay.unpaid(), 0);
    let open = replay.book().open_reservations();
    let margin: Vec<_> = open.iter().map(|t| (t.code, t.amount)).collect();
    assert_eq!(margin, [(code::MARGIN, 25 * u128::from(MILLION))]);
}

#[test]
fn an_account_that_lost_everything_does_not_come_back() {
    // Short all of it in a coin that trebles, and then falls to nothing.
    let days = [
        day(20_260_101, &[(1, price(1, 1, 1))], Some(&[(1, -1_000_000)])),
        day(20_260_102, &[(1, price(3, 1, 3))], None),
        day(20_260_103, &[(1, price(3, 1, 1))], Some(&[(1, -1_000_000)])),
    ];
    let (replay, closed) = play(free(), &days);
    assert!(closed[1].ruined && !closed[2].ruined);
    assert_eq!((closed[1].after, closed[2].after), (0, 0));
    assert_eq!(closed[1].least, -1_000 * i128::from(MILLION));
    // It had one thousand and lost two. The second is owed, and said.
    assert_eq!(replay.unpaid(), 1_000 * u128::from(MILLION));
    assert_eq!(replay.book().open_reservations().len(), 0);
}

#[test]
fn the_book_has_the_last_word_on_the_margin() {
    // Short all of it at 100. At 190 there is 100 left of 1000 and 95 is
    // asked for; at 191 there is 90 and 95.5 is.
    for (close, lives) in [(190, true), (191, false)] {
        let days = [
            day(
                20_260_101,
                &[(1, price(100, 100, 100))],
                Some(&[(1, -1_000_000)]),
            ),
            day(20_260_102, &[(1, price(close, 100, close))], None),
        ];
        let (replay, closed) = play(free(), &days);
        assert_eq!(closed[1].ruined, !lives, "{close}");
        assert_eq!(closed[1].after, (2_000 - 10 * close) * MILLION);
        assert_eq!(replay.book().open_reservations().len(), usize::from(lives));
    }
}

#[test]
fn trading_does_not_get_round_the_margin_of_what_was_held() {
    // Three in a hundred are left of a short, and five are asked for. That
    // the same day wants something smaller, or nothing, does not help.
    for wants in [None, Some(&[(1, -1_000_000)][..]), Some(&[])] {
        let days = [
            day(
                20_260_101,
                &[(1, price(100, 100, 100))],
                Some(&[(1, -1_000_000)]),
            ),
            day(20_260_102, &[(1, price(197, 100, 197))], wants),
        ];
        let (_, closed) = play(free(), &days);
        assert!(closed[1].ruined, "{wants:?}");
    }
}

#[test]
fn an_account_worth_more_than_there_is_is_refused_and_not_made_up() {
    let all = |date, close, wants| day(date, &[(1, price(close, 1, close))], wants);
    let mut replay = Replay::new(Terms {
        purse: 1_000_000_000 * MILLION,
        margin: 0,
        ..free()
    });
    replay
        .day(&all(20_260_101, 1, Some(&[(1, 100_000_000)])))
        .unwrap();
    replay.day(&all(20_260_102, 10, None)).unwrap();
    let was = replay.book().digest();
    assert_eq!(
        replay.day(&all(20_260_103, 9_000, None)),
        Err(DayError::TooMuch)
    );
    assert_eq!(replay.book().digest(), was);
}

#[test]
fn a_refused_day_takes_nothing_out_of_the_account() {
    let mut replay = Replay::new(Terms {
        purse: 1_000_000_000 * MILLION,
        margin: 0,
        ..free()
    });
    let one = price(1, 1, 1);
    let both = Some(&[(1, 50_000_000), (2, 1_000_000)][..]);
    let begun = day(20_260_101, &[(1, one), (2, one)], both);
    replay.day(&begun).unwrap();
    // Too much, and without the second contract, which is still held after.
    let wrong = day(20_260_102, &[(1, price(900, 1, 900))], None);
    assert_eq!(replay.day(&wrong), Err(DayError::TooMuch));
    let right = day(20_260_102, &[(1, one), (2, price(2, 1, 2))], None);
    assert_eq!(replay.day(&right).unwrap().after, 2_000_000_000 * MILLION);
}

#[test]
fn the_worst_moment_counts_only_if_asked_for() {
    let days = [
        day(20_260_101, &[(1, price(1, 1, 1))], Some(&[(1, -1_000_000)])),
        day(20_260_102, &[(1, price(4, 1, 1))], None),
    ];
    let (_, calm) = play(free(), &days);
    assert!(!calm[1].ruined && calm[1].after == 1_000 * MILLION);
    assert_eq!(calm[1].least, -2_000 * i128::from(MILLION));
    let (_, worst) = play(
        Terms {
            worst: true,
            ..free()
        },
        &days,
    );
    assert!(worst[1].ruined && worst[1].after == 0);
}

#[test]
fn an_account_closed_at_the_worst_moment_pays_its_fee_there() {
    let terms = Terms {
        fee: 10_000,
        worst: true,
        ..free()
    };
    let days = [
        day(
            20_260_101,
            &[(1, price(100, 100, 100))],
            Some(&[(1, -1_000_000)]),
        ),
        day(20_260_102, &[(1, price(193, 1, 1))], None),
    ];
    let (_, closed) = play(terms, &days);
    // 990 after the first fee, 930 lost at the top, and a hundredth of the
    // 1,930 it takes to buy back. The close at 1 is not what it paid.
    assert!(closed[1].ruined);
    assert_eq!(closed[1].after, 40_700_000);
}

#[test]
fn a_contract_that_ended_is_given_up_at_its_last_price() {
    let days = [
        day(20_260_101, &[(1, price(100, 100, 100))], Some(&[(1, HALF)])),
        day(20_260_102, &[], None),
        day(20_260_103, &[(1, price(900, 100, 900))], None),
    ];
    let (_, closed) = play(
        Terms {
            fee: 1_000,
            ..free()
        },
        &days,
    );
    assert_eq!(closed[2].after, 999 * MILLION);
}

#[test]
fn a_day_that_cannot_have_happened_changes_nothing() {
    let one = [(1, price(100, 100, 100))];
    let mut replay = Replay::new(free());
    let held = day(20_260_102, &one, Some(&[(1, HALF)]));
    replay.day(&held).unwrap();
    let (before, was) = (replay.book().digest(), replay.commands().len());
    let slip = price(200_000, 100, 200_000);
    for (bad, error) in [
        (day(20_260_102, &one, None), DayError::Backwards),
        (
            day(20_260_103, &[(1, price(100, 100, 101))], None),
            DayError::Price(1),
        ),
        (
            day(20_260_103, &[(1, price(100, 0, 100))], None),
            DayError::Price(1),
        ),
        (day(20_260_103, &[(1, slip)], None), DayError::Price(1)),
        (day(20_260_103, &one, Some(&[(2, HALF)])), DayError::Want(2)),
        (
            day(20_260_103, &one, Some(&[(1, 100_000_001)])),
            DayError::Want(1),
        ),
    ] {
        assert_eq!(replay.day(&bad), Err(error));
    }
    assert_eq!(
        (replay.book().digest(), replay.commands().len()),
        (before, was)
    );
}

proptest! {
    /// Money is neither made nor lost by the program: what the account has
    /// is what it began with and what the venue and the fees took or gave.
    /// Nothing it did depends on a day that had not come, and its commands
    /// give the same book again.
    #[test]
    fn nothing_is_made_up_and_nothing_is_foreseen(
        moves in prop::collection::vec((prop::collection::vec((1_u64..4_000, 0_u64..500, 0_u64..500, -2_000_000_i64..2_000_000), 3), prop::option::of(prop::collection::vec(-1_500_000_i64..1_500_000, 3))), 2..12),
        worst: bool,
    ) {
        let days: Vec<Day> = (20_260_101_u32..).zip(&moves).map(|(date, (prices, wants))| Day {
            date,
            prices: (1..).zip(prices).map(|(c, (close, up, down, funding))| {
                let close = (close + 1_000) * 1_000_000;
                (c, Price { high: close + up * 1_000_000, low: close - down * 1_000_000, close, funding: *funding })
            }).collect(),
            wants: wants.as_ref().map(|w| (1..).zip(w.iter().copied()).collect::<BTreeMap<_, _>>()),
        }).collect();
        let terms = Terms { worst, ..Terms::default() };
        let (replay, closed) = play(terms, &days);
        let of = |id| replay.book().account(AccountId(id)).unwrap().credit_balance();
        prop_assert_eq!(of(1) + of(2) + of(3), i128::from(terms.purse));
        prop_assert_eq!(of(3).unsigned_abs(), replay.fees());
        for pair in closed.windows(2) {
            prop_assert_eq!(pair[0].after, pair[1].before);
        }
        for d in &closed {
            prop_assert!(d.least <= i128::from(d.before) || d.after >= d.before);
        }
        let half = days.len() / 2;
        prop_assert_eq!(&play(terms, &days[..half]).1[..], &closed[..half]);
        let mut again = Book::new();
        for c in replay.commands() {
            again.execute(c);
        }
        prop_assert_eq!(again.digest(), replay.book().digest());
    }
}
