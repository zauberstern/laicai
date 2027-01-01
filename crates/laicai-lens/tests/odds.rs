//! Prices that contradict each other, against every order there could be.

use laicai_lens::odds::{
    Contradiction, Level, ONE, Order, Quote, Says, Unfit, WON, contradicting, least_gain,
};
use proptest::prelude::*;

/// Quotes in hundredths.
fn quote(bids: &[(u32, u64)], asks: &[(u32, u64)]) -> Quote {
    let levels = |of: &[(u32, u64)]| {
        let of = of.iter().map(|(price, units)| Level {
            price: price * (ONE / 100),
            units: *units,
        });
        of.collect()
    };
    Quote {
        bids: levels(bids),
        asks: levels(asks),
    }
}

/// So many hundredths of what a bet pays.
fn cents(n: i128) -> i128 {
    n * WON.cast_signed() / 100
}

/// Every way the bets can end that a statement allows.
fn ends(bets: u32, says: &[Says]) -> Vec<Vec<bool>> {
    let all = (0..1_u32 << bets).map(|n| (0..bets).map(|b| n >> b & 1 == 1).collect());
    let all = all.filter(|won: &Vec<bool>| {
        let count = |of: &[u32]| of.iter().filter(|b| won[**b as usize]).count();
        says.iter().all(|one| match one {
            Says::ExactlyOne(of) => count(of) == 1,
            Says::AtMostOne(of) => count(of) <= 1,
            Says::AtLeastOne(of) => count(of) >= 1,
            Says::If(this, that) => !won[*this as usize] || won[*that as usize],
        })
    });
    all.collect()
}

/// What orders come to when it ended so.
fn comes_to(orders: &[Order], won: &[bool]) -> i128 {
    let each = orders.iter().map(|o| {
        let paid = if won[o.bet as usize] {
            i128::from(o.units) * WON.cast_signed()
        } else {
            0
        };
        let money = o.money.cast_signed();
        if o.buy { paid - money } else { money - paid }
    });
    each.sum()
}

/// What so much of a book costs or brings, the best first, or that it is not
/// there.
fn trade(bet: u32, buy: bool, units: u64, quote: &Quote, fee: u32) -> Option<Order> {
    let (mut left, mut money, mut limit) = (units, 0_u128, 0);
    let part = if buy {
        1_000_000 + fee
    } else {
        1_000_000 - fee
    };
    for level in if buy { &quote.asks } else { &quote.bids } {
        let some = left.min(level.units);
        if some > 0 {
            money += u128::from(some) * u128::from(level.price) * u128::from(part);
            limit = level.price;
        }
        left -= some;
    }
    (left == 0).then_some(Order {
        bet,
        buy,
        units,
        limit,
        money,
    })
}

/// The most that is sure, by trying to buy or sell up to three of each bet.
fn tried(quotes: &[Quote], ends: &[Vec<bool>], fee: u32) -> i128 {
    let mut best = 0;
    let mut open: Vec<Vec<Order>> = vec![Vec::new()];
    for (bet, quote) in (0..).zip(quotes) {
        let mut next = Vec::new();
        for so_far in &open {
            next.push(so_far.clone());
            for (buy, units) in [true, false]
                .into_iter()
                .flat_map(|b| (1..4).map(move |u| (b, u)))
            {
                next.extend(trade(bet, buy, units, quote, fee).map(|order| {
                    let mut more = so_far.clone();
                    more.push(order);
                    more
                }));
            }
        }
        open = next;
    }
    for orders in open {
        let least = ends.iter().map(|won| comes_to(&orders, won)).min();
        best = best.max(least.unwrap_or(0));
    }
    best
}

/// Up to three waiting on each side, no more than three units in all, and
/// nobody in a book who would trade with another there.
fn a_book() -> impl Strategy<Value = Quote> {
    let side = || prop::collection::btree_map(1..100_u32, 1..3_u64, 0..3);
    (side(), side(), 1..100_u32).prop_map(|(bids, asks, middle)| {
        let short = |of: Vec<(u32, u64)>| {
            let mut room = 3;
            let fit = of.into_iter().map_while(move |(price, units)| {
                let units = units.min(room);
                room -= units;
                (units > 0).then_some((price, units))
            });
            fit.collect::<Vec<_>>()
        };
        let bids = bids.into_iter().rev().filter(|b| b.0 < middle).collect();
        let asks = asks.into_iter().filter(|a| a.0 >= middle).collect();
        quote(&short(bids), &short(asks))
    })
}

fn a_statement(bets: u32) -> impl Strategy<Value = Says> {
    let some = prop::sample::subsequence((0..bets).collect::<Vec<_>>(), 1..=bets as usize);
    (0..4_u8, some.prop_shuffle()).prop_map(|(kind, of)| match kind {
        0 => Says::ExactlyOne(of),
        1 => Says::AtMostOne(of),
        2 => Says::AtLeastOne(of),
        _ if of.len() > 1 => Says::If(of[0], of[1]),
        _ => Says::AtMostOne(of),
    })
}

/// Holds an answer against every way it can end.
fn holds(found: &Contradiction, quotes: &[Quote], says: &[Says], fee: u32) {
    let by: Vec<Says> = found.says.iter().map(|at| says[*at].clone()).collect();
    let bets = u32::try_from(quotes.len()).unwrap();
    let least = ends(bets, &by)
        .iter()
        .map(|won| comes_to(&found.orders, won))
        .min();
    assert_eq!(least, Some(found.gain.cast_signed()), "{found:?}");
    assert!(found.gain > 0);
    for order in &found.orders {
        let book = &quotes[order.bet as usize];
        assert_eq!(
            trade(order.bet, order.buy, order.units, book, fee),
            Some(*order)
        );
    }
}

proptest! {
    #[test]
    fn what_one_statement_contradicts_is_found_to_the_last_unit(
        (quotes, says) in (1..4_u32).prop_flat_map(|bets| {
            (prop::collection::vec(a_book(), bets as usize), a_statement(bets))
        }),
        fee in prop::sample::select(vec![0_u32, 10_000]),
    ) {
        let bets = u32::try_from(quotes.len()).unwrap();
        let says = [says];
        let found = contradicting(&quotes, &says, fee).unwrap();
        for one in &found {
            holds(one, &quotes, &says, fee);
        }
        let best = found.first().map_or(0, |f| f.gain.cast_signed());
        prop_assert_eq!(best, tried(&quotes, &ends(bets, &says), fee), "{:?}", says);
    }

    #[test]
    fn a_chain_of_ifs_is_as_good_as_saying_it_at_once(
        quotes in prop::collection::vec(a_book(), 4), order in Just(vec![0_u32, 1, 2, 3]).prop_shuffle(),
    ) {
        let chain: Vec<Says> = order.windows(2).map(|w| Says::If(w[0], w[1])).collect();
        let found = contradicting(&quotes, &chain, 0).unwrap();
        for one in &found {
            holds(one, &quotes, &chain, 0);
        }
        // One pair alone, of all there are, gains no more than what is found.
        for (at, this) in order.iter().enumerate() {
            for that in &order[at + 1..] {
                let alone = contradicting(&quotes, &[Says::If(*this, *that)], 0).unwrap();
                let alone = alone.first().map_or(0, |f| f.gain);
                let ours = found.iter().filter(|f| f.orders[0].bet == *this).map(|f| f.gain);
                prop_assert!(ours.max().unwrap_or(0) >= alone);
            }
        }
    }

    #[test]
    fn what_orders_gain_at_the_least_is_worked_out_without_trying_every_end(
        one in a_statement(4), second in a_statement(4),
        orders in prop::collection::vec((0..4_u32, any::<bool>(), 1..5_u64, 0..400_u128), 0..6),
    ) {
        let orders: Vec<Order> = orders.into_iter().map(|(bet, buy, units, money)| Order {
            bet, buy, units, limit: 1, money: money * WON / 100,
        }).collect();
        let least = |says: &[Says]| ends(4, says).iter().map(|won| comes_to(&orders, won)).min();
        prop_assert_eq!(least_gain(&[&one], &orders), least(std::slice::from_ref(&one)));
        // Two make a chain or nothing.
        match (&one, &second) {
            (Says::If(a, b), Says::If(c, d)) if b == c && a != d => {
                let both = [Says::If(*a, *b), second.clone()];
                prop_assert_eq!(least_gain(&[&one, &second], &orders), least(&both));
            }
            _ => prop_assert_eq!(least_gain(&[&one, &second], &orders), None),
        }
    }
}

#[test]
fn three_teams_of_which_one_wins() {
    let teams = [
        quote(&[(28, 10)], &[(30, 5), (32, 10)]),
        quote(&[(29, 10)], &[(31, 10)]),
        quote(&[(30, 10)], &[(35, 10), (99, 10)]),
    ];
    let found = contradicting(&teams, &[Says::ExactlyOne(vec![0, 1, 2])], 0).unwrap();
    // Five for 0.96, five more for 0.98.
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].gain.cast_signed(), cents(5 * 4 + 5 * 2));
    let limits: Vec<u32> = found[0]
        .orders
        .iter()
        .map(|o| o.limit / (ONE / 100))
        .collect();
    assert_eq!(limits, [32, 31, 35]);
    // A fee of three in a hundred leaves a little of the first five only.
    let found = contradicting(&teams, &[Says::ExactlyOne(vec![0, 1, 2])], 30_000).unwrap();
    assert_eq!(
        found[0].gain.cast_signed(),
        cents(5 * 100) - cents(5 * 96) * 103 / 100
    );
    // If none of them may win, there is nothing in it.
    let found = contradicting(&teams, &[Says::AtMostOne(vec![0, 1, 2])], 0).unwrap();
    assert_eq!(found, []);
}

#[test]
fn what_is_said_twice_counts_once() {
    let quotes = [
        quote(&[(50, 10)], &[]),
        quote(&[(50, 10)], &[]),
        quote(&[(10, 10)], &[]),
    ];
    let one = Says::ExactlyOne(vec![0, 1, 2]);
    let again = Says::ExactlyOne(vec![2, 0, 1]);
    let found = contradicting(&quotes, &[one, again], 0).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].says, [0]);
    // Another kind says something else.
    let kinds = [
        Says::AtMostOne(vec![0, 1, 2]),
        Says::ExactlyOne(vec![0, 1, 2]),
    ];
    assert_eq!(contradicting(&quotes, &kinds, 0).unwrap().len(), 2);
}

#[test]
fn every_if_that_is_contradicted_is_shown_by_itself() {
    // Whoever wins by three wins, and whoever wins by three wins by two.
    let quotes = [
        quote(&[(50, 10)], &[]),
        quote(&[], &[(40, 10)]),
        quote(&[], &[(45, 10)]),
        quote(&[], &[(10, 10)]),
    ];
    let says = [
        Says::If(0, 1),
        Says::If(0, 2),
        Says::If(2, 3),
        Says::If(3, 0),
    ];
    let found = contradicting(&quotes, &says, 0).unwrap();
    let by: Vec<(&[usize], i128)> = found
        .iter()
        .map(|f| (&f.says[..], f.gain.cast_signed()))
        .collect();
    let gains = [
        (&[1, 2][..], cents(400)),
        (&[0], cents(100)),
        (&[1], cents(50)),
    ];
    assert_eq!(by, gains);
}

#[test]
fn a_question_that_is_none_is_refused() {
    let good = quote(&[(20, 1), (10, 1)], &[(30, 1), (40, 1)]);
    let two = [good.clone(), good.clone()];
    let ask = |quotes: &[Quote], says: Says, fee| contradicting(quotes, &[says], fee);
    for says in [
        Says::ExactlyOne(vec![]),
        Says::AtMostOne(vec![0, 2]),
        Says::AtLeastOne(vec![1, 0, 1]),
        Says::If(1, 1),
        Says::If(0, 2),
    ] {
        assert_eq!(ask(&two, says, 0), Err(Unfit::Says(0)));
    }
    let whole = Says::If(0, 1);
    assert_eq!(ask(&two, whole.clone(), 1_000_001), Err(Unfit::TooMuch));
    assert_eq!(ask(&two, whole.clone(), 1_000_000), Ok(vec![]));
    for bad in [
        quote(&[(10, 1), (20, 1)], &[]),
        quote(&[], &[(40, 1), (30, 1)]),
        quote(&[(10, 0)], &[]),
        quote(&[(0, 1)], &[]),
        quote(&[], &[(101, 1)]),
    ] {
        assert_eq!(
            ask(&[good.clone(), bad], whole.clone(), 0),
            Err(Unfit::Quote(1))
        );
    }
    let much = quote(&[(20, u64::MAX / 2)], &[(30, 1)]);
    assert_eq!(ask(&[good, much], whole, 0), Err(Unfit::TooMuch));
}
