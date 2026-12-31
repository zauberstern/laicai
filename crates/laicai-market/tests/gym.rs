//! The training ground: recorded days, and agents among their orders.

use std::collections::BTreeMap;

use laicai_market::Side;
use laicai_market::gym::measure::{self, Did, Event, measure};
use laicai_market::gym::rebuild::{Guess, Row, RowsError, Says, Source, read, rebuild};
use laicai_market::gym::{
    ACTION, Act, Day, DayError, Fee, Game, GameError, Hall, Listing, Moved, Pace, Reacts, Rules,
    Start, fields,
};
use proptest::prelude::*;

const NOTHING: [i64; ACTION] = [0; ACTION];

fn rest(at: u32, slot: u32, side: Side, price: u32, quantity: u32) -> Moved {
    let act = Act::Rest {
        slot,
        side,
        price,
        quantity,
    };
    Moved { at, act }
}

fn take(at: u32, side: Side, price: u32, quantity: u32) -> Moved {
    let act = Act::Take {
        side,
        price,
        quantity,
    };
    Moved { at, act }
}

fn gone(at: u32, slot: u32) -> Moved {
    let act = Act::Gone { slot };
    Moved { at, act }
}

fn day_of(acts: Vec<Moved>) -> Day {
    let slots = acts.iter().map(|m| match m.act {
        Act::Rest { slot, .. } | Act::Gone { slot } => slot + 1,
        Act::Take { .. } | Act::Heard { .. } => 0,
    });
    let listing = Listing {
        name: 7,
        base: 1_000_000,
        opens: 100,
        closes: 100_000,
        slots: slots.max().unwrap_or(0),
        acts,
    };
    Day::new(1000, 10, vec![listing]).unwrap()
}

/// 500 bid for 300 in two orders, 490 for 50; 520 offered for 200, 530 for
/// 80. Then, in the second second, things happen.
fn quiet_day() -> Day {
    day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Buy, 500, 200),
        rest(2, 2, Side::Buy, 490, 50),
        rest(3, 3, Side::Sell, 520, 200),
        rest(4, 4, Side::Sell, 530, 80),
        gone(1500, 0),
        take(2500, Side::Sell, 500, 250),
        gone(2500, 1),
        rest(3500, 1, Side::Buy, 500, 10),
    ])
}

fn rules(steps: u32) -> Rules {
    Rules {
        agents: 1,
        pace: Pace::Millis(1000),
        steps,
        depth: 3,
        hold: 1000,
        fee: Fee {
            taker: 70_000,
            maker: 0,
            curved: true,
        },
        reacts: None,
    }
}

fn start(at: u32, goals: Vec<i64>) -> Start {
    Start {
        listing: 0,
        at,
        seed: 1,
        goals,
    }
}

fn seen(day: &Day, game: &Game, agent: usize, name: &str) -> i64 {
    let mut out = Vec::new();
    game.see(day, &mut out);
    let names = fields(game.rules().depth);
    let column = names.iter().position(|n| n == name).unwrap();
    out[agent * names.len() + column]
}

fn levels<'a>(orders: impl Iterator<Item = &'a laicai_market::Order>) -> BTreeMap<u64, u64> {
    let mut levels = BTreeMap::new();
    for o in orders {
        *levels.entry(o.price).or_default() += o.quantity;
    }
    levels
}

/// Who waits, without the numbers the book gave them.
fn queue(orders: &laicai_market::Orders) -> Vec<(u64, Side, u64, u64)> {
    [Side::Buy, Side::Sell]
        .into_iter()
        .flat_map(|side| orders.waiting(side))
        .map(|o| (o.party, o.side, o.price, o.quantity))
        .collect()
}

#[test]
fn an_agent_waits_its_turn_and_is_told_how_long() {
    let day = quiet_day();
    let mut game = Game::new(&day, rules(4), start(1000, vec![0])).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid0_size"), 300);
    // 40 at the best bid, behind 300.
    game.step(&day, &[0, 40, 0, 0, 0]).unwrap();
    // The first order ahead, of 100, was cancelled in that second.
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 200);
    assert_eq!(seen(&day, &game, 0, "bid_price"), 500);
    // 250 are sold into the bid: 200 to the one ahead and 40 to the agent.
    // The last 10 find nobody at that price.
    game.step(&day, &[0, 40, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bought"), 40);
    assert_eq!(seen(&day, &game, 0, "position"), 40);
    assert_eq!(seen(&day, &game, 0, "all_sold"), 240);
    assert_eq!(seen(&day, &game, 0, "bid_left"), 0);
    assert_eq!(seen(&day, &game, 0, "cash"), -40 * 500);
    assert_eq!(seen(&day, &game, 0, "fees"), 0, "waiting costs nothing");
    game.check().unwrap();
}

#[test]
fn an_order_left_where_it_is_keeps_its_place_and_one_that_moves_loses_it() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 520, 100),
        rest(1200, 2, Side::Buy, 500, 70),
    ]);
    let mut game = Game::new(&day, rules(9), start(1000, vec![0])).unwrap();
    game.step(&day, &[0, 40, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 100);
    // More of it: what was there stays, the rest goes to the back.
    game.step(&day, &[0, 60, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 100);
    assert_eq!(seen(&day, &game, 0, "bid_left"), 60);
    // Less of it: the back goes.
    game.step(&day, &[0, 40, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 100);
    assert_eq!(seen(&day, &game, 0, "bid_left"), 40);
    // Away and back again: behind the one that came meanwhile.
    game.step(&day, &[-1, 40, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 490);
    game.step(&day, &[0, 40, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 170);
}

#[test]
fn prices_are_counted_from_the_best_of_the_others() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 520, 100),
    ]);
    let mut game = Game::new(&day, rules(9), start(1000, vec![0])).unwrap();
    game.step(&day, &[1, 10, 0, 10, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 510);
    assert_eq!(seen(&day, &game, 0, "ask_price"), 520);
    // The same again is the same price, not one better than its own.
    game.step(&day, &[1, 10, 0, 10, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 510);
    // Far too good, and not to trade: one tick from the other side.
    game.step(&day, &[50, 10, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 510);
    assert_eq!(seen(&day, &game, 0, "bought"), 0);
    // Far behind: never below the first tick.
    game.step(&day, &[-500, 10, -500, 10, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 10);
    assert_eq!(seen(&day, &game, 0, "ask_price"), 990);
    game.check().unwrap();
}

#[test]
fn an_agent_that_moves_up_does_not_meet_its_own_order() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 400, 100),
        rest(1, 1, Side::Sell, 600, 100),
    ]);
    let mut game = Game::new(&day, rules(9), start(1000, vec![0])).unwrap();
    // Offers at 500, far inside; then bids at 550 and offers at 590.
    game.step(&day, &[0, 0, 10, 10, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "ask_price"), 500);
    game.step(&day, &[15, 10, 1, 10, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid_price"), 550);
    assert_eq!(seen(&day, &game, 0, "bid_left"), 10);
    assert_eq!(seen(&day, &game, 0, "ask_price"), 590);
}

#[test]
fn a_taker_pays_the_price_and_the_fee_and_both_are_in_the_book() {
    let day = quiet_day();
    let mut game = Game::new(&day, rules(3), start(1000, vec![0])).unwrap();
    // Up to 530: 200 at 520 and 50 at 530.
    game.step(&day, &[3, 250, 0, 0, 1]).unwrap();
    let paid = 200 * 520 + 50 * 530;
    // 7% of size x price x (1 - price), each trade rounded up.
    let fee = (200 * 520 * 480 * 70_000_i64 + 999_999_999) / 1_000_000_000
        + (50 * 530 * 470 * 70_000_i64 + 999_999_999) / 1_000_000_000;
    assert_eq!(seen(&day, &game, 0, "bought"), 250);
    assert_eq!(seen(&day, &game, 0, "fees"), fee);
    assert_eq!(seen(&day, &game, 0, "cash"), -paid - fee);
    // The middle is now between 500 and 530.
    assert_eq!(seen(&day, &game, 0, "middle"), 1030);
    assert_eq!(
        seen(&day, &game, 0, "worth"),
        2 * (-paid - fee) + 250 * 1030
    );
    // Selling some of it again is told as sold and not as bought.
    game.step(&day, &[0, 0, 3, 100, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bought"), 0);
    assert_eq!(seen(&day, &game, 0, "sold"), 100);
    assert_eq!(seen(&day, &game, 0, "position"), 150);
    game.check().unwrap();
}

#[test]
fn a_flat_fee_is_a_part_of_what_is_paid_and_a_maker_can_owe_one() {
    let day = quiet_day();
    let flat = Rules {
        fee: Fee {
            taker: 1000,
            maker: 500,
            curved: false,
        },
        ..rules(3)
    };
    let mut game = Game::new(&day, flat, start(1000, vec![0])).unwrap();
    game.step(&day, &[2, 10, 0, 0, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "fees"), 6, "5.2 rounded up");
    // Waits at the new best bid and is sold 30 there in the second after.
    game.step(&day, &[1, 30, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bought"), 30);
    assert_eq!(seen(&day, &game, 0, "fees"), 6 + 8, "7.65 rounded up");
    game.check().unwrap();
}

#[test]
fn at_the_end_everything_is_closed_in_the_book_and_the_score_is_cash() {
    let day = quiet_day();
    let mut game = Game::new(&day, rules(2), start(1000, vec![-60])).unwrap();
    assert_eq!(seen(&day, &game, 0, "worth"), 0);
    game.step(&day, &NOTHING).unwrap();
    assert!(!game.over());
    game.step(&day, &[-1, 30, -1, 30, 0]).unwrap();
    assert!(game.over());
    assert_eq!(seen(&day, &game, 0, "left"), 0);
    // After the seller's 250, what is left of the bids is 50 at 490. That
    // is what there is to sell to; 10 are left over and worth nothing.
    assert_eq!(seen(&day, &game, 0, "position"), -50);
    assert_eq!(seen(&day, &game, 0, "bid_left"), 0);
    assert_eq!(seen(&day, &game, 0, "ask_left"), 0);
    let fee = seen(&day, &game, 0, "fees");
    assert!(fee > 0);
    let cash = 50 * 490 - fee;
    assert_eq!(seen(&day, &game, 0, "cash"), cash);
    // Against selling all 60 at the first middle price, 510.
    assert_eq!(game.scores(), vec![2 * cash - 60 * 1020]);
    game.check().unwrap();
    assert_eq!(game.step(&day, &NOTHING), Err(GameError::Over));
}

#[test]
fn what_could_not_be_bought_costs_the_most_there_is() {
    let day = quiet_day();
    let mut game = Game::new(&day, rules(1), start(1000, vec![300])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(
        seen(&day, &game, 0, "position"),
        280,
        "all that was offered"
    );
    let cash = seen(&day, &game, 0, "cash");
    assert_eq!(game.scores(), vec![2 * cash - 20 * 2000 + 300 * 1020]);

    // A flat fee is owed at the top price too: 7 in 100 of 1000 for 20.
    let flat = Rules {
        fee: Fee {
            taker: 70_000,
            maker: 0,
            curved: false,
        },
        ..rules(1)
    };
    let mut game = Game::new(&day, flat, start(1000, vec![300])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    let cash = seen(&day, &game, 0, "cash");
    assert_eq!(game.scores(), vec![2 * cash - 20 * 2140 + 300 * 1020]);
}

#[test]
fn an_agent_holds_no_more_than_the_rules_let_it() {
    let day = quiet_day();
    let tight = Rules {
        hold: 30,
        ..rules(3)
    };
    let mut game = Game::new(&day, tight, start(1000, vec![0])).unwrap();
    game.step(&day, &[5, 500, 0, 0, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), 30);
    game.step(&day, &[5, 500, 5, 500, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), -30);
    // With a goal, it may go as far beyond the goal as beyond nothing.
    let mut game = Game::new(&day, tight, start(1000, vec![100])).unwrap();
    game.step(&day, &[5, 500, 0, 0, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), 130);
    assert_eq!(seen(&day, &game, 0, "refused"), 0);
}

#[test]
fn when_an_agent_was_met_first_the_order_it_stood_before_still_goes() {
    // The record: 100 wait at 500, somebody sells 100 there, they are gone.
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 520, 100),
        take(1500, Side::Sell, 500, 100),
        gone(1500, 0),
    ]);
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    game.step(&day, &[1, 100, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bought"), 100);
    assert_eq!(seen(&day, &game, 0, "bid0_price"), 0, "nobody bids now");
}

#[test]
fn a_step_can_be_a_number_of_acts() {
    let day = quiet_day();
    let paced = Rules {
        pace: Pace::Acts(2),
        ..rules(2)
    };
    let mut game = Game::new(&day, paced, start(1000, vec![0])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "all_sold"), 200);
    assert_eq!(seen(&day, &game, 0, "closes_in"), 100_000 - 2500);
}

#[test]
fn an_agent_that_has_lost_money_may_still_go_as_far_as_the_rules_say() {
    // It buys all it may at 950 and has to sell it at 50, again and again.
    // Each round costs more than nine tenths of what its largest position
    // is worth at the cap.
    let acts = (0..4u32)
        .flat_map(|i| {
            let (at, slot) = (100 + 2000 * i, 2 * i);
            [
                rest(at, slot, Side::Sell, 950, 100),
                gone(at + 500, slot),
                rest(at + 1000, slot + 1, Side::Buy, 50, 200),
                gone(at + 1500, slot + 1),
            ]
        })
        .collect();
    let day = day_of(acts);
    let own = Rules {
        hold: 100,
        ..rules(8)
    };
    let mut game = Game::new(&day, own, start(200, vec![0])).unwrap();
    let mut held = Vec::new();
    for step in 0..8 {
        // Offers wait at 200, 2200 and so on; bids a second later.
        let to = if step % 2 == 0 {
            [5, 100, 0, 0, 1]
        } else {
            [0, 0, 5, 200, 1]
        };
        game.step(&day, &to).unwrap();
        held.push(seen(&day, &game, 0, "position"));
    }
    assert_eq!(held[0], 100);
    assert!(held[1..7].contains(&-100), "{held:?}");
    assert!(seen(&day, &game, 0, "cash") < -100 * 1000, "{held:?}");
    assert_eq!(seen(&day, &game, 0, "refused"), 0);
}

#[test]
fn an_agents_two_orders_give_way_to_each_other_alike() {
    let day = quiet_day();
    let quotes = |game: &Game| ["bid_price", "ask_price"].map(|name| seen(&day, game, 0, name));
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    // 500 and 520: one better each would be 510 twice, and neither is there.
    game.step(&day, &[1, 10, 1, 10, 0]).unwrap();
    assert_eq!(quotes(&game), [500, 520]);
    assert_eq!(seen(&day, &game, 0, "refused"), 0);
    // One side alone has nothing to give way to.
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    game.step(&day, &[1, 10, 0, 10, 0]).unwrap();
    assert_eq!(quotes(&game), [510, 520]);

    // A wide spread, and two orders far past each other.
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 20, 100),
        rest(0, 1, Side::Sell, 100, 100),
    ]);
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    game.step(&day, &[6, 10, 6, 10, 0]).unwrap();
    // 80 and 40 are three steps of two too close: 60 and 60 would meet.
    assert_eq!(quotes(&game), [50, 70]);
}

#[test]
fn a_recorded_order_meets_as_many_as_it_met() {
    // More orders than one order may meet, and one taker of them all.
    let many = 1500u32;
    let mut acts: Vec<Moved> = (0..many)
        .map(|slot| rest(0, slot, Side::Buy, 500, 1))
        .collect();
    acts.push(take(2500, Side::Sell, 500, many));
    let day = day_of(acts);
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid0_size"), 1500);
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "all_sold"), 1500);
    assert_eq!(seen(&day, &game, 0, "bid0_size"), 0);
}

#[test]
fn what_is_left_of_a_recorded_order_that_met_very_many_still_waits() {
    let mut acts: Vec<Moved> = (0..1001)
        .map(|slot| rest(0, slot, Side::Sell, 500, 1))
        .collect();
    acts.push(rest(1500, 1001, Side::Buy, 500, 5000));
    acts.push(gone(2500, 1001));
    let day = day_of(acts);
    let mut game = Game::new(&day, rules(2), start(1000, vec![0])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid0_size"), 3999);
    assert_eq!(seen(&day, &game, 0, "ask0_size"), 0);
    let tape = day.tape(0, 2000).unwrap();
    let sizes = |orders: &laicai_market::Orders| levels(orders.waiting(Side::Buy));
    assert_eq!(sizes(game.venue().orders()), sizes(&tape.orders));
    // And it goes when the recording says it went.
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "bid0_size"), 0);
}

#[test]
fn a_game_that_cannot_be_is_not_opened() {
    let day = quiet_day();
    let none = |r: Rules, s: Start| Game::new(&day, r, s).unwrap_err();
    let good = rules(2);
    for bad in [
        Rules { agents: 0, ..good },
        Rules { steps: 0, ..good },
        Rules { depth: 0, ..good },
        Rules {
            pace: Pace::Millis(0),
            ..good
        },
        Rules {
            fee: Fee {
                taker: 1_000_001,
                ..good.fee
            },
            ..good
        },
    ] {
        assert_eq!(none(bad, start(1000, vec![0])), GameError::Rules);
    }
    assert_eq!(none(good, start(1000, vec![])), GameError::Start);
    assert_eq!(none(good, start(1000, vec![0, 0])), GameError::Start);
    assert_eq!(none(good, start(100_001, vec![0])), GameError::Start);
    assert_eq!(none(good, start(1000, vec![i64::MIN])), GameError::Start);
    let elsewhere = Start {
        listing: 1,
        ..start(1000, vec![0])
    };
    assert_eq!(none(good, elsewhere), GameError::Start);
    let mut game = Game::new(&day, good, start(1000, vec![0])).unwrap();
    for bad in [
        &[0, 1, 0, 1][..],
        &[0, -1, 0, 0, 0],
        &[0, 0, 0, 0, 2],
        &[0; 10],
    ] {
        assert_eq!(game.step(&day, bad), Err(GameError::Move));
    }
}

#[test]
fn a_days_file_is_the_day_and_a_damaged_one_is_none() {
    let day = quiet_day();
    let bytes = day.to_bytes();
    let again = Day::from_bytes(&bytes).unwrap();
    assert_eq!(again.listings(), day.listings());
    assert_eq!((again.cap(), again.tick()), (1000, 10));
    assert_eq!(again.digest(), day.digest());
    for at in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[at] ^= 1;
        assert!(Day::from_bytes(&bad).is_err(), "byte {at}");
        assert!(Day::from_bytes(&bytes[..at]).is_err(), "cut at {at}");
    }
}

#[test]
fn a_day_that_makes_no_sense_is_none() {
    let bad = |acts: Vec<Moved>| {
        let listing = Listing {
            name: 1,
            base: 0,
            opens: 0,
            closes: 10,
            slots: 2,
            acts,
        };
        Day::new(1000, 10, vec![listing]).map(|_| ())
    };
    // Two slots, so two acts.
    let first = rest(0, 0, Side::Buy, 5, 1);
    let bad_after = |act| bad(vec![first, act]);
    assert_eq!(bad_after(rest(0, 1, Side::Buy, 999, 1)), Ok(()));
    let wrong = Err(DayError::Listing(0));
    assert_eq!(bad(vec![first]), wrong, "more slots than acts");
    assert_eq!(bad_after(rest(0, 2, Side::Buy, 999, 1)), wrong);
    assert_eq!(bad_after(rest(0, 1, Side::Buy, 1000, 1)), wrong);
    assert_eq!(bad_after(rest(0, 1, Side::Buy, 0, 1)), wrong);
    assert_eq!(bad_after(rest(0, 1, Side::Buy, 5, 0)), wrong);
    assert_eq!(bad_after(take(0, Side::Buy, 5, 0)), wrong);
    assert_eq!(bad_after(take(0, Side::Buy, 1000, 1)), wrong);
    assert_eq!(bad_after(gone(0, 2)), wrong);
    assert_eq!(bad(vec![gone(1, 1), gone(0, 1)]), wrong);
    assert_eq!(Day::new(10, 10, vec![]).map(|_| ()), Err(DayError::NotADay));
    // 65,536 of the largest orders are more than the parties can pay for.
    let large = |n: u32| {
        let acts = (0..n)
            .map(|slot| rest(0, slot, Side::Buy, u32::MAX - 1, u32::MAX))
            .collect();
        let listing = Listing {
            name: 1,
            base: 0,
            opens: 0,
            closes: 10,
            slots: n,
            acts,
        };
        Day::new(u32::MAX, 10, vec![listing]).map(|_| ())
    };
    assert_eq!(large(65_000), Ok(()));
    assert_eq!(large(66_000), wrong);
}

fn says(at: u64, says: Says, price: u32, quantity: u32) -> Row {
    Row {
        at,
        says,
        price,
        quantity,
    }
}

fn source(rows: Vec<Row>) -> Vec<Source> {
    vec![Source {
        name: 9,
        opens: 1000,
        closes: 5000,
        rows,
    }]
}

#[test]
fn a_drop_is_a_trade_only_where_the_source_says_so() {
    let bid = Says::Waits(Some(Side::Buy));
    let (day, fitted) = rebuild(
        1000,
        10,
        &source(vec![
            says(1000, bid, 500, 100),
            says(1001, bid, 500, 300),
            says(1002, bid, 500, 340),
            // 40 less, nobody traded: the order of 40 went.
            says(1003, bid, 500, 300),
            // Somebody sold 120, and 30 more were cancelled.
            says(1004, Says::Traded(Side::Sell), 500, 120),
            says(1004, bid, 500, 150),
        ]),
        Guess::Newest,
    )
    .unwrap();
    let acts: Vec<Act> = day.listings()[0].acts.iter().map(|m| m.act).collect();
    let rest = |slot, quantity| Act::Rest {
        slot,
        side: Side::Buy,
        price: 500,
        quantity,
    };
    let sold = Act::Take {
        side: Side::Sell,
        price: 500,
        quantity: 120,
    };
    assert_eq!(
        acts,
        vec![
            rest(0, 100),
            rest(1, 200),
            rest(2, 40),
            Act::Gone { slot: 2 },
            sold,
            Act::Gone { slot: 0 },
            Act::Gone { slot: 1 },
            rest(1, 150),
        ]
    );
    assert_eq!((fitted.takes, fitted.traded, fitted.unmet), (1, 120, 0));
    assert_eq!((fitted.rests, fitted.cancels), (4, 2));
}

#[test]
fn of_orders_alike_the_newest_is_the_one_that_went() {
    let bid = Says::Waits(Some(Side::Buy));
    let rows = [50, 100, 150, 100]
        .into_iter()
        .zip(1000..)
        .map(|(size, at)| says(at, bid, 500, size));
    let (day, _) = rebuild(1000, 10, &source(rows.collect()), Guess::Newest).unwrap();
    assert_eq!(day.listings()[0].acts[3].act, Act::Gone { slot: 2 });
}

#[test]
fn a_drawn_cancel_is_mostly_a_young_order_of_that_size() {
    let bid = Says::Waits(Some(Side::Buy));
    // An order of 50 that has waited ten seconds, one of 70, and one of 50
    // that came a tenth of a second before 50 went.
    let rows = vec![
        says(1000, bid, 500, 50),
        says(1001, bid, 500, 120),
        says(10_900, bid, 500, 170),
        says(11_000, bid, 500, 120),
    ];
    let mut went = [0; 3];
    for seed in 0..20_000 {
        let guess = Guess::Drawn(seed);
        let (day, _) = rebuild(1000, 10, &source(rows.clone()), guess).unwrap();
        let (again, _) = rebuild(1000, 10, &source(rows.clone()), guess).unwrap();
        assert_eq!(again.digest(), day.digest());
        let Act::Gone { slot } = day.listings()[0].acts[3].act else {
            panic!("nobody went")
        };
        went[slot as usize] += 1;
    }
    // Ages of 10,100 and 200 milliseconds: 2,550 to one.
    assert_eq!(went[1], 0);
    assert!((1..=20).contains(&went[0]), "{went:?}");

    // Nobody waits with that size: the newest is cut, whatever the seed.
    let rows = vec![
        says(1000, bid, 500, 50),
        says(1001, bid, 500, 120),
        says(1002, bid, 500, 100),
    ];
    let made = |guess| {
        let (day, _) = rebuild(1000, 10, &source(rows.clone()), guess).unwrap();
        day.digest()
    };
    assert_eq!(made(Guess::Drawn(3)), made(Guess::Newest));
}

#[test]
fn a_guess_is_held_against_the_queue_there_was() {
    let buys = Did::Came(Side::Buy);
    let did = |at, order, quantity, did| Event {
        at,
        order,
        price: 500,
        quantity,
        did,
    };
    // Three orders of 10, and an agent behind the third. The first goes and
    // the guess is that the third did, which is nobody else's loss: 20 are
    // before the agent either way. Then a fourth comes, the second goes, and
    // the guess is that the fourth did.
    let mut events = vec![
        did(0, 1, 10, buys),
        did(1, 2, 10, buys),
        did(2, 3, 10, buys),
        did(3, 1, 0, Did::Went),
        did(4, 4, 10, buys),
        did(5, 2, 0, Did::Went),
        did(6, 9, 0, Did::Went),
    ];
    let newest = [Guess::Newest];
    let asked = |events: &[Event], within| measure(events, 3, within, &newest);
    let still = asked(&events, 50);
    assert_eq!((still.rows, still.unknown, still.agents), (7, 1, 1));
    assert_eq!((still.waited, still.behind, still.before), (1, 30, 10));
    let judged = still.guesses[0];
    assert_eq!((judged.before, judged.off, judged.sooner), (20, 10, 0));

    // 15 are sold: the third order's 10 and 5 of the fourth. The agent
    // between them would have traded, and in the guess 20 were before it.
    events.push(did(7, 3, 10, Did::Traded));
    events.push(did(7, 4, 5, Did::Traded));
    let sold = asked(&events, 50);
    assert_eq!((sold.traded, sold.guesses[0].traded), (1, 0));
    assert_eq!((sold.guesses[0].missed, sold.guesses[0].wrongly), (1, 0));
    // Unless it was looked at only until just before.
    assert_eq!(asked(&events, 5).traded, 0);

    // An order that is cut stays, and one that comes again is behind.
    let moved = [
        did(0, 1, 10, buys),
        did(1, 2, 10, buys),
        did(2, 3, 10, buys),
        did(3, 2, 4, Did::Cut),
        did(4, 1, 12, buys),
    ];
    assert_eq!(asked(&moved, 50).before, 14);
}

#[test]
fn an_agent_at_the_end_of_time_is_looked_at_too() {
    let event = Event {
        at: u64::MAX,
        order: 1,
        price: 500,
        quantity: 10,
        did: Did::Came(Side::Buy),
    };
    let found = measure(&[event], 1, 60_000, &[Guess::Newest]);
    assert_eq!((found.agents, found.behind), (1, 10));
}

#[test]
fn an_order_of_that_size_is_the_one_however_long_it_has_waited() {
    let bid = Says::Waits(Some(Side::Buy));
    // Of 5, 3 and 9 the 5 go, 40 days later.
    let mut rows = source(vec![
        says(1000, bid, 500, 5),
        says(1001, bid, 500, 8),
        says(1002, bid, 500, 17),
        says(1000 + 40 * 86_400_000, bid, 500, 12),
    ]);
    rows[0].closes = 1000 + 41 * 86_400_000;
    let made = |guess| rebuild(1000, 10, &rows, guess).unwrap().0.digest();
    assert_eq!(made(Guess::Drawn(3)), made(Guess::Newest));
}

#[test]
fn one_of_a_crowd_that_came_at_once_can_be_drawn() {
    let row = |quantity| Row {
        at: 1000,
        says: Says::Waits(Some(Side::Buy)),
        price: 500,
        quantity,
    };
    // Every row brings one more order of 10, and the last says one went.
    let crowd = (1..=50_000).chain([49_999]).map(|n| row(10 * n));
    let day = guessed_day(crowd.collect(), Guess::Drawn(1));
    let tape = day.tape(0, u32::MAX).unwrap();
    assert_eq!(tape.orders.waiting(Side::Buy).count(), 49_999);
}

#[test]
fn a_file_of_orders_that_makes_no_sense_is_refused() {
    let file = |rows: &[[u32; 6]]| {
        let mut bytes = b"laicai gym order".to_vec();
        bytes.extend(rows.iter().flatten().flat_map(|w| w.to_le_bytes()));
        bytes
    };
    let good = [7, 1, 3, 500, 10, 1];
    let event = Event {
        at: (1 << 32) + 7,
        order: 3,
        price: 500,
        quantity: 10,
        did: Did::Came(Side::Sell),
    };
    assert_eq!(measure::read(&file(&[good])), Ok(vec![event]));
    for wrong in [
        [6, 1, 3, 500, 10, 1],
        [7, 1, 3, 500, 10, 5],
        [7, 1, 3, 0, 10, 1],
        [7, 1, 3, 500, 0, 0],
        [7, 1, 3, 0, 0, 3],
    ] {
        let read = measure::read(&file(&[good, wrong]));
        assert_eq!(read, Err(RowsError::Row(1)));
    }
    let whole = file(&[good]);
    for cut in [&whole[..15], &whole[..39], &b"laicai gym rows1"[..]] {
        assert_eq!(measure::read(cut), Err(RowsError::NotRows));
    }
}

#[test]
fn rows_that_make_no_sense_are_refused_or_counted() {
    let bid = Says::Waits(Some(Side::Buy));
    let fit = |rows| rebuild(1000, 10, &source(rows), Guess::Newest).map(|(_, f)| f);
    let f = fit(vec![
        says(1000, bid, 0, 5),
        says(1000, bid, 1000, 5),
        says(1000, Says::Waits(None), 500, 5),
        says(1000, Says::Traded(Side::Buy), 500, 5),
    ])
    .unwrap();
    assert_eq!((f.rows, f.unplaced, f.unmet, f.takes), (4, 3, 5, 0));
    let back = vec![says(1002, bid, 500, 5), says(1001, bid, 500, 6)];
    assert_eq!(fit(back), Err(RowsError::Market(0)));

    assert_eq!(read(b"something else"), Err(RowsError::NotRows));
    let mut bytes = b"laicai gym rows1".to_vec();
    bytes.extend(1u32.to_le_bytes());
    for word in [9u64, 1000, 5000] {
        bytes.extend(word.to_le_bytes());
    }
    let whole = |market: u32, kind: u32| {
        let mut bytes = bytes.clone();
        bytes.extend(1000u64.to_le_bytes());
        for word in [market, 500, 70, kind] {
            bytes.extend(word.to_le_bytes());
        }
        bytes
    };
    // A trade at 500 while the source still shows a bid of 510: the game
    // sells to that one first, and that is counted.
    let f = fit(vec![
        says(1000, bid, 510, 5),
        says(1000, bid, 500, 5),
        says(1000, Says::Traded(Side::Sell), 500, 8),
    ])
    .unwrap();
    assert_eq!((f.takes, f.unmet, f.better), (1, 0, 5));

    let row = says(1000, Says::Traded(Side::Sell), 500, 70);
    assert_eq!(read(&whole(0, 4)), Ok(source(vec![row])));
    assert_eq!(read(&whole(1, 4)), Err(RowsError::Row(0)));
    assert_eq!(read(&whole(0, 6)), Err(RowsError::Row(0)));
    let cut = whole(0, 4);
    assert_eq!(read(&cut[..cut.len() - 1]), Err(RowsError::NotRows));
}

/// What a source says of a small market: mostly sizes, some trades.
fn any_rows() -> impl Strategy<Value = Vec<Row>> {
    let row = (0u64..400, 0u32..5, 44u32..56, 0u32..200);
    prop::collection::vec(row, 1..120).prop_map(|rows| {
        let mut at = 1000;
        rows.into_iter()
            .map(|(later, kind, price, size)| {
                at += later;
                // Bids and offers mostly keep to their own halves.
                let kind = match kind {
                    3 => Says::Traded(Side::Buy),
                    4 => Says::Traded(Side::Sell),
                    2 if size % 5 == 0 => Says::Waits(None),
                    _ if size % 11 == 0 => Says::Waits(Some(Side::Sell)),
                    _ if price < 50 => Says::Waits(Some(Side::Buy)),
                    _ => Says::Waits(Some(Side::Sell)),
                };
                says(at, kind, price * 10, size)
            })
            .collect()
    })
}

fn any_day(rows: Vec<Row>) -> Day {
    guessed_day(rows, Guess::Newest)
}

fn guessed_day(rows: Vec<Row>, guess: Guess) -> Day {
    let closes = rows.last().unwrap().at + 5000;
    let source = Source {
        name: 1,
        opens: 1000,
        closes,
        rows,
    };
    rebuild(1000, 10, &[source], guess).unwrap().0
}

fn any_reacts() -> impl Strategy<Value = Option<Reacts>> {
    prop::option::of(
        (1u32..6000, 0u32..5000).prop_map(|(for_ten, fades)| Reacts { for_ten, fades }),
    )
}

fn any_move() -> impl Strategy<Value = Vec<i64>> {
    (-3i64..8, 0i64..90, -3i64..8, 0i64..90, 0i64..2)
        .prop_map(|(a, b, c, d, e)| vec![a, b, c, d, e])
}

/// To buy or sell now, or to wait somewhere.
fn any_push() -> impl Strategy<Value = Vec<i64>> {
    let one = (
        prop_oneof![Just(-3i64), Just(1), Just(4), Just(60)],
        prop_oneof![Just(0i64), 1i64..90],
    );
    (one.clone(), one, any::<bool>())
        .prop_map(|(buy, sell, takes)| vec![buy.0, buy.1, sell.0, sell.1, i64::from(takes)])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Whatever the source says, the size at each price is what it said
    /// last, less what it says was traded since.
    #[test]
    fn a_rebuilt_day_shows_the_sizes_its_source_showed(rows in any_rows(), seed: Option<u64>) {
        let mut says: BTreeMap<u64, (Side, u64)> = BTreeMap::new();
        for row in &rows {
            let price = u64::from(row.price);
            match row.says {
                Says::Traded(side) => {
                    let mut left = u64::from(row.quantity);
                    while left > 0 {
                        let met = |(p, (s, _)): &(&u64, &mut (Side, u64))| {
                            *s != side && if side == Side::Buy { **p <= price } else { **p >= price }
                        };
                        let mut others = says.iter_mut();
                        let best = if side == Side::Buy { others.find(met) } else { others.rfind(met) };
                        let Some((&at, (_, size))) = best else { break };
                        let traded = left.min(*size);
                        (left, *size) = (left - traded, *size - traded);
                        if *size == 0 {
                            says.remove(&at);
                        }
                    }
                }
                Says::Waits(side) => {
                    let had = says.get(&price).copied();
                    let Some(side) = side.or(had.map(|h| h.0)) else { continue };
                    let before = had.filter(|h| h.0 == side).map_or(0, |h| h.1);
                    if u64::from(row.quantity) > before {
                        says.retain(|p, (s, _)| *s == side || if side == Side::Buy { *p > price } else { *p < price });
                    }
                    says.remove(&price);
                    if row.quantity > 0 {
                        says.insert(price, (side, u64::from(row.quantity)));
                    }
                }
                Says::Heard => {}
            }
        }
        let day = guessed_day(rows, seed.map_or(Guess::Newest, Guess::Drawn));
        let tape = day.tape(0, u32::MAX).unwrap();
        prop_assert!(!tape.orders.crossed());
        for side in [Side::Buy, Side::Sell] {
            let of = says.iter().filter(|(_, (s, _))| *s == side);
            let of: BTreeMap<u64, u64> = of.map(|(p, (_, size))| (*p, *size)).collect();
            prop_assert_eq!(levels(tape.orders.waiting(side)), of);
        }
    }

    /// A game nobody plays in is the recorded market, order by order and
    /// queue by queue, wherever in it the game began.
    #[test]
    fn a_game_nobody_plays_in_is_the_record(
        rows in any_rows(),
        at in 0u32..4000,
        steps in 1u32..9,
        reacts in any_reacts(),
    ) {
        let day = any_day(rows);
        let at = at.min(day.listings()[0].closes);
        let mut game = Game::new(&day, Rules { reacts, ..rules(steps) }, start(at, vec![0])).unwrap();
        prop_assert_eq!(queue(game.venue().orders()), queue(&day.tape(0, at).unwrap().orders));
        for step in 1..=steps {
            game.step(&day, &NOTHING).unwrap();
            let tape = day.tape(0, at + 1000 * step).unwrap();
            prop_assert_eq!(queue(game.venue().orders()), queue(&tape.orders));
        }
        prop_assert_eq!(game.scores(), vec![0]);
        prop_assert!(game.check().is_ok());
    }

    /// Whatever agents do, the books add up at every step, nobody holds
    /// more than the rules let them, an agent that may not take pays no
    /// fee until the end, and the same moves come to the same book.
    #[test]
    fn whatever_agents_do_the_books_add_up_and_it_can_be_played_again(
        rows in any_rows(),
        goals in prop::collection::vec(-60i64..60, 3),
        moves in prop::collection::vec(prop::collection::vec(any_move(), 3), 6),
        seed: u64,
        reacts in any_reacts(),
    ) {
        let day = any_day(rows);
        let rules = Rules { agents: 3, hold: 100, reacts, ..rules(6) };
        let begin = Start { seed, ..start(500, goals.clone()) };
        let play = |watch: bool| {
            let mut game = Game::new(&day, rules, begin.clone()).unwrap();
            let mut takes = [false; 3];
            for moves in &moves {
                for (took, m) in takes.iter_mut().zip(moves) {
                    *took |= m[4] == 1;
                }
                game.step(&day, &moves.concat()).unwrap();
                if !watch {
                    continue;
                }
                prop_assert_eq!(game.check(), Ok(()));
                for (agent, goal) in goals.iter().enumerate() {
                    let see = |name| seen(&day, &game, agent, name);
                    let position = see("position");
                    prop_assert!(position <= goal.max(&0) + 100 && position >= goal.min(&0) - 100);
                    prop_assert_eq!(see("refused"), 0);
                    if !takes[agent] && !game.over() {
                        prop_assert_eq!(see("fees"), 0);
                    }
                    if game.over() {
                        prop_assert_eq!(see("bid_left") + see("ask_left"), 0);
                    }
                }
            }
            prop_assert!(game.over());
            Ok((game.digest(), game.scores()))
        };
        prop_assert_eq!(play(true)?, play(false)?);
    }

    /// Many games on several threads are the same games on one.
    #[test]
    fn threads_change_nothing(
        rows in any_rows(),
        moves in prop::collection::vec(prop::collection::vec(any_move(), 5), 3),
        reacts in any_reacts(),
    ) {
        let play = |threads| {
            let rules = Rules { reacts, ..rules(3) };
            let mut hall = Hall::new(vec![any_day(rows.clone())], rules, 5, threads).unwrap();
            hall.start((0..5).zip(0..).map(|(t, goal)| (t, 0, start(500, vec![goal]))).collect()).unwrap();
            let mut out = Vec::new();
            for moves in &moves {
                hall.step(moves.concat()).unwrap();
                hall.see(0..5, &mut out);
            }
            out
        };
        prop_assert_eq!(play(1), play(4));
    }

    /// A copy of a game that is running is the game a replay from its start
    /// comes to, and neither knows of the other.
    #[test]
    fn a_copied_game_is_the_one_a_replay_comes_to(
        rows in any_rows(),
        first in prop::collection::vec(any_move(), 1..4),
        one in prop::collection::vec(any_move(), 3),
        other in prop::collection::vec(any_move(), 3),
        threads in 1usize..5,
        reacts in any_reacts(),
    ) {
        let steps = u32::try_from(first.len() + 3).unwrap();
        let hall = || Hall::new(vec![any_day(rows.clone())], Rules { reacts, ..rules(steps) }, 3, threads).unwrap();
        let begin = |t| (t, 0, start(500, vec![40]));
        let mut whole = hall();
        whole.start(vec![begin(0), begin(1)]).unwrap();
        for moves in &first {
            whole.step_at(vec![0, 1], [moves.clone(), moves.clone()].concat()).unwrap();
        }
        let mut copied = hall();
        copied.start(vec![begin(0)]).unwrap();
        for moves in &first {
            copied.step_at(vec![0], moves.clone()).unwrap();
        }
        copied.fork(vec![(0, 2)]).unwrap();
        for (one, other) in one.iter().zip(&other) {
            whole.step_at(vec![0, 1], [one.clone(), other.clone()].concat()).unwrap();
            // The copy is named first and has its own moves all the same.
            copied.step_at(vec![2, 0], [other.clone(), one.clone()].concat()).unwrap();
            let (mut a, mut b) = (Vec::new(), Vec::new());
            whole.see([0, 1], &mut a);
            copied.see([0, 2], &mut b);
            prop_assert_eq!(a, b);
        }
        for (table, copy) in [(0, 0), (1, 2)] {
            prop_assert_eq!(whole.look(table, Game::digest), copied.look(copy, Game::digest));
            prop_assert_eq!(whole.look(table, |g| g.scores().clone()), copied.look(copy, |g| g.scores().clone()));
            prop_assert_eq!(copied.look(copy, |g| g.check().is_ok()), Some(true));
        }
    }
}

#[test]
fn copies_are_all_made_or_none_and_show_what_was_there_before() {
    let mut hall = Hall::new(vec![quiet_day()], rules(2), 4, 3).unwrap();
    let begin = |t, goal| (t, 0, start(1000, vec![goal]));
    hall.start(vec![begin(0, 0), begin(1, 30)]).unwrap();
    let all = |hall: &Hall| [0, 1, 2, 3].map(|t| hall.look(t, Game::digest));
    let sees = |hall: &Hall| {
        let mut out = Vec::new();
        hall.see(0..4, &mut out);
        out
    };
    let moves = vec![1, 10, 0, 0, 0];
    hall.step_at(vec![1], moves.clone()).unwrap();
    let (before, shown) = (all(&hall), sees(&hall));
    assert_ne!(before[0], before[1]);
    assert_eq!(hall.fork(vec![(0, 2), (3, 1)]), Err((3, GameError::Over)));
    assert_eq!(hall.fork(vec![(0, 2), (9, 1)]), Err((9, GameError::Over)));
    assert_eq!(hall.fork(vec![(0, 2), (1, 4)]), Err((4, GameError::Start)));
    assert_eq!(hall.fork(vec![(0, 2), (1, 2)]), Err((2, GameError::Start)));
    assert_eq!((all(&hall), sees(&hall)), (before, shown));

    // Two that change places, and one of them to a third as it was.
    hall.fork(vec![(0, 1), (1, 0), (0, 3)]).unwrap();
    let after = [before[1], before[0], None, before[0]];
    assert_eq!(all(&hall), after);
    // What is shown at a table is what the game now there shows.
    let wide = sees(&hall).len() / 3;
    assert_eq!(sees(&hall)[wide..2 * wide], sees(&hall)[2 * wide..]);
    assert_ne!(sees(&hall)[..wide], sees(&hall)[wide..2 * wide]);

    // Some tables step and the others stay, or nobody does.
    let two = [moves.clone(), moves.clone()].concat();
    assert_eq!(
        hall.step_at(vec![0, 2], two.clone()),
        Err((2, GameError::Over))
    );
    assert_eq!(
        hall.step_at(vec![3, 3], two.clone()),
        Err((3, GameError::Move))
    );
    assert_eq!(
        hall.step_at(vec![0], two.clone()),
        Err((0, GameError::Move))
    );
    let bad = [moves.clone(), vec![0, -1, 0, 0, 0]].concat();
    assert_eq!(hall.step_at(vec![0, 3], bad), Err((3, GameError::Move)));
    assert_eq!(all(&hall), after);
    hall.step_at(vec![3, 0], two).unwrap();
    assert_eq!([all(&hall)[1], all(&hall)[2]], [after[1], after[2]]);
    assert!(all(&hall)[0] != after[0] && all(&hall)[3] != after[3]);
    // That was the last of the game at table 0: it is not copied, nor played on.
    assert_eq!(hall.fork(vec![(0, 2)]), Err((0, GameError::Over)));
    assert_eq!(hall.step_at(vec![0], moves), Err((0, GameError::Over)));
}

/// The best bid and offer of anybody.
fn sizes(game: &Game, side: Side) -> Vec<(u64, u64)> {
    let waiting = game.venue().orders().waiting(side);
    waiting.map(|o| (o.price, o.quantity)).collect()
}

fn best(game: &Game) -> [u64; 2] {
    let best = |side| game.venue().orders().best(side).unwrap().price;
    [best(Side::Buy), best(Side::Sell)]
}

#[test]
fn a_market_that_reacts_moves_by_the_root_of_what_was_bought() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 30),
        rest(1, 1, Side::Buy, 500, 70),
        rest(2, 2, Side::Sell, 520, 1000),
        rest(3, 3, Side::Sell, 990, 40),
        rest(5500, 4, Side::Buy, 510, 5),
        gone(6500, 3),
        take(7500, Side::Sell, 500, 10),
    ]);
    let reacting = |fades| Rules {
        reacts: Some(Reacts {
            for_ten: 1000,
            fades,
        }),
        ..rules(90)
    };
    let mut game = Game::new(&day, reacting(0), start(1000, vec![0])).unwrap();
    let buy = |quantity| [40, quantity, 0, 0, 1];
    // The root of a tenth, to the nearest tick: 2 are not enough for one, 3
    // are, and 22 not for two.
    for (bought, moved) in [(2, 0), (1, 10), (19, 10)] {
        game.step(&day, &buy(bought)).unwrap();
        assert_eq!(best(&game), [500 + moved, 520 + moved], "{bought}");
    }
    // The fourth step brings 23, and two ticks. Whoever waited first at a
    // price still does. The far offer has no price left and is held back.
    game.step(&day, &buy(1)).unwrap();
    assert_eq!(sizes(&game, Side::Buy), [(520, 30), (520, 70)]);
    assert_eq!(sizes(&game, Side::Sell), [(540, 977)]);
    // What comes later comes to where the price is now.
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(sizes(&game, Side::Buy)[0], (530, 5));
    // Sold again: it all goes back, but for the offer that has gone.
    game.step(&day, &[0, 0, 40, 23, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), 0);
    assert_eq!(sizes(&game, Side::Sell), [(520, 977)]);
    assert_eq!(best(&game)[0], 500);
    game.check().unwrap();

    // 160 move it four ticks. Three quarters of them are forgotten, half of
    // that in the first second, and two ticks stay.
    let mut game = Game::new(&day, reacting(1000), start(1000, vec![0])).unwrap();
    game.step(&day, &buy(160)).unwrap();
    let mut path = vec![best(&game)[1] - 520];
    for _ in 0..40 {
        game.step(&day, &NOTHING).unwrap();
        path.push(best(&game)[1] - 520);
    }
    // 100, 70, 55, 47.5, ... and the roots of a tenth of that.
    assert_eq!(path[..4], [30, 30, 20, 20]);
    assert_eq!(path[40], 20);
    // With half gone in four seconds, there is less after each: 141, 125, 111.
    let mut game = Game::new(&day, reacting(4000), start(1000, vec![0])).unwrap();
    game.step(&day, &buy(160)).unwrap();
    let mut path = vec![best(&game)[1] - 520];
    for _ in 0..2 {
        game.step(&day, &NOTHING).unwrap();
        path.push(best(&game)[1] - 520);
    }
    assert_eq!(path, [40, 40, 30]);
}

/// A game on `day` in which one bought moves the price by a tick, or so many
/// more than one do.
fn pushed_by(day: &Day, agents: u32, for_ten: u32) -> Game {
    let reacts = Some(Reacts { for_ten, fades: 0 });
    let rules = Rules {
        agents,
        reacts,
        ..rules(9)
    };
    let goals = vec![0; index(agents)];
    Game::new(day, rules, start(1000, goals)).unwrap()
}

fn index(n: u32) -> usize {
    usize::try_from(n).unwrap()
}

#[test]
fn an_agent_in_the_way_of_a_market_that_moves_keeps_its_place() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 520, 100),
        rest(4500, 2, Side::Sell, 500, 10),
    ]);
    // One offers 7 at 530 and the other buys 9: two of who was recorded,
    // and then those 7, for which the market need not move.
    let mut game = pushed_by(&day, 2, 100);
    game.step(&day, &[0, 0, -1, 7, 0, 0, 0, 0, 0, 0]).unwrap();
    game.step(&day, &[0, 0, -1, 7, 0, 9, 9, 0, 0, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "sold"), 7);
    assert_eq!(best(&game), [510, 530]);

    // Whoever takes only what is at 520 gets nothing, as the first of it
    // costs 530, and waits. Nobody is made to come to it.
    let mut game = pushed_by(&day, 1, 100);
    game.step(&day, &[2, 5, 0, 0, 1]).unwrap();
    assert_eq!(seen(&day, &game, 0, "bought"), 0);
    assert_eq!(best(&game), [520, 530]);
    game.check().unwrap();

    // When it is gone the offer is back, and then somebody takes it.
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(best(&game), [500, 520]);

    // Behind 100 at 500, and still so when the price has been up and is back.
    // With this seed the first agent moves first in the third step, and the
    // second sells one to the 100.
    let mut game = pushed_by(&day, 2, 100);
    game = Game::new(
        &day,
        *game.rules(),
        Start {
            seed: 2,
            ..game.start().clone()
        },
    )
    .unwrap();
    game.step(&day, &[0, 7, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    game.step(&day, &[0, 7, 0, 0, 0, 9, 1, 0, 0, 1]).unwrap();
    assert_eq!(best(&game), [510, 530]);
    game.step(&day, &[-1, 7, 0, 0, 0, 0, 0, 9, 1, 1]).unwrap();
    assert_eq!(best(&game), [500, 520]);
    assert_eq!(seen(&day, &game, 0, "bid_ahead"), 99);
    game.check().unwrap();
}

#[test]
fn an_agent_that_waited_moves_the_price_back_and_never_away() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 530, 100),
        take(1500, Side::Sell, 500, 4),
        take(4500, Side::Sell, 500, 4),
    ]);
    let mut game = pushed_by(&day, 1, 100);
    // Four are sold to the agent at 510, and the price does not rise for it.
    game.step(&day, &[1, 4, 0, 0, 0]).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), 4);
    assert_eq!(best(&game), [500, 530]);
    // It sells nine, which is three ticks down, and is sold four again where
    // it waits, which leaves five of them and two ticks.
    game.step(&day, &[0, 0, 40, 9, 1]).unwrap();
    assert_eq!(best(&game), [470, 500]);
    game.step(&day, &[1, 4, 0, 0, 0]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), -1);
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(best(&game), [480, 510]);
}

#[test]
fn what_agents_trade_with_each_other_moves_nothing() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 530, 100),
    ]);
    for (waits, comes) in [
        ([1, 90, 0, 0, 0], [0, 0, 40, 90, 1]),
        ([0, 0, 1, 90, 0], [40, 90, 0, 0, 1]),
    ] {
        let mut game = pushed_by(&day, 2, 100);
        game.step(&day, &[waits, [0; 5]].concat()).unwrap();
        game.step(&day, &[waits, comes].concat()).unwrap();
        game.step(&day, &[0; 10]).unwrap();
        assert_eq!(seen(&day, &game, 1, "position").abs(), 90);
        assert_eq!(best(&game), [500, 530]);
    }
    // Nor does it when the price has been pushed: nine bought are three
    // ticks, whoever of the two then has them.
    let mut game = pushed_by(&day, 2, 100);
    game.step(&day, &[0, 0, 0, 0, 0, 40, 9, 0, 0, 1]).unwrap();
    assert_eq!(best(&game), [530, 560]);
    game.step(&day, &[1, 90, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    game.step(&day, &[1, 90, 0, 0, 0, 0, 0, 40, 90, 1]).unwrap();
    game.step(&day, &[0; 10]).unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), 90);
    assert_eq!(best(&game), [530, 560]);
    // However much it is, it is one trade and not very many small ones.
    let hold = u32::MAX;
    let rules = Rules {
        hold,
        ..*pushed_by(&day, 2, 100).rules()
    };
    let mut game = Game::new(&day, rules, start(1000, vec![0, 0])).unwrap();
    let much = i64::from(hold);
    game.step(&day, &[1, much, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    game.step(&day, &[1, much, 0, 0, 0, 0, 0, 40, much, 1])
        .unwrap();
    assert_eq!(seen(&day, &game, 0, "position"), much);
}

#[test]
fn the_last_step_is_forgotten_too_before_all_is_closed() {
    // Whoever sells at 970 is out of range until what was bought is forgotten.
    for (offer, goal) in [(510, 0), (970, 150)] {
        let day = day_of(vec![
            rest(0, 0, Side::Buy, 500, 1000),
            rest(1, 1, Side::Sell, offer, 1000),
            gone(4_000_000, 0),
        ]);
        let ends = |steps, millis| {
            let reacts = Some(Reacts {
                for_ten: 100,
                fades: 1000,
            });
            let pace = Pace::Millis(millis);
            let rules = Rules {
                reacts,
                pace,
                ..rules(steps)
            };
            let mut game = Game::new(&day, rules, start(1000, vec![goal])).unwrap();
            game.step(&day, &[90, 100, 0, 0, 1]).unwrap();
            for _ in 1..steps {
                game.step(&day, &NOTHING).unwrap();
            }
            game.scores()
        };
        assert_eq!(ends(1, 60_000), ends(60, 1000));
    }
}

#[test]
fn who_is_held_back_is_so_whether_an_agent_is_in_the_way_or_not() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 5),
        rest(1, 1, Side::Sell, 510, 100),
        gone(2500, 1),
        rest(2600, 2, Side::Buy, 980, 100),
        gone(9000, 0),
    ]);
    let mut game = pushed_by(&day, 2, 100);
    // Three ticks up only the five are left to sell to, and the first agent
    // offers one a tick above them.
    game.step(&day, &[0, 0, 0, 0, 0, 9, 9, 0, 0, 1]).unwrap();
    game.step(&day, &[0; 10]).unwrap();
    assert_eq!(sizes(&game, Side::Buy), [(530, 5)]);
    game.step(&day, &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(best(&game), [530, 540]);
    // Two ticks up the hundred would still bid 1000, and so do not bid.
    game.step(&day, &[0, 0, 0, 1, 0, 0, 0, 9, 4, 1]).unwrap();
    assert_eq!(sizes(&game, Side::Buy), [(520, 1)]);
}

#[test]
fn only_who_would_trade_with_an_agent_stops_short_of_it() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 505, 100),
        rest(1, 1, Side::Sell, 520, 100),
        gone(90_000, 0),
    ]);
    let rules = Rules {
        agents: 2,
        reacts: Some(Reacts {
            for_ten: 150,
            fades: 1,
        }),
        ..rules(3)
    };
    let mut game = Game::new(&day, rules, start(1000, vec![0, 0])).unwrap();
    // One offers five at 510. The other sells one, which takes the price down
    // a tick until that is forgotten. Then the bid at 505 is back.
    let offers = [0, 0, 1, 5, 0];
    game.step(&day, &[offers, [0; 5]].concat()).unwrap();
    assert_eq!(best(&game), [505, 510]);
    game.step(&day, &[offers, [0, 0, 40, 1, 1]].concat())
        .unwrap();
    assert_eq!(seen(&day, &game, 1, "sold"), 1);
    assert_eq!(best(&game), [505, 510]);
}

#[test]
fn what_an_agent_sees_is_what_its_next_order_meets() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 400, 1000),
        rest(1, 1, Side::Sell, 500, 1000),
        gone(4_000_000, 0),
    ]);
    let rules = Rules {
        agents: 2,
        reacts: Some(Reacts {
            for_ten: 100,
            fades: 1000,
        }),
        pace: Pace::Millis(60_000),
        ..rules(3)
    };
    let mut game = Game::new(&day, rules, start(1000, vec![0, 0])).unwrap();
    game.step(&day, &[90, 90, 0, 0, 1, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(best(&game), [450, 550]);
}

#[test]
fn who_was_held_back_comes_back_in_the_sequence_they_came() {
    let day = day_of(vec![
        rest(0, 2, Side::Buy, 500, 100),
        rest(1, 3, Side::Sell, 990, 11),
        rest(2, 0, Side::Sell, 520, 1000),
        gone(3, 2),
        rest(4, 2, Side::Sell, 990, 22),
        rest(5, 1, Side::Buy, 500, 100),
        gone(3500, 0),
        take(3600, Side::Buy, 990, 11),
    ]);
    let mut game = pushed_by(&day, 1, 1000);
    game.step(&day, &[40, 100, 0, 0, 1]).unwrap();
    game.step(&day, &[0, 0, 40, 100, 1]).unwrap();
    game.step(&day, &NOTHING).unwrap();
    let left: Vec<u64> = game
        .venue()
        .orders()
        .waiting(Side::Sell)
        .map(|o| o.quantity)
        .collect();
    assert_eq!(left, [22]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Where nobody else trades, agents cannot make money, however they push
    /// the price and whatever they leave waiting for it.
    #[test]
    fn nobody_earns_by_pushing_the_price(
        moves in prop::collection::vec(prop::collection::vec(any_push(), 2), 1..12),
        for_ten in 1u32..3000,
        fades in 0u32..5000,
        spread in 1u32..11,
    ) {
        let level = |n: u32| [
            rest(0, 2 * n, Side::Buy, 500 - 10 * n, 60),
            rest(0, 2 * n + 1, Side::Sell, 500 + spread + 10 * n, 60),
        ];
        let day = day_of((0..40).flat_map(level).collect());
        let rules = Rules {
            agents: 2,
            fee: Fee { taker: 0, maker: 0, curved: false },
            reacts: Some(Reacts { for_ten, fades }),
            ..rules(u32::try_from(moves.len()).unwrap())
        };
        let mut game = Game::new(&day, rules, start(1000, vec![0, 0])).unwrap();
        for moves in &moves {
            game.step(&day, &moves.concat()).unwrap();
        }
        for agent in [0, 1] {
            prop_assume!(seen(&day, &game, agent, "position") == 0);
        }
        prop_assert!(game.scores().iter().sum::<i64>() <= 0, "{:?}", game.scores());
    }
}

#[test]
fn a_hall_moves_all_its_games_or_none() {
    let mut hall = Hall::new(vec![quiet_day()], rules(2), 2, 2).unwrap();
    let begin = |t| (t, 0, start(1000, vec![0]));
    hall.start(vec![begin(0)]).unwrap();
    let before = hall.look(0, Game::digest);
    let moves = vec![1, 10, 0, 0, 0, 1, 10, 0, 0, 0];
    assert_eq!(hall.step(moves.clone()), Err((1, GameError::Over)));
    assert_eq!(hall.look(0, Game::digest), before);
    hall.start(vec![begin(1)]).unwrap();
    let mut bad = moves.clone();
    bad[6] = -1;
    assert_eq!(hall.step(bad), Err((1, GameError::Move)));
    assert_eq!(hall.step(vec![0; 5]), Err((0, GameError::Move)));
    assert_eq!(hall.look(0, Game::digest), before);
    hall.step(moves).unwrap();
    assert_ne!(hall.look(0, Game::digest), before);
    assert_eq!(hall.look(0, Game::digest), hall.look(1, Game::digest));
    assert_eq!(hall.start(vec![begin(7)]), Err((7, GameError::Start)));
    let no_day = (0, 3, start(1000, vec![0]));
    assert_eq!(hall.start(vec![no_day]), Err((0, GameError::Start)));

    // Starting is all or none too, and what was not started then does not
    // come up with the next.
    let before = [0, 1].map(|t| hall.look(t, Game::digest));
    let late = (1, 0, start(100_001, vec![0]));
    assert_eq!(hall.start(vec![begin(0), late]), Err((1, GameError::Start)));
    let twice = vec![begin(1), begin(0), begin(1)];
    assert_eq!(hall.start(twice), Err((1, GameError::Start)));
    assert_eq!([0, 1].map(|t| hall.look(t, Game::digest)), before);
    hall.start(vec![begin(1)]).unwrap();
    assert_eq!(hall.look(0, Game::digest), before[0]);
    assert_ne!(hall.look(1, Game::digest), before[1]);
}

#[test]
fn who_moves_first_is_decided_by_the_seed() {
    let day = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(1, 1, Side::Sell, 520, 10),
    ]);
    let two = Rules {
        agents: 2,
        ..rules(2)
    };
    // Both want the ten that are offered.
    let first = |seed| {
        let begin = Start {
            seed,
            ..start(1000, vec![0, 0])
        };
        let mut game = Game::new(&day, two, begin).unwrap();
        game.step(&day, &[2, 10, 0, 0, 1, 2, 10, 0, 0, 1]).unwrap();
        let got = [0, 1].map(|a| seen(&day, &game, a, "bought"));
        assert_eq!(got.iter().sum::<i64>(), 10);
        got[0] == 10
    };
    let wins = (0..200).filter(|s| first(*s)).count();
    assert!((60..140).contains(&wins), "{wins} of 200");
    assert_eq!(first(5), first(5));
}

fn heard(at: u32, price: u32) -> Moved {
    let act = Act::Heard { price };
    Moved { at, act }
}

/// The quiet day's first orders, and a price from another venue: twice
/// before the market opens (at 100), three times after.
fn day_that_hears() -> Day {
    day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        rest(3, 1, Side::Sell, 520, 200),
        heard(50, 9_000_000),
        heard(90, 9_000_100),
        heard(1200, 9_000_500),
        heard(1900, 9_001_000),
        heard(2600, 9_002_000),
    ])
}

fn hears(day: &Day, game: &Game) -> [i64; 3] {
    ["heard", "heard_second", "heard_open"].map(|name| seen(day, game, 0, name))
}

#[test]
fn an_agent_sees_the_outside_price_now_a_second_ago_and_at_the_opening() {
    let day = day_that_hears();
    // At the opening nothing is a second old yet.
    let game = Game::new(&day, rules(5), start(100, vec![0])).unwrap();
    assert_eq!(hears(&day, &game), [9_000_100, 0, 9_000_100]);
    let mut early = Game::new(&day, rules(5), start(1000, vec![0])).unwrap();
    assert_eq!(hears(&day, &early), [9_000_100, 0, 9_000_100]);
    early.step(&day, &NOTHING).unwrap();
    assert_eq!(hears(&day, &early), [9_001_000, 9_000_100, 9_000_100]);
    early.step(&day, &NOTHING).unwrap();
    assert_eq!(hears(&day, &early), [9_002_000, 9_001_000, 9_000_100]);
    // A game that starts later has heard what one that played on heard.
    let mut late = Game::new(&day, rules(5), start(2000, vec![0])).unwrap();
    assert_eq!(hears(&day, &late), [9_001_000, 9_000_100, 9_000_100]);
    late.step(&day, &NOTHING).unwrap();
    assert_eq!(hears(&day, &late), hears(&day, &early));
    // Hearing moves no order and no money.
    assert_eq!(seen(&day, &late, 0, "middle"), 1020);
    assert_eq!(late.scores(), [0]);
    late.check().unwrap();
}

#[test]
fn a_day_that_hears_nothing_shows_zeros_and_is_the_day_it_was() {
    let day = quiet_day();
    let mut game = Game::new(&day, rules(5), start(2000, vec![0])).unwrap();
    game.step(&day, &NOTHING).unwrap();
    assert_eq!(hears(&day, &game), [0, 0, 0]);
    // The first price heard after the opening stands for the opening's
    // where none came before.
    let after = day_of(vec![
        rest(0, 0, Side::Buy, 500, 100),
        heard(300, 7),
        heard(400, 8),
    ]);
    let game = Game::new(&after, rules(5), start(1000, vec![0])).unwrap();
    assert_eq!(hears(&after, &game), [8, 0, 7]);
}

#[test]
fn what_was_heard_is_in_the_days_file_and_comes_from_its_rows() {
    let day = day_that_hears();
    let again = Day::from_bytes(&day.to_bytes()).unwrap();
    assert_eq!(again.listings(), day.listings());
    assert_eq!(again.digest(), day.digest());
    assert_ne!(
        day.digest(),
        day_of(day.listings()[0].acts[..6].to_vec()).digest()
    );
    let nothing = Listing {
        acts: vec![heard(5, 0)],
        ..day.listings()[0].clone()
    };
    assert_eq!(
        Day::new(1000, 10, vec![nothing]).err(),
        Some(DayError::Listing(0))
    );

    let bid = Says::Waits(Some(Side::Buy));
    let rows = vec![
        says(1000, Says::Heard, 9_000_000, 0),
        says(1001, bid, 500, 5),
        says(1002, Says::Heard, 9_000_100, 77),
        says(1003, Says::Heard, 0, 0),
    ];
    let (made, fitted) = rebuild(1000, 10, &source(rows), Guess::Newest).unwrap();
    assert_eq!((fitted.rows, fitted.heard, fitted.unplaced), (4, 2, 1));
    let acts: Vec<Act> = made.listings()[0].acts.iter().map(|m| m.act).collect();
    assert_eq!(acts[0], Act::Heard { price: 9_000_000 });
    assert_eq!(acts[2], Act::Heard { price: 9_000_100 });
    assert_eq!(acts.len(), 3);
}
