//! Proofs that the order book does as it is told, run by `cargo kani`.
//!
//! The telling is [`Told`]: the waiting orders in no sequence, where whoever
//! trades next is looked for among all of them. Each proof starts from any
//! book of a few orders, of any numbers, prices, sizes and
//! traders, with the links between them as [`Told::holds`] says. It does one
//! thing to the book and to the telling, and shows that the answers are the
//! same and that the links hold again. So by induction they hold after any
//! history in which no more than two wait when an order comes.
//!
//! The standard library's two maps are taken as given: [`Few`] stands in for
//! both.

use super::{At, Fill, Kind, Level, NONE, Node, Order, Orders, Plan, Prices, Refused, Side, Stop};

/// At most this many wait, before and after the step that is proven.
const ROOM: usize = 3;

/// All that is assumed of a map: a key has the value last given to it.
/// Loops here are over numbers and not iterators, which a solver finds
/// harder.
#[derive(Clone, Debug)]
pub(super) struct Few<K, V> {
    used: [bool; ROOM],
    keys: [K; ROOM],
    values: [V; ROOM],
}

impl<K: Copy + Default, V: Copy + Nothing> Default for Few<K, V> {
    fn default() -> Self {
        Few {
            used: [false; ROOM],
            keys: [K::default(); ROOM],
            values: [V::NOTHING; ROOM],
        }
    }
}

/// What lies where there is no value.
pub(super) trait Nothing {
    const NOTHING: Self;
}

impl Nothing for At {
    const NOTHING: At = NONE;
}

impl Nothing for Level {
    const NOTHING: Level = Level {
        first: NONE,
        last: NONE,
    };
}

impl<K: Copy + Ord + Default, V: Copy + Nothing> Few<K, V> {
    pub(super) fn new() -> Self {
        Few::default()
    }

    /// Where `key` is, or [`ROOM`].
    fn place(&self, key: K) -> usize {
        let mut place = ROOM;
        for at in 0..ROOM {
            if self.used[at] && self.keys[at] == key {
                place = at;
            }
        }
        place
    }

    pub(super) fn get(&self, key: &K) -> Option<&V> {
        self.values.get(self.place(*key))
    }

    pub(super) fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let at = self.place(*key);
        self.values.get_mut(at)
    }

    pub(super) fn contains_key(&self, key: &K) -> bool {
        self.place(*key) < ROOM
    }

    pub(super) fn insert(&mut self, key: K, value: V) {
        let mut place = self.place(key);
        for at in 0..ROOM {
            if place == ROOM && !self.used[at] {
                place = at;
            }
        }
        self.set(place, key, value);
    }

    fn set(&mut self, at: usize, key: K, value: V) {
        self.used[at] = true;
        self.keys[at] = key;
        self.values[at] = value;
    }

    pub(super) fn remove(&mut self, key: &K) -> Option<V> {
        let at = self.place(*key);
        if at == ROOM {
            return None;
        }
        self.used[at] = false;
        Some(self.values[at])
    }

    pub(super) fn entry(&mut self, key: K) -> Entry<'_, K, V> {
        Entry(self, key)
    }

    /// Where the lowest key is, of all or of those above `above`.
    fn next(&self, above: Option<K>) -> usize {
        let mut place = ROOM;
        for at in 0..ROOM {
            if self.used[at]
                && above.is_none_or(|a| self.keys[at] > a)
                && (place == ROOM || self.keys[at] < self.keys[place])
            {
                place = at;
            }
        }
        place
    }

    pub(super) fn pop_first(&mut self) -> Option<(K, V)> {
        let at = self.next(None);
        if at == ROOM {
            return None;
        }
        self.used[at] = false;
        Some((self.keys[at], self.values[at]))
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        let mut last = None;
        std::iter::from_fn(move || {
            let at = self.next(last);
            last = Some(*self.keys.get(at)?);
            self.values.get(at)
        })
    }

    pub(super) fn len(&self) -> usize {
        let mut len = 0;
        for at in 0..ROOM {
            len += usize::from(self.used[at]);
        }
        len
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub(super) struct Entry<'a, K, V>(&'a mut Few<K, V>, K);

impl<'a, K: Copy + Ord + Default, V: Copy + Nothing> Entry<'a, K, V> {
    pub(super) fn or_insert(self, value: V) -> &'a mut V {
        if !self.0.contains_key(&self.1) {
            self.0.insert(self.1, value);
        }
        self.0.get_mut(&self.1).unwrap()
    }
}

fn any_side() -> Side {
    if kani::any() { Side::Buy } else { Side::Sell }
}

/// Any order a book takes.
fn any_order() -> Order {
    let order = Order {
        number: kani::any(),
        party: kani::any(),
        side: any_side(),
        price: kani::any(),
        quantity: kani::any(),
    };
    kani::assume(order.price > 0 && order.quantity > 0);
    order
}

/// Who waits, each at the place in memory where the book keeps it.
#[derive(Clone, Copy)]
struct Told {
    waits: [bool; ROOM],
    orders: [Order; ROOM],
}

/// Whether `a` trades before `b`, who waits on the same side.
fn goes_first(a: &Order, b: &Order) -> bool {
    let better = match a.side {
        Side::Buy => a.price > b.price,
        Side::Sell => a.price < b.price,
    };
    better || (a.price == b.price && a.number < b.number)
}

/// `at` as the book writes it.
fn slot(at: usize) -> At {
    At::try_from(at).unwrap()
}

impl Told {
    fn there(&self, at: usize, side: Side) -> bool {
        self.waits[at] && self.orders[at].side == side
    }

    /// Whom nobody goes before, of those on `side` that `among` lets in.
    fn first(&self, side: Side, among: impl Fn(&Order) -> bool) -> At {
        let (mut first, mut place) = (self.orders[0], NONE);
        for at in 0..ROOM {
            let order = &self.orders[at];
            if self.there(at, side) && among(order) && (place == NONE || goes_first(order, &first))
            {
                (first, place) = (*order, slot(at));
            }
        }
        place
    }

    /// Whom everybody there goes before.
    fn last(&self, side: Side, among: impl Fn(&Order) -> bool) -> At {
        let (mut last, mut place) = (self.orders[0], NONE);
        for at in 0..ROOM {
            let order = &self.orders[at];
            if self.there(at, side) && among(order) && (place == NONE || goes_first(&last, order)) {
                (last, place) = (*order, slot(at));
            }
        }
        place
    }

    /// The best price on a side.
    fn best(&self, side: Side) -> Option<u64> {
        let mut best = None;
        for at in 0..ROOM {
            let price = self.orders[at].price;
            let better = |best| match side {
                Side::Buy => price > best,
                Side::Sell => price < best,
            };
            if self.there(at, side) && best.is_none_or(better) {
                best = Some(price);
            }
        }
        best
    }

    /// Who is next to `order` at its price: ahead of it and behind it.
    fn neighbours(&self, order: &Order) -> (At, At) {
        let there = |o: &Order| o.price == order.price;
        (
            self.last(order.side, |o| there(o) && o.number < order.number),
            self.first(order.side, |o| there(o) && o.number > order.number),
        )
    }

    /// The first and the last at a price.
    fn level(&self, side: Side, price: u64) -> Level {
        Level {
            first: self.first(side, |o| o.price == price),
            last: self.last(side, |o| o.price == price),
        }
    }

    fn has(&self, number: u64) -> bool {
        let mut has = false;
        for at in 0..ROOM {
            has |= self.waits[at] && self.orders[at].number == number;
        }
        has
    }

    fn crossed(&self) -> bool {
        match (self.best(Side::Buy), self.best(Side::Sell)) {
            (Some(bid), Some(ask)) => bid >= ask,
            _ => false,
        }
    }

    /// Notes that `order` waits now, where the book has put it.
    fn put(&mut self, order: Order, orders: &Orders) {
        let at = *orders.places.get(&order.number).unwrap() as usize;
        assert!(!self.waits[at], "nobody is written over");
        self.waits[at] = true;
        self.orders[at] = order;
    }

    /// Whether `said` and `plan` are what happens when `order` arrives, told
    /// as plainly as it can be; and lets it happen. What of the order comes to
    /// wait is for the caller to [`Told::put`].
    fn takes(
        &mut self,
        order: &Order,
        kind: Kind,
        most: usize,
        said: Result<(), Refused>,
        plan: &Plan,
    ) -> bool {
        if self.has(order.number) {
            return said == Err(Refused::NumberTaken);
        }
        let next = |told: &Told| told.first(order.side.opposite(), |o| order.accepts(o.price));
        if kind == Kind::PostOnly && next(self) != NONE {
            return said == Err(Refused::WouldTrade);
        }
        let mut right = said.is_ok() && plan.fills.len() <= most;
        let mut left = order.quantity;
        for i in 0..ROOM {
            if right && i < plan.fills.len() {
                let at = next(self);
                if at == NONE || left == 0 {
                    // It trades only while it can.
                    return false;
                }
                // With whoever is next, as much as both want, and never with
                // itself.
                let maker = &mut self.orders[at as usize];
                let quantity = left.min(maker.quantity);
                right = plan.fills[i].maker == *maker
                    && plan.fills[i].quantity == quantity
                    && maker.party != order.party;
                maker.quantity -= quantity;
                self.waits[at as usize] = maker.quantity > 0;
                left -= quantity;
            }
        }
        let at = next(self);
        let stop = if left == 0 || at == NONE {
            None
        } else if self.orders[at as usize].party == order.party {
            Some(Stop::OwnOrder)
        } else {
            // It goes on for as long as it may.
            right &= plan.fills.len() == most;
            Some(Stop::TooManyFills)
        };
        let rests = kind != Kind::ImmediateOrCancel && stop.is_none();
        right
            && plan.stop == stop
            && plan.rests == if rests { left } else { 0 }
            && plan.dropped == if rests { 0 } else { left }
    }

    /// Any telling of `waiting` orders, and the book of it, with one more
    /// place that is free or with none. An order that comes to wait takes a
    /// free place or a new one, and which place it is means nothing, so the
    /// first ones stand for all.
    fn any(waiting: usize, spare: bool) -> (Told, Orders) {
        let mut told = Told {
            waits: [false; ROOM],
            orders: [any_order(); ROOM],
        };
        let mut orders = Orders::new();
        orders.slab = Vec::with_capacity(ROOM);
        orders.free = Vec::with_capacity(ROOM);
        orders.highest = kani::any();
        for at in 0..waiting + usize::from(spare) {
            let order = any_order();
            if at < waiting {
                kani::assume(order.number <= orders.highest && !told.has(order.number));
                told.waits[at] = true;
                told.orders[at] = order;
                orders.places.set(at, order.number, slot(at));
            } else {
                orders.free.push(slot(at));
            }
            // A free place holds whatever was there before.
            orders.slab.push(Node {
                order,
                ahead: kani::any(),
                behind: kani::any(),
            });
        }
        for at in 0..waiting {
            let order = told.orders[at];
            (orders.slab[at].ahead, orders.slab[at].behind) = told.neighbours(&order);
        }
        told.price(&mut orders.bids);
        told.price(&mut orders.asks);
        (told, orders)
    }

    fn price(&self, prices: &mut Prices) {
        prices.best = kani::any();
        let Some(best) = self.best(prices.side) else {
            return;
        };
        prices.best = best;
        prices.front = self.level(prices.side, best);
        for at in 0..ROOM {
            let price = self.orders[at].price;
            if self.there(at, prices.side) && price != best {
                let level = self.level(prices.side, price);
                if level.first == slot(at) {
                    prices.others.set(at, prices.rank(price), level);
                }
            }
        }
    }

    /// Whether `orders` is the book of this telling, down to every link.
    fn holds(&self, orders: &Orders) {
        let mut waiting = 0;
        for at in 0..ROOM {
            if self.waits[at] {
                let order = self.orders[at];
                waiting += 1;
                let node = orders.slab[at];
                let (ahead, behind) = self.neighbours(&order);
                assert!(node.order == order, "an order is as it should be");
                assert!(node.ahead == ahead, "it stands behind the right one");
                assert!(node.behind == behind, "and ahead of the right one");
                assert!(orders.places.get(&order.number) == Some(&slot(at)));
                assert!(order.number <= orders.highest);
            } else if at < orders.slab.len() {
                let mut free = false;
                for i in 0..ROOM {
                    free |= i < orders.free.len() && orders.free[i] == slot(at);
                }
                assert!(free, "no place is lost");
            }
        }
        assert!(orders.places.len() == waiting, "nobody else waits");
        assert!(orders.free.len() + waiting == orders.slab.len());
        self.prices_hold(&orders.bids);
        self.prices_hold(&orders.asks);
    }

    fn prices_hold(&self, prices: &Prices) {
        let Some(best) = self.best(prices.side) else {
            assert!(prices.front.first == NONE && prices.front.last == NONE);
            assert!(prices.others.is_empty(), "no price is empty");
            return;
        };
        let same = |a: Level, b: Level| a.first == b.first && a.last == b.last;
        assert!(prices.best == best, "the best is at hand");
        assert!(same(prices.front, self.level(prices.side, best)));
        let mut others = 0;
        for at in 0..ROOM {
            let price = self.orders[at].price;
            if self.there(at, prices.side) && price != best {
                let level = self.level(prices.side, price);
                if level.first == slot(at) {
                    others += 1;
                    let kept = prices.others.get(&prices.rank(price));
                    assert!(same(*kept.unwrap(), level));
                }
            }
        }
        assert!(prices.others.len() == others, "and no price is empty");
    }
}

fn any_kind() -> Kind {
    match kani::any::<u8>() {
        0 => Kind::Limit,
        1 => Kind::ImmediateOrCancel,
        _ => Kind::PostOnly,
    }
}

/// Any order that arrives on `side`, of any kind, with a limit on how many it
/// may meet and an empty plan to write on.
fn arriving(side: Side) -> (Order, Kind, usize, Plan) {
    let most = kani::any();
    kani::assume(most <= ROOM);
    let plan = Plan {
        fills: Vec::with_capacity(ROOM),
        ..Plan::default()
    };
    (
        Order {
            side,
            ..any_order()
        },
        any_kind(),
        most,
        plan,
    )
}

/// An arriving order trades with whoever is best and, at one price, came
/// first, one after the other; what is left waits in its place or is
/// dropped; and a book that was not crossed does not become so.
fn meets_the_best_and_then_the_first(waiting: usize, spare: bool, side: Side) {
    let (mut told, mut orders) = Told::any(waiting, spare);
    let (order, kind, most, mut plan) = arriving(side);
    let crossed = told.crossed();
    let said = orders.take_into(&order, kind, most, &mut plan);
    assert!(told.takes(&order, kind, most, said, &plan));
    if said.is_ok() && plan.rests > 0 {
        let quantity = plan.rests;
        told.put(Order { quantity, ..order }, &orders);
    }
    told.holds(&orders);
    assert!(crossed || !told.crossed());
    kani::cover!(
        said.is_ok() && plan.fills.len() == waiting,
        "all of them trade"
    );
}

/// What is planned is what would happen.
fn a_plan_is_what_would_happen(waiting: usize, side: Side) {
    let (mut told, orders) = Told::any(waiting, false);
    let (order, kind, most, mut plan) = arriving(side);
    let said = orders.plan_into(&order, kind, most, &mut plan);
    assert!(told.takes(&order, kind, most, said, &plan));
}

/// And doing it leaves the book as if it had happened. A plan is done one
/// fill after the other and then what is left is put to wait, so a plan of
/// one fill and a plan of none are all there is to show. An order that is met
/// is first in line by then and never looked for: the two ways of looking are
/// replaced by [`never`].
fn a_planned_fill_is_done(waiting: usize, side: Side) {
    let (mut told, mut orders) = Told::any(waiting, false);
    let (order, kind, most, mut plan) = arriving(side);
    plan.fills.push(Fill {
        maker: any_order(),
        quantity: kani::any(),
    });
    plan.dropped = kani::any();
    plan.stop = any_stop();
    kani::assume(told.takes(&order, kind, most, Ok(()), &plan));
    orders.apply(&order, &plan);
    told.holds(&orders);
    kani::cover!(true, "there is such a plan");
}

/// The other half: what is left of an order, or all of it, meets nobody and
/// waits.
fn a_planned_rest_is_done(waiting: usize, spare: bool, side: Side) {
    let (mut told, mut orders) = Told::any(waiting, spare);
    let (order, kind, most, mut plan) = arriving(side);
    plan.rests = kani::any();
    kani::assume(plan.rests > 0 && plan.rests <= order.quantity);
    let quantity = plan.rests;
    let left = Order { quantity, ..order };
    kani::assume(told.takes(&left, kind, most, Ok(()), &plan));
    orders.apply(&order, &plan);
    told.put(left, &orders);
    told.holds(&orders);
    kani::cover!(true, "there is such a plan");
}

/// An order for nothing, or at no price, is refused before anything is done
/// to the book: `begin` is where trading and planning both begin.
fn nothing_is_refused() {
    let (told, mut orders) = Told::any(0, false);
    let (mut order, _, _, mut plan) = arriving(any_side());
    let said = if kani::any() {
        order.quantity = 0;
        Refused::NoQuantity
    } else {
        order.price = 0;
        Refused::NoPrice
    };
    assert!(orders.begin(&order, &mut plan) == Err(said));
    assert!(orders.rest(order) == Err(said));
    told.holds(&orders);
}

fn any_stop() -> Option<Stop> {
    match kani::any::<u8>() {
        0 => Some(Stop::OwnOrder),
        1 => Some(Stop::TooManyFills),
        _ => None,
    }
}

/// What cannot be reached. That it is not is part of the proof.
fn never<T>(_: &mut Orders, _: u64) -> Option<T> {
    unreachable!("the next in line is first in its queue")
}

fn never_cancelled(orders: &mut Orders, number: u64) -> Option<Order> {
    never(orders, number)
}

fn never_looked_for(orders: &mut Orders, number: u64) -> Option<&mut Order> {
    never::<()>(orders, number).and(None)
}

/// A cancelled order is out, whoever stood next to it, and nobody else has
/// moved.
fn a_cancel_moves_nobody_else(waiting: usize) {
    let (mut told, mut orders) = Told::any(waiting, false);
    let number = kani::any();
    let gone = orders.cancel(number);
    let mut expected = None;
    for at in 0..ROOM {
        if told.waits[at] && told.orders[at].number == number {
            told.waits[at] = false;
            expected = Some(told.orders[at]);
        }
    }
    assert!(gone == expected);
    told.holds(&orders);
}

/// An order put back takes the place its number gives it, also ahead of
/// others.
fn an_order_put_back_stands_by_its_number(waiting: usize, spare: bool) {
    let (mut told, mut orders) = Told::any(waiting, spare);
    let order = any_order();
    let taken = told.has(order.number);
    assert!(orders.rest(order).is_err() == taken);
    if !taken {
        told.put(order, &orders);
    }
    told.holds(&orders);
}

/// One proof for each number of orders that wait: a solver is quicker with
/// three questions than with one that has three cases.
macro_rules! proofs {
    ($($(#[$more:meta])* $name:ident = $claim:ident($($how:expr),*);)*) => {$(
        #[kani::proof]
        $(#[$more])*
        #[kani::unwind(4)]
        fn $name() {
            $claim($($how),*);
        }
    )*};
}

proofs! {
    a_buyer_meets_the_best_and_then_the_first_of_0 = meets_the_best_and_then_the_first(0, false, Side::Buy);
    a_buyer_meets_the_best_and_then_the_first_of_0_beside_a_free_place = meets_the_best_and_then_the_first(0, true, Side::Buy);
    a_buyer_meets_the_best_and_then_the_first_of_1 = meets_the_best_and_then_the_first(1, false, Side::Buy);
    a_buyer_meets_the_best_and_then_the_first_of_1_beside_a_free_place = meets_the_best_and_then_the_first(1, true, Side::Buy);
    a_buyer_meets_the_best_and_then_the_first_of_2 = meets_the_best_and_then_the_first(2, false, Side::Buy);
    a_buyer_meets_the_best_and_then_the_first_of_2_beside_a_free_place = meets_the_best_and_then_the_first(2, true, Side::Buy);
    a_seller_meets_the_best_and_then_the_first_of_0 = meets_the_best_and_then_the_first(0, false, Side::Sell);
    a_seller_meets_the_best_and_then_the_first_of_0_beside_a_free_place = meets_the_best_and_then_the_first(0, true, Side::Sell);
    a_seller_meets_the_best_and_then_the_first_of_1 = meets_the_best_and_then_the_first(1, false, Side::Sell);
    a_seller_meets_the_best_and_then_the_first_of_1_beside_a_free_place = meets_the_best_and_then_the_first(1, true, Side::Sell);
    a_seller_meets_the_best_and_then_the_first_of_2 = meets_the_best_and_then_the_first(2, false, Side::Sell);
    a_seller_meets_the_best_and_then_the_first_of_2_beside_a_free_place = meets_the_best_and_then_the_first(2, true, Side::Sell);
    a_plan_of_a_buyer_is_what_would_happen_to_0 = a_plan_is_what_would_happen(0, Side::Buy);
    a_plan_of_a_buyer_is_what_would_happen_to_1 = a_plan_is_what_would_happen(1, Side::Buy);
    a_plan_of_a_buyer_is_what_would_happen_to_2 = a_plan_is_what_would_happen(2, Side::Buy);
    a_plan_of_a_seller_is_what_would_happen_to_0 = a_plan_is_what_would_happen(0, Side::Sell);
    a_plan_of_a_seller_is_what_would_happen_to_1 = a_plan_is_what_would_happen(1, Side::Sell);
    a_plan_of_a_seller_is_what_would_happen_to_2 = a_plan_is_what_would_happen(2, Side::Sell);
    #[kani::stub(Orders::cancel, never_cancelled)]
    #[kani::stub(Orders::waiting_mut, never_looked_for)]
    a_planned_fill_of_a_buyer_is_done_to_1 = a_planned_fill_is_done(1, Side::Buy);
    #[kani::stub(Orders::cancel, never_cancelled)]
    #[kani::stub(Orders::waiting_mut, never_looked_for)]
    a_planned_fill_of_a_buyer_is_done_to_2 = a_planned_fill_is_done(2, Side::Buy);
    #[kani::stub(Orders::cancel, never_cancelled)]
    #[kani::stub(Orders::waiting_mut, never_looked_for)]
    a_planned_fill_of_a_seller_is_done_to_1 = a_planned_fill_is_done(1, Side::Sell);
    #[kani::stub(Orders::cancel, never_cancelled)]
    #[kani::stub(Orders::waiting_mut, never_looked_for)]
    a_planned_fill_of_a_seller_is_done_to_2 = a_planned_fill_is_done(2, Side::Sell);
    a_planned_rest_of_a_buyer_is_done_among_0 = a_planned_rest_is_done(0, false, Side::Buy);
    a_planned_rest_of_a_buyer_is_done_among_0_beside_a_free_place = a_planned_rest_is_done(0, true, Side::Buy);
    a_planned_rest_of_a_buyer_is_done_among_1 = a_planned_rest_is_done(1, false, Side::Buy);
    a_planned_rest_of_a_buyer_is_done_among_1_beside_a_free_place = a_planned_rest_is_done(1, true, Side::Buy);
    a_planned_rest_of_a_buyer_is_done_among_2 = a_planned_rest_is_done(2, false, Side::Buy);
    a_planned_rest_of_a_buyer_is_done_among_2_beside_a_free_place = a_planned_rest_is_done(2, true, Side::Buy);
    a_planned_rest_of_a_seller_is_done_among_0 = a_planned_rest_is_done(0, false, Side::Sell);
    a_planned_rest_of_a_seller_is_done_among_0_beside_a_free_place = a_planned_rest_is_done(0, true, Side::Sell);
    a_planned_rest_of_a_seller_is_done_among_1 = a_planned_rest_is_done(1, false, Side::Sell);
    a_planned_rest_of_a_seller_is_done_among_1_beside_a_free_place = a_planned_rest_is_done(1, true, Side::Sell);
    a_planned_rest_of_a_seller_is_done_among_2 = a_planned_rest_is_done(2, false, Side::Sell);
    a_planned_rest_of_a_seller_is_done_among_2_beside_a_free_place = a_planned_rest_is_done(2, true, Side::Sell);
    who_asks_for_nothing_or_names_no_price_is_refused = nothing_is_refused();
    a_cancel_moves_nobody_else_of_1 = a_cancel_moves_nobody_else(1);
    a_cancel_moves_nobody_else_of_2 = a_cancel_moves_nobody_else(2);
    a_cancel_moves_nobody_else_of_3 = a_cancel_moves_nobody_else(3);
    an_order_put_back_stands_by_its_number_among_0 = an_order_put_back_stands_by_its_number(0, false);
    an_order_put_back_stands_by_its_number_among_0_beside_a_free_place = an_order_put_back_stands_by_its_number(0, true);
    an_order_put_back_stands_by_its_number_among_1 = an_order_put_back_stands_by_its_number(1, false);
    an_order_put_back_stands_by_its_number_among_1_beside_a_free_place = an_order_put_back_stands_by_its_number(1, true);
    an_order_put_back_stands_by_its_number_among_2 = an_order_put_back_stands_by_its_number(2, false);
    an_order_put_back_stands_by_its_number_among_2_beside_a_free_place = an_order_put_back_stands_by_its_number(2, true);
}
