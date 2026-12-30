//! The order book by itself: who trades with whom, at what price, in
//! what order.

use laicai_market::{Kind, Order, Orders, Plan, Refused, Side, Stop};
use proptest::prelude::*;

const NO_LIMIT: usize = usize::MAX;

fn order(number: u64, party: u64, side: Side, price: u64, quantity: u64) -> Order {
    Order {
        number,
        party,
        side,
        price,
        quantity,
    }
}

/// A book with these orders waiting.
fn book(waiting: &[Order]) -> Orders {
    let mut orders = Orders::new();
    for o in waiting {
        orders.rest(*o).unwrap();
    }
    orders
}

fn numbers(orders: &Orders, side: Side) -> Vec<u64> {
    orders.waiting(side).map(|o| o.number).collect()
}

#[test]
fn the_best_price_trades_first_and_at_one_price_whoever_came_first() {
    let mut orders = book(&[
        order(1, 10, Side::Sell, 102, 5),
        order(2, 11, Side::Sell, 100, 5),
        order(3, 12, Side::Sell, 100, 5),
        order(4, 13, Side::Sell, 101, 5),
    ]);
    let buy = order(9, 20, Side::Buy, 101, 12);
    let plan = orders.take(&buy, Kind::Limit, NO_LIMIT).unwrap();
    let met: Vec<(u64, u64)> = plan
        .fills
        .iter()
        .map(|f| (f.maker.number, f.quantity))
        .collect();
    // The two at 100 in the order they came, then the one at 101. The one
    // at 102 asks more than the buyer pays.
    assert_eq!(met, [(2, 5), (3, 5), (4, 2)]);
    assert_eq!((plan.rests, plan.dropped, plan.stop), (0, 0, None));
    assert_eq!(numbers(&orders, Side::Sell), [4, 1]);
    assert_eq!(orders.get(4).unwrap().quantity, 3);

    let mut orders = book(&[
        order(1, 10, Side::Buy, 98, 5),
        order(2, 11, Side::Buy, 100, 5),
        order(3, 12, Side::Buy, 100, 5),
    ]);
    let sell = order(9, 20, Side::Sell, 99, 7);
    let plan = orders.take(&sell, Kind::Limit, NO_LIMIT).unwrap();
    let met: Vec<(u64, u64)> = plan
        .fills
        .iter()
        .map(|f| (f.maker.number, f.quantity))
        .collect();
    assert_eq!(met, [(2, 5), (3, 2)]);
    assert_eq!(numbers(&orders, Side::Buy), [3, 1]);
}

#[test]
fn a_trade_is_at_the_price_of_the_order_that_was_waiting() {
    let orders = book(&[order(1, 10, Side::Sell, 100, 5)]);
    let buy = order(2, 20, Side::Buy, 130, 5);
    let plan = orders.plan(&buy, Kind::Limit, NO_LIMIT).unwrap();
    assert_eq!(plan.fills[0].maker.price, 100);
}

#[test]
fn what_does_not_trade_waits_or_is_dropped_as_its_kind_says() {
    let waiting = [order(1, 10, Side::Sell, 100, 5)];
    let buy = order(2, 20, Side::Buy, 100, 8);

    let mut orders = book(&waiting);
    let plan = orders.take(&buy, Kind::Limit, NO_LIMIT).unwrap();
    assert_eq!((plan.traded(), plan.rests, plan.dropped), (5, 3, 0));
    assert_eq!(orders.get(2).unwrap().quantity, 3);
    assert!(orders.get(1).is_none());

    let mut orders = book(&waiting);
    let plan = orders
        .take(&buy, Kind::ImmediateOrCancel, NO_LIMIT)
        .unwrap();
    assert_eq!((plan.traded(), plan.rests, plan.dropped), (5, 0, 3));
    assert!(orders.is_empty());
}

#[test]
fn an_order_that_is_only_to_wait_never_trades() {
    let mut orders = book(&[order(1, 10, Side::Sell, 100, 5)]);
    let before = orders.clone();
    let crossing = order(2, 20, Side::Buy, 100, 1);
    assert_eq!(
        orders.take(&crossing, Kind::PostOnly, NO_LIMIT),
        Err(Refused::WouldTrade)
    );
    assert_eq!(orders, before);

    let behind = order(2, 20, Side::Buy, 99, 1);
    let plan = orders.take(&behind, Kind::PostOnly, NO_LIMIT).unwrap();
    assert_eq!((plan.traded(), plan.rests), (0, 1));
}

#[test]
fn nobody_trades_with_themselves() {
    // Party 10's own offer is next in line at 101. The order stops
    // there: it does not trade with it, and it does not step over it to
    // the one behind.
    let mut orders = book(&[
        order(1, 11, Side::Sell, 100, 2),
        order(2, 10, Side::Sell, 101, 2),
        order(3, 12, Side::Sell, 101, 2),
    ]);
    let buy = order(9, 10, Side::Buy, 101, 6);
    let plan = orders.take(&buy, Kind::Limit, NO_LIMIT).unwrap();
    assert_eq!(plan.traded(), 2);
    assert_eq!(plan.stop, Some(Stop::OwnOrder));
    // What is left is given up, not left lying across the party's own
    // offer.
    assert_eq!((plan.rests, plan.dropped), (0, 4));
    assert_eq!(numbers(&orders, Side::Sell), [2, 3]);
    assert!(!orders.crossed());
}

#[test]
fn an_order_meets_no_more_orders_than_it_may() {
    let mut orders = book(&[
        order(1, 11, Side::Sell, 100, 1),
        order(2, 12, Side::Sell, 100, 1),
        order(3, 13, Side::Sell, 100, 1),
    ]);
    let buy = order(9, 20, Side::Buy, 100, 3);
    let plan = orders.take(&buy, Kind::Limit, 2).unwrap();
    assert_eq!(plan.fills.len(), 2);
    assert_eq!(plan.stop, Some(Stop::TooManyFills));
    assert_eq!((plan.rests, plan.dropped), (0, 1));
    assert_eq!(numbers(&orders, Side::Sell), [3]);
}

#[test]
fn an_order_for_nothing_or_at_no_price_or_with_a_used_number_is_refused() {
    let mut orders = book(&[order(1, 10, Side::Sell, 100, 5)]);
    let before = orders.clone();
    for (bad, why) in [
        (order(2, 20, Side::Buy, 100, 0), Refused::NoQuantity),
        (order(2, 20, Side::Buy, 0, 1), Refused::NoPrice),
        (order(1, 20, Side::Buy, 100, 1), Refused::NumberTaken),
    ] {
        assert_eq!(orders.take(&bad, Kind::Limit, NO_LIMIT), Err(why));
        assert_eq!(orders.rest(bad), Err(why));
    }
    assert_eq!(orders, before);
}

#[test]
fn a_cancelled_order_is_gone_and_nothing_else_moves() {
    let mut orders = book(&[
        order(1, 10, Side::Sell, 100, 5),
        order(2, 11, Side::Sell, 100, 5),
        order(3, 12, Side::Buy, 90, 5),
    ]);
    assert_eq!(orders.cancel(1), Some(order(1, 10, Side::Sell, 100, 5)));
    assert_eq!(orders.cancel(1), None);
    assert_eq!(numbers(&orders, Side::Sell), [2]);
    assert_eq!(numbers(&orders, Side::Buy), [3]);
    assert_eq!(orders.len(), 2);
}

/// The same rules over a plain list, searched from the start every time.
#[derive(Default)]
struct Plain {
    waiting: Vec<Order>,
}

/// Who an order met, at what price and for how much; then what waits and
/// what is dropped.
type Took = (Vec<(u64, u64, u64)>, u64, u64);

impl Plain {
    /// The waiting order `taker` would meet next, if any suits it.
    fn next(&self, taker: &Order) -> Option<usize> {
        let suits = |maker: &Order| match taker.side {
            Side::Buy => maker.side == Side::Sell && maker.price <= taker.price,
            Side::Sell => maker.side == Side::Buy && maker.price >= taker.price,
        };
        let mut best: Option<usize> = None;
        for (i, maker) in self.waiting.iter().enumerate() {
            if !suits(maker) {
                continue;
            }
            let better = best.is_none_or(|b| {
                let held = &self.waiting[b];
                let cheaper = match taker.side {
                    Side::Buy => maker.price < held.price,
                    Side::Sell => maker.price > held.price,
                };
                cheaper || (maker.price == held.price && maker.number < held.number)
            });
            if better {
                best = Some(i);
            }
        }
        best
    }

    /// Takes an order; returns who it met and for how much, what waits and
    /// what is dropped, or `None` if it is refused.
    fn take(&mut self, taker: &Order, kind: Kind, max_fills: usize) -> Option<Took> {
        let in_use = self.waiting.iter().any(|o| o.number == taker.number);
        if taker.quantity == 0 || taker.price == 0 || in_use {
            return None;
        }
        if kind == Kind::PostOnly && self.next(taker).is_some() {
            return None;
        }
        let mut left = taker.quantity;
        let mut met = Vec::new();
        let mut stopped = false;
        while left > 0 {
            let Some(i) = self.next(taker) else { break };
            if self.waiting[i].party == taker.party || met.len() == max_fills {
                stopped = true;
                break;
            }
            let q = left.min(self.waiting[i].quantity);
            met.push((self.waiting[i].number, self.waiting[i].price, q));
            left -= q;
            self.waiting[i].quantity -= q;
            if self.waiting[i].quantity == 0 {
                self.waiting.remove(i);
            }
        }
        let rests = if stopped || kind == Kind::ImmediateOrCancel {
            0
        } else {
            left
        };
        if rests > 0 {
            self.waiting.push(Order {
                quantity: rests,
                ..*taker
            });
        }
        Some((met, rests, left - rests))
    }

    /// One side as the real book lists it: next to trade first.
    fn side(&self, side: Side) -> Vec<Order> {
        let mut orders: Vec<Order> = self
            .waiting
            .iter()
            .filter(|o| o.side == side)
            .copied()
            .collect();
        orders.sort_by_key(|o| match side {
            Side::Buy => (u64::MAX - o.price, o.number),
            Side::Sell => (o.price, o.number),
        });
        orders
    }
}

#[derive(Clone, Debug)]
enum Step {
    Take(Order, Kind),
    Cancel(u64),
}

fn step() -> impl Strategy<Value = Step> {
    let side = prop_oneof![Just(Side::Buy), Just(Side::Sell)];
    let kind = prop_oneof![
        4 => Just(Kind::Limit),
        2 => Just(Kind::ImmediateOrCancel),
        1 => Just(Kind::PostOnly),
    ];
    // Few parties and a narrow band of prices, so that orders meet, queue
    // behind each other and run into their owners' other orders.
    let take = (1..=4u64, side, 95..=105u64, 0..=9u64, kind).prop_map(
        |(party, side, price, quantity, kind)| {
            Step::Take(order(0, party, side, price, quantity), kind)
        },
    );
    prop_oneof![6 => take, 1 => (1..=40u64).prop_map(Step::Cancel)]
}

proptest! {
    #[test]
    fn any_run_of_orders_ends_as_a_plain_list_says_it_should(
        steps in prop::collection::vec(step(), 1..60),
        max_fills in prop_oneof![Just(1usize), Just(3), Just(NO_LIMIT)],
    ) {
        let mut orders = Orders::new();
        let mut plain = Plain::default();
        let mut reused = Plan::default();
        for (i, step) in steps.into_iter().enumerate() {
            match step {
                Step::Take(mut o, kind) => {
                    o.number = u64::try_from(i).unwrap() + 1;
                    let before = orders.clone();
                    let planned = orders.plan(&o, kind, max_fills);
                    // Planning is reading.
                    prop_assert_eq!(&orders, &before);
                    let said = plain.take(&o, kind, max_fills);
                    match (planned, said) {
                        (Err(why), None) => {
                            let mut at_once = before.clone();
                            let refused = at_once.take_into(&o, kind, max_fills, &mut reused);
                            prop_assert_eq!(refused, Err(why));
                            prop_assert_eq!(&at_once, &before);
                        }
                        (Ok(plan), Some((met, rests, dropped))) => {
                            // Taken in one walk it is the same, into
                            // whatever plan was there.
                            let mut at_once = before.clone();
                            at_once.take_into(&o, kind, max_fills, &mut reused).unwrap();
                            prop_assert_eq!(&reused, &plan);
                            orders.apply(&o, &plan);
                            prop_assert_eq!(&at_once, &orders);
                            let fills: Vec<(u64, u64, u64)> = plan
                                .fills
                                .iter()
                                .map(|f| (f.maker.number, f.maker.price, f.quantity))
                                .collect();
                            prop_assert_eq!(fills, met);
                            prop_assert_eq!((plan.rests, plan.dropped), (rests, dropped));
                            // Every unit asked for is accounted for.
                            prop_assert_eq!(plan.traded() + rests + dropped, o.quantity);
                        }
                        (planned, said) => prop_assert!(false, "{planned:?} against {said:?}"),
                    }
                }
                Step::Cancel(number) => {
                    let at = plain.waiting.iter().position(|o| o.number == number);
                    let said = at.map(|at| plain.waiting.remove(at));
                    prop_assert_eq!(orders.cancel(number), said);
                }
            }
            for side in [Side::Buy, Side::Sell] {
                let real: Vec<Order> = orders.waiting(side).copied().collect();
                prop_assert_eq!(real, plain.side(side));
            }
            prop_assert_eq!(orders.len(), plain.waiting.len());
            // A buyer never waits at a price a waiting seller would take.
            prop_assert!(!orders.crossed());
        }
    }
}

/// A second plain list, for orders whose numbers do not rise with time.
#[derive(Default)]
struct Listed(Vec<Order>);

impl Listed {
    fn sorted(&self, side: Side) -> Vec<Order> {
        let mut side: Vec<Order> = self.0.iter().filter(|o| o.side == side).copied().collect();
        side.sort_by_key(|o| match o.side {
            Side::Buy => (u64::MAX - o.price, o.number),
            Side::Sell => (o.price, o.number),
        });
        side
    }

    /// The trades an arriving order makes, as (maker, quantity), and the
    /// rest of it waits.
    fn take(&mut self, mut order: Order) -> Vec<(u64, u64)> {
        let other = match order.side {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        };
        let mut trades = Vec::new();
        for maker in self.sorted(other) {
            let meets = match order.side {
                Side::Buy => maker.price <= order.price,
                Side::Sell => maker.price >= order.price,
            };
            if order.quantity == 0 || !meets {
                break;
            }
            let size = maker.quantity.min(order.quantity);
            trades.push((maker.number, size));
            order.quantity -= size;
            let at = self
                .0
                .iter()
                .position(|o| o.number == maker.number)
                .unwrap();
            if maker.quantity == size {
                self.0.remove(at);
            } else {
                self.0[at].quantity -= size;
            }
        }
        if order.quantity > 0 {
            self.0.push(order);
        }
        trades
    }

    fn cancel(&mut self, number: u64) -> Option<Order> {
        let at = self.0.iter().position(|o| o.number == number)?;
        Some(self.0.remove(at))
    }
}

proptest! {
    /// Through any run of orders and cancels, at few prices so that the
    /// queues grow long and are cut in the middle, the book trades and
    /// keeps what the plain list does. Numbers are dealt out of order, as
    /// a book read back from its reservations meets them.
    #[test]
    fn long_queues_cut_in_the_middle_and_numbers_out_of_order_keep_their_order(
        steps in prop::collection::vec((0u8..10, any::<bool>(), 95u64..106, 1u64..40, any::<u16>()), 1..400),
    ) {
        let mut orders = Orders::new();
        let mut plain = Listed::default();
        let mut dealt: Vec<u64> = Vec::new();
        for (step, (what, buy, price, quantity, pick)) in steps.into_iter().enumerate() {
            if what < 3 && !dealt.is_empty() {
                let number = dealt[usize::from(pick) % dealt.len()];
                prop_assert_eq!(orders.cancel(number), plain.cancel(number));
            } else {
                // Every order its own trader, so none meets itself; and
                // numbers that do not rise with time.
                let number = (step as u64 + 1) * 1000 + u64::from(pick) % 1000;
                let number = if pick % 5 == 0 { number - 4000.min(number - 1) } else { number };
                if dealt.contains(&number) {
                    continue;
                }
                dealt.push(number);
                let side = if buy { Side::Buy } else { Side::Sell };
                let arriving = order(number, number, side, price, quantity);
                let plan = orders.take(&arriving, Kind::Limit, NO_LIMIT).unwrap();
                let trades: Vec<(u64, u64)> =
                    plan.fills.iter().map(|f| (f.maker.number, f.quantity)).collect();
                prop_assert_eq!(trades, plain.take(arriving));
            }
            for side in [Side::Buy, Side::Sell] {
                let waiting: Vec<Order> = orders.waiting(side).copied().collect();
                prop_assert_eq!(&waiting, &plain.sorted(side));
                prop_assert_eq!(orders.best(side), waiting.first());
            }
            prop_assert_eq!(orders.len(), plain.0.len());
            prop_assert!(!orders.crossed());
        }
    }
}

#[test]
fn a_plan_gone_stale_cannot_put_one_number_in_the_book_twice() {
    let mut orders = Orders::new();
    let seven = order(7, 1, Side::Buy, 100, 5);
    let plan = orders.plan(&seven, Kind::Limit, NO_LIMIT).unwrap();
    orders.rest(order(7, 1, Side::Buy, 100, 3)).unwrap();
    orders.apply(&seven, &plan);
    assert_eq!(numbers(&orders, Side::Buy), [7]);
    orders.cancel(7);
    assert!(orders.is_empty());
    assert_eq!(orders.best(Side::Buy), None);
}

#[test]
fn a_number_in_use_is_known_whatever_order_numbers_come_in() {
    let mut orders = Orders::new();
    for number in [5, 3, 9, 1] {
        orders.rest(order(number, 1, Side::Buy, 100, 5)).unwrap();
    }
    for number in [5, 3, 9, 1] {
        let again = order(number, 2, Side::Sell, 200, 5);
        assert_eq!(orders.rest(again), Err(Refused::NumberTaken));
        let plan = orders.plan(&again, Kind::Limit, NO_LIMIT);
        assert_eq!(plan, Err(Refused::NumberTaken));
    }
    assert_eq!(numbers(&orders, Side::Buy), [1, 3, 5, 9]);
}

/// A plan may be older than the book it is applied to.
#[test]
fn a_plan_gone_stale_changes_only_the_orders_it_names() {
    let taker = order(10, 9, Side::Buy, 101, 5);
    let left = |quantity| {
        let waiting = [
            order(1, 1, Side::Sell, 100, 2),
            order(2, 2, Side::Sell, 101, quantity),
        ];
        let mut orders = book(&waiting);
        let plan = orders
            .plan(&taker, Kind::ImmediateOrCancel, NO_LIMIT)
            .unwrap();
        // The first to trade has gone, and somebody better has come.
        orders.cancel(1);
        orders.rest(order(3, 3, Side::Sell, 99, 7)).unwrap();
        orders.apply(&taker, &plan);
        let all = orders.waiting(Side::Sell);
        all.map(|o| (o.number, o.quantity)).collect::<Vec<_>>()
    };
    assert_eq!(left(3), [(3, 7)]);
    assert_eq!(left(8), [(3, 7), (2, 5)]);
}
