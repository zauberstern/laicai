//! A payment house, held to its book after everything that happens in it.

use std::collections::{BTreeMap, BTreeSet};

use laicai_book::{DurableBook, Ledger, MemStorage};
use laicai_core::{CellId, Currency};
use laicai_gate::paying::clock::{SECOND, date_of, midnight};
use laicai_gate::paying::day::{Figures, Money, figures, plan};
use laicai_gate::paying::{Broken, Effects, House, Name, Order, Place, Refusal, Standing, Sum};
use proptest::prelude::*;

const EUR: Ledger = Ledger::currency(Currency::EUR);
const USD: Ledger = Ledger::currency(Currency::USD);
const DAY: u32 = 20_261_223;

fn at(minute: u64) -> u64 {
    midnight(DAY).unwrap() + minute * 60
}

fn minute(of_day: u64) -> u32 {
    u32::try_from(at(of_day) / 60).unwrap()
}

/// A house with its book, checked after every step.
struct Desk {
    house: House,
    books: DurableBook<MemStorage>,
}

impl Desk {
    fn open(parties: u32) -> Desk {
        let house = House::new(
            CellId(7),
            (1..=parties).collect(),
            BTreeSet::from([EUR, USD]),
        );
        let (books, _) = DurableBook::open(MemStorage::default()).unwrap();
        let mut desk = Desk { house, books };
        for command in desk.house.open(desk.books.book()) {
            desk.books.submit(&command).unwrap();
        }
        desk.time(at(540)).unwrap();
        desk
    }

    fn checked(&self) {
        let sound = self.house.check(self.books.book());
        assert_eq!(sound, Ok(()));
    }

    fn time(&mut self, second: u64) -> Result<Effects, Refusal> {
        let done = self.house.time(&mut self.books, second).unwrap();
        self.checked();
        done
    }

    fn bring(&mut self, party: u32, key: u64, amount: u64) -> Effects {
        self.bring_in(EUR, party, key, amount)
    }

    fn bring_in(&mut self, asset: Ledger, party: u32, key: u64, amount: u64) -> Effects {
        let name = Name { party, key };
        let done = self
            .house
            .bring(&mut self.books, name, Sum { asset, amount });
        let done = done.unwrap().unwrap();
        self.checked();
        done
    }

    fn give(&mut self, order: &Order) -> Result<(Standing, Effects), Refusal> {
        let done = self.house.pay(&mut self.books, order).unwrap();
        self.checked();
        done
    }

    fn pay(&mut self, order: &Order) -> (Standing, Vec<Name>) {
        let (standing, effects) = self.give(order).unwrap();
        assert_eq!(effects.let_go, []);
        (standing, effects.settled)
    }

    fn has(&self, party: u32) -> i128 {
        self.has_of(EUR, party)
    }

    fn has_of(&self, asset: Ledger, party: u32) -> i128 {
        self.house
            .balance(self.books.book(), Place { party, asset })
    }

    fn standing(&self, party: u32, key: u64) -> Option<Standing> {
        self.house.standing(self.books.book(), Name { party, key })
    }

    /// The same house read back from nothing but the journal.
    fn restarted(mut self) -> Desk {
        let bytes = self.books.journal_mut().storage().bytes.clone();
        let (books, torn) = DurableBook::open(MemStorage { bytes }).unwrap();
        assert_eq!(torn, 0);
        let house = self.house.rebuild(books.book()).unwrap();
        let desk = Desk { house, books };
        desk.checked();
        desk
    }
}

fn eur(party: u32, key: u64, to: u32, amount: u64) -> Order {
    Order {
        name: Name { party, key },
        to,
        sum: Sum { asset: EUR, amount },
        priority: 5,
        against: None,
        from: 0,
        till: None,
    }
}

fn name(party: u32, key: u64) -> Name {
    Name { party, key }
}

use Standing::{Cancelled, Lapsed, Settled, Stopped, Waiting};

#[test]
fn a_payment_there_is_money_for_settles_at_once_and_for_good() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 100);
    assert_eq!(desk.pay(&eur(1, 1, 2, 60)), (Settled, vec![]));
    assert_eq!((desk.has(1), desk.has(2)), (40, 60));
    let back = desk.house.cancel(&mut desk.books, name(1, 1)).unwrap();
    assert_eq!(back, Err(Refusal::Over(Settled)));
}

#[test]
fn a_payment_there_is_no_money_for_waits_and_settles_when_there_is() {
    let mut desk = Desk::open(3);
    assert_eq!(desk.pay(&eur(1, 1, 2, 60)), (Waiting, vec![]));
    // It holds nothing: what comes in is the party's until it is enough.
    desk.bring(1, 1, 59);
    assert_eq!(desk.standing(1, 1), Some(Waiting));
    let mut desk = desk.restarted();
    assert_eq!(desk.bring(1, 2, 1).settled, [name(1, 1)]);
    assert_eq!((desk.has(1), desk.has(2)), (0, 60));
}

#[test]
fn money_that_arrives_goes_on_at_once_down_the_line() {
    let mut desk = Desk::open(4);
    desk.pay(&eur(3, 1, 4, 50));
    desk.pay(&eur(2, 1, 3, 50));
    desk.bring(1, 1, 50);
    let (standing, settled) = desk.pay(&eur(1, 1, 2, 50));
    assert_eq!(standing, Settled);
    assert_eq!(
        BTreeSet::from_iter(settled),
        BTreeSet::from([name(2, 1), name(3, 1)])
    );
    assert_eq!(desk.has(4), 50);
}

#[test]
fn payments_that_wait_for_each_other_settle_together_with_no_money() {
    let mut desk = Desk::open(3);
    assert_eq!(desk.pay(&eur(1, 1, 2, 100)).0, Waiting);
    assert_eq!(desk.pay(&eur(2, 1, 3, 90)).0, Waiting);
    desk.bring(1, 1, 9);
    // One more would close the loop, were it not a little short.
    assert_eq!(desk.pay(&eur(3, 1, 1, 90)).0, Waiting);
    assert_eq!(desk.bring(1, 2, 1).settled.len(), 3);
    assert_eq!([1, 2, 3].map(|p| desk.has(p)), [0, 10, 0]);
    // Every one of them is in the book for its full amount.
    let pays = desk.books.book().accounts().filter(|a| a.code == 65);
    assert_eq!(pays.map(|a| a.debits_posted).sum::<u128>(), 280);
}

#[test]
fn nobody_overtakes_unless_the_payer_says_so() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 50);
    assert_eq!(desk.pay(&eur(1, 1, 2, 80)).0, Waiting);
    assert_eq!(desk.pay(&eur(1, 2, 2, 10)).0, Waiting);
    let urgent = Order {
        priority: 0,
        ..eur(1, 3, 2, 20)
    };
    assert_eq!(desk.pay(&urgent).0, Settled);
    let done = desk.house.change(&mut desk.books, name(1, 1), 9).unwrap();
    assert_eq!(done.unwrap().settled, [name(1, 2)]);
    desk.checked();
    assert_eq!(desk.standing(1, 1), Some(Waiting));
    let mut desk = desk.restarted();
    assert_eq!(desk.bring(1, 2, 60).settled, [name(1, 1)]);
}

#[test]
fn both_halves_of_a_trade_settle_in_one_instant_or_neither_does() {
    let mut desk = Desk::open(2);
    let (euros, dollars) = (100, 108);
    let first = Order {
        against: Some(Sum {
            asset: USD,
            amount: dollars,
        }),
        ..eur(1, 1, 2, euros)
    };
    let second = Order {
        name: name(2, 1),
        to: 1,
        sum: Sum {
            asset: USD,
            amount: dollars,
        },
        against: Some(first.sum),
        ..first
    };
    desk.bring(1, 1, 100);
    // There is money for it, and yet it waits for the other half.
    assert_eq!(desk.pay(&first).0, Waiting);
    // Less than was agreed is no other half.
    let less = Order {
        sum: Sum {
            asset: USD,
            amount: 107,
        },
        name: name(2, 9),
        ..second
    };
    desk.bring_in(USD, 2, 1, 107);
    assert_eq!(desk.pay(&less).0, Waiting);
    desk.house
        .cancel(&mut desk.books, name(2, 9))
        .unwrap()
        .unwrap();
    assert_eq!(desk.pay(&second).0, Waiting);
    // Both have agreed now, and neither can go back on it alone.
    for name in [name(1, 1), name(2, 1)] {
        let back = desk.house.cancel(&mut desk.books, name).unwrap();
        assert_eq!(back, Err(Refusal::Agreed));
    }
    assert_eq!((desk.has(1), desk.has_of(USD, 1)), (100, 0));
    let mut desk = desk.restarted();
    assert_eq!(desk.bring_in(USD, 2, 2, 1).settled.len(), 2);
    assert_eq!((desk.has(1), desk.has_of(USD, 1)), (0, 108));
    assert_eq!((desk.has(2), desk.has_of(USD, 2)), (100, 0));
}

#[test]
fn a_limit_holds_payments_until_enough_comes_back_or_a_day_begins() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 1_000);
    desk.bring(2, 1, 1_000);
    let limit = |desk: &mut Desk, to, amount| {
        let done = desk.house.limit(&mut desk.books, 1, EUR, to, amount);
        let done = done.unwrap().unwrap();
        desk.checked();
        done
    };
    limit(&mut desk, Some(2), Some(100));
    assert_eq!(desk.pay(&eur(1, 1, 2, 80)).0, Settled);
    assert_eq!(desk.pay(&eur(1, 2, 2, 40)).0, Waiting);
    // What comes back makes room.
    assert_eq!(desk.pay(&eur(2, 1, 1, 20)), (Settled, vec![name(1, 2)]));
    assert_eq!(desk.pay(&eur(1, 3, 2, 1)).0, Waiting);
    let mut desk = desk.restarted();
    assert_eq!(desk.time(at(24 * 60)).unwrap().settled, [name(1, 3)]);
    limit(&mut desk, None, Some(10));
    assert_eq!(desk.pay(&eur(1, 4, 3, 10)).0, Waiting);
    assert_eq!(limit(&mut desk, None, None).settled, [name(1, 4)]);
}

#[test]
fn money_kept_back_is_there_for_what_is_urgent() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 100);
    let keep = |desk: &mut Desk, amount| {
        let sum = Sum { asset: EUR, amount };
        desk.house.keep(&mut desk.books, 1, sum).unwrap().unwrap()
    };
    keep(&mut desk, 70);
    assert_eq!(desk.pay(&eur(1, 1, 2, 40)).0, Waiting);
    let urgent = Order {
        priority: 0,
        ..eur(1, 2, 2, 60)
    };
    assert_eq!(desk.pay(&urgent).0, Settled);
    let mut desk = desk.restarted();
    assert_eq!(keep(&mut desk, 0).settled, [name(1, 1)]);
}

#[test]
fn a_payment_settles_from_its_time_and_is_let_go_at_its_time() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 100);
    let minute = |m| u32::try_from(at(m) / 60).unwrap();
    let later = Order {
        from: minute(600),
        ..eur(1, 1, 2, 30)
    };
    assert_eq!(desk.pay(&later).0, Waiting);
    // It is not in the way of others while its time has not come.
    assert_eq!(desk.pay(&eur(1, 2, 2, 20)).0, Settled);
    let mut desk = desk.restarted();
    assert_eq!(desk.time(at(599) + 59).unwrap(), Effects::default());
    assert_eq!(desk.time(at(600)).unwrap().settled, [name(1, 1)]);

    let short = Order {
        till: Some(at(660)),
        ..eur(1, 3, 2, 500)
    };
    assert_eq!(desk.pay(&short).0, Waiting);
    assert_eq!(desk.pay(&eur(1, 4, 2, 50)).0, Waiting);
    // Given another priority, it is good for no longer than it was.
    desk.house
        .change(&mut desk.books, name(1, 3), 4)
        .unwrap()
        .unwrap();
    desk.checked();
    let mut desk = desk.restarted();
    let done = desk.time(at(660)).unwrap();
    assert_eq!(done.let_go, [name(1, 3)]);
    assert_eq!(done.settled, [name(1, 4)]);
    assert_eq!(desk.standing(1, 3), Some(Lapsed));
    assert_eq!(desk.time(at(659)), Err(Refusal::Past));
}

#[test]
fn if_everybody_brings_what_the_house_asks_for_everything_settles() {
    let mut desk = Desk::open(3);
    desk.bring(2, 1, 5);
    for order in [
        eur(1, 1, 2, 100),
        eur(2, 1, 3, 130),
        eur(3, 1, 1, 60),
        eur(3, 2, 2, 20),
    ] {
        assert_eq!(desk.pay(&order).0, Waiting);
    }
    let alone = Order {
        against: Some(Sum {
            asset: USD,
            amount: 1,
        }),
        ..eur(3, 3, 1, 1)
    };
    desk.pay(&alone);
    let needs = desk.house.needs(desk.books.book());
    let place = |party| Place { party, asset: EUR };
    assert_eq!(needs.bring, [(place(1), 40), (place(2), 5)]);
    assert_eq!(needs.held, [name(3, 3)], "money does not find it a buyer");
    desk.bring(1, 1, 40);
    assert_eq!(desk.bring(2, 2, 5).settled.len(), 4);
}

#[test]
fn a_day_that_closes_lets_go_of_what_waits_and_undoes_nothing() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 50);
    desk.pay(&eur(1, 1, 2, 50));
    desk.pay(&eur(1, 2, 2, 70));
    let tomorrow = Order {
        from: u32::try_from(at(24 * 60 + 540) / 60).unwrap(),
        ..eur(1, 3, 2, 10)
    };
    desk.pay(&tomorrow);
    let (needs, effects) = desk.house.close(&mut desk.books).unwrap().unwrap();
    desk.checked();
    assert_eq!(needs.bring.len(), 1);
    assert_eq!(effects.let_go, [name(1, 2)]);
    assert_eq!((desk.has(1), desk.has(2)), (0, 50));
    let mut desk = desk.restarted();
    assert_eq!(desk.standing(1, 2), Some(Lapsed));
    assert_eq!(desk.give(&eur(1, 4, 2, 1)), Err(Refusal::Closed));
    let again = desk.house.close(&mut desk.books).unwrap();
    assert_eq!(again.unwrap_err(), Refusal::Closed);
    desk.time(at(24 * 60)).unwrap();
    desk.bring(1, 2, 11);
    assert_eq!(desk.pay(&eur(1, 4, 2, 1)).0, Settled);
    assert_eq!(desk.time(at(24 * 60 + 540)).unwrap().settled, [name(1, 3)]);
}

#[test]
fn a_suspended_party_neither_pays_nor_is_paid_and_what_settled_stays() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 30);
    desk.pay(&eur(1, 1, 2, 30));
    desk.pay(&eur(1, 2, 2, 10));
    desk.pay(&eur(3, 1, 1, 10));
    // This one waits behind a payment to the party that fails.
    desk.bring(3, 1, 5);
    desk.pay(&eur(3, 2, 2, 5));
    let done = desk.house.suspend(&mut desk.books, 1).unwrap().unwrap();
    desk.checked();
    assert_eq!(done.let_go, [name(1, 2), name(3, 1)]);
    assert_eq!(done.settled, [name(3, 2)]);
    assert_eq!(desk.has(2), 35);
    let mut desk = desk.restarted();
    assert_eq!(desk.standing(3, 1), Some(Stopped));
    for order in [eur(1, 5, 2, 1), eur(2, 5, 1, 1)] {
        assert_eq!(desk.give(&order), Err(Refusal::Suspended(1)));
    }
    desk.house.readmit(&mut desk.books, 1).unwrap().unwrap();
    let mut desk = desk.restarted();
    assert_eq!(desk.pay(&eur(2, 5, 1, 1)).0, Settled);
}

#[test]
fn a_payment_given_twice_is_one_payment() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 100);
    desk.bring(1, 1, 100);
    assert_eq!(desk.has(1), 100);
    let till = Some(at(700));
    let order = Order {
        till,
        ..eur(1, 1, 2, 60)
    };
    for _ in 0..2 {
        assert_eq!(desk.pay(&order).0, Settled);
        assert_eq!(desk.has(2), 60);
    }
    let waits = Order {
        till,
        ..eur(1, 2, 2, 60)
    };
    for _ in 0..2 {
        assert_eq!(desk.pay(&waits).0, Waiting);
    }
    desk.house
        .change(&mut desk.books, name(1, 2), 3)
        .unwrap()
        .unwrap();
    assert_eq!(desk.pay(&waits).0, Waiting);
    for other in [
        eur(1, 2, 3, 60),
        eur(1, 2, 2, 61),
        eur(1, 2, 2, 60),
        Order {
            priority: 3,
            ..waits
        },
    ] {
        assert_eq!(desk.give(&other), Err(Refusal::KeyTaken));
    }
    desk.house
        .cancel(&mut desk.books, name(1, 2))
        .unwrap()
        .unwrap();
    assert_eq!(desk.pay(&waits).0, Cancelled);
}

#[test]
fn what_makes_no_sense_is_refused_and_leaves_the_book_as_it_was() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 10);
    let before = desk.books.book().digest();
    let gbp = Ledger::currency(Currency::GBP);
    let mut refused = |order: Order, why| assert_eq!(desk.give(&order), Err(why));
    refused(eur(1, 1, 1, 5), Refusal::Self_);
    refused(eur(1, 1, 2, 0), Refusal::Nothing);
    refused(eur(1, 1, 9, 5), Refusal::Stranger(9));
    refused(eur(9, 1, 1, 5), Refusal::Stranger(9));
    let good = eur(1, 1, 2, 5);
    let sum = Sum {
        asset: gbp,
        amount: 5,
    };
    refused(Order { sum, ..good }, Refusal::Asset(gbp));
    let against = Some(good.sum);
    refused(Order { against, ..good }, Refusal::Asset(EUR));
    let priority = 10;
    refused(Order { priority, ..good }, Refusal::Priority(10));
    let till = Some(at(540));
    refused(Order { till, ..good }, Refusal::TooLate);
    let out = desk.house.take(
        &mut desk.books,
        name(1, 1),
        Sum {
            asset: EUR,
            amount: 11,
        },
    );
    assert_eq!(out.unwrap(), Err(Refusal::Short));
    assert_eq!(desk.books.book().digest(), before);
}

#[test]
fn a_book_that_does_not_hold_a_house_is_seen_for_what_it_is() {
    let mut desk = Desk::open(3);
    desk.pay(&eur(1, 1, 2, 5));
    let mut other = desk.house.clone();
    other = House::new(CellId(7), BTreeSet::from([1]), other.assets().collect());
    assert!(matches!(
        other.rebuild(desk.books.book()),
        Err(Broken::Reservation(_))
    ));
    // A house that forgot what waits is not this one.
    let empty = House::new(
        CellId(7),
        desk.house.parties().collect(),
        desk.house.assets().collect(),
    );
    assert_eq!(empty.check(desk.books.book()), Err(Broken::Memory));
}

#[derive(Clone, Debug)]
enum Step {
    Bring(u32, bool, u64),
    Take(u32, bool, u64),
    Pay(Order),
    Cancel(u32, u64),
    Change(u32, u64, u8),
    Keep(u32, u64),
    Limit(u32, Option<u32>, Option<u64>),
    Suspend(u32),
    Readmit(u32),
    Time(u64),
    Close,
    Restart,
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let party = 1u32..5;
    let order = (
        (party.clone(), 1u32..5, any::<bool>(), 1u64..20),
        prop_oneof![Just(0u8), Just(5), Just(9)],
        prop::option::weighted(0.3, 1u64..4),
        prop::option::weighted(0.15, 0u64..400),
        prop::option::weighted(0.15, 1u64..400),
    );
    let pay = order.prop_map(
        |((from, to, euros, amount), priority, against, starts, till)| {
            let (mine, other) = if euros { (EUR, USD) } else { (USD, EUR) };
            // Trades are drawn from few, so that halves meet.
            let (amount, against) = match against {
                Some(size) => (
                    size,
                    Some(Sum {
                        asset: other,
                        amount: size,
                    }),
                ),
                None => (amount, None),
            };
            Step::Pay(Order {
                name: name(from, 0),
                to,
                sum: Sum {
                    asset: mine,
                    amount,
                },
                priority,
                against,
                from: starts.map_or(0, |m| u32::try_from(at(540 + m) / 60).unwrap()),
                till: till.map(|m| at(540 + m)),
            })
        },
    );
    let key = 1u64..40;
    let step = prop_oneof![
        12 => pay,
        3 => (party.clone(), any::<bool>(), 1u64..15).prop_map(|(p, a, n)| Step::Bring(p, a, n)),
        1 => (party.clone(), any::<bool>(), 1u64..15).prop_map(|(p, a, n)| Step::Take(p, a, n)),
        1 => (party.clone(), key.clone()).prop_map(|(p, k)| Step::Cancel(p, k)),
        1 => (party.clone(), key, 0u8..10).prop_map(|(p, k, n)| Step::Change(p, k, n)),
        1 => (party.clone(), 0u64..10).prop_map(|(p, n)| Step::Keep(p, n)),
        1 => (party.clone(), prop::option::of(1u32..5), prop::option::of(0u64..20))
            .prop_map(|(p, to, n)| Step::Limit(p, to, n)),
        1 => party.clone().prop_map(Step::Suspend),
        1 => party.prop_map(Step::Readmit),
        1 => (0u64..2000).prop_map(Step::Time),
        1 => Just(Step::Close),
        1 => Just(Step::Restart),
    ];
    prop::collection::vec(step, 1..60)
}

/// Does all of it, and says how every payment ended.
fn run(steps: &[Step]) -> Desk {
    let mut desk = Desk::open(4);
    let mut keys = 0;
    let mut minute = 540;
    let mut ended: BTreeMap<Name, Standing> = BTreeMap::new();
    for step in steps {
        keys += 1;
        let (house, books) = (&mut desk.house, &mut desk.books);
        let asset = |euros: bool| if euros { EUR } else { USD };
        match step.clone() {
            Step::Bring(p, a, amount) => {
                let sum = Sum {
                    asset: asset(a),
                    amount,
                };
                house.bring(books, name(p, keys), sum).unwrap().unwrap();
            }
            Step::Take(p, a, amount) => {
                let sum = Sum {
                    asset: asset(a),
                    amount,
                };
                let _ = house.take(books, name(p, keys), sum).unwrap();
            }
            Step::Pay(order) => {
                let order = Order {
                    name: name(order.name.party, keys),
                    ..order
                };
                if house.pay(books, &order).unwrap().is_ok() {
                    ended.insert(order.name, Waiting);
                }
            }
            Step::Cancel(p, k) => {
                let _ = house.cancel(books, name(p, k)).unwrap();
            }
            Step::Change(p, k, n) => {
                let _ = house.change(books, name(p, k), n).unwrap();
            }
            Step::Keep(p, amount) => {
                let sum = Sum { asset: EUR, amount };
                house.keep(books, p, sum).unwrap().unwrap();
            }
            Step::Limit(p, to, amount) => {
                let _ = house.limit(books, p, EUR, to, amount).unwrap();
            }
            Step::Suspend(p) => {
                house.suspend(books, p).unwrap().unwrap();
            }
            Step::Readmit(p) => {
                house.readmit(books, p).unwrap().unwrap();
            }
            Step::Time(more) => {
                minute += more;
                house.time(books, at(minute)).unwrap().unwrap();
            }
            Step::Close => {
                let _ = house.close(books).unwrap();
            }
            Step::Restart => desk = desk.restarted(),
        }
        desk.checked();
        // What has ended has ended: nothing settles twice or comes back.
        for (name, before) in &mut ended {
            let now = desk.standing(name.party, name.key).unwrap();
            assert!(*before == Waiting || *before == now, "{name:?}");
            *before = now;
        }
    }
    desk
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(250))]

    /// After every step nothing waits that could settle, everybody's money
    /// is what was brought in, and the house is the one its book says.
    #[test]
    fn whatever_happens_nothing_waits_that_could_settle(steps in steps()) {
        run(&steps);
    }

    /// If everybody brings what is asked for, all but what is held settles.
    #[test]
    fn what_the_house_asks_for_is_enough(steps in steps()) {
        let mut desk = run(&steps);
        let needs = desk.house.needs(desk.books.book());
        for (key, (place, amount)) in (1_000..).zip(&needs.bring) {
            let amount = u64::try_from(*amount).unwrap();
            desk.bring_in(place.asset, place.party, key, amount);
        }
        let waiting = desk.house.all_waiting();
        let mut left: Vec<Name> = waiting.map(|w| w.order.name).collect();
        left.sort_unstable();
        let mut held = needs.held;
        held.sort_unstable();
        prop_assert_eq!(left, held);
    }

    /// A journal cut anywhere is a house after some whole step, and once it
    /// has done what the cut kept it from, nothing waits that could settle.
    #[test]
    fn a_crash_at_any_byte_leaves_a_house_that_can_go_on(
        steps in steps(),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut desk = run(&steps);
        let mut bytes = desk.books.journal_mut().storage().bytes.clone();
        bytes.truncate(cut.index(bytes.len() + 1));
        let (mut books, _) = DurableBook::open(MemStorage { bytes }).unwrap();
        for command in desk.house.open(books.book()) {
            books.submit(&command).unwrap();
        }
        let mut house = desk.house.rebuild(books.book()).unwrap();
        house.resume(&mut books).unwrap();
        prop_assert_eq!(house.check(books.book()), Ok(()));
    }
}

#[test]
fn a_days_figures_say_what_it_took_and_what_it_could_have_taken() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 40);
    desk.pay(&eur(1, 1, 2, 40));
    desk.pay(&eur(1, 2, 2, 100));
    desk.time(at(570)).unwrap();
    desk.pay(&eur(2, 1, 3, 100));
    desk.house
        .change(&mut desk.books, name(1, 2), 4)
        .unwrap()
        .unwrap();
    desk.time(at(600)).unwrap();
    assert_eq!(desk.pay(&eur(3, 1, 1, 100)).0, Settled);
    let of = |desk: &Desk| figures(desk.books.book(), &desk.house, DAY)[&EUR].clone();
    let day = of(&desk);
    assert_eq!((day.settled, day.value, day.at_once), (4, 340, 1));
    // Party 2 had the 40 to go on with, so nothing else had to move.
    assert_eq!(day.moved, 40);
    // With nothing waiting the first would have needed all of its 140, and
    // the others had come by theirs. In the end only the first is behind.
    assert_eq!(
        day.money,
        Money {
            least: 40,
            most: 140
        }
    );
    assert_eq!(day.used, 40);
    // An hour for a hundred, half an hour for another, none for the rest.
    assert_eq!(day.waited, (3_600 * 100 + 1_800 * 100) / 340);
    assert_eq!(day.longest, 3_600);
    assert_eq!(day.by_hour, [(9, 40), (10, 340)]);
    assert_eq!(of(&desk.restarted()), day);
}

#[test]
fn what_could_have_settled_counts_payments_that_could_have_been_split() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 60);
    // More than there is, and with only one to pay it: 60 of it could go.
    desk.pay(&eur(1, 1, 2, 100));
    desk.time(at(600)).unwrap();
    // Party 2 waits for that to pay 80, and could pay 60 of them.
    desk.pay(&eur(2, 1, 3, 80));
    desk.time(at(660)).unwrap();
    // Now 60 can go round, and once round all but the 40 party 1 lacks.
    desk.pay(&eur(3, 1, 1, 30));
    let of = |desk: &Desk| figures(desk.books.book(), &desk.house, DAY)[&EUR].clone();
    let day = of(&desk);
    assert_eq!((day.settled, day.waiting), (0, 3));
    assert_eq!(day.at_most, [(9, 60), (10, 120), (11, 90 + 80 + 30)]);
    // Ten more, and it all settles: nothing more could have.
    desk.bring(1, 2, 10);
    let day = of(&desk);
    assert_eq!((day.value, day.at_most.last()), (210, Some(&(11, 210))));
    assert_eq!(of(&desk.restarted()), day);
}

#[test]
fn what_settled_is_not_counted_as_money_that_was_there_too() {
    let mut desk = Desk::open(3);
    desk.bring(1, 1, 50);
    desk.pay(&eur(1, 1, 2, 50));
    desk.pay(&eur(2, 1, 3, 200));
    let at_most = |desk: &Desk, day| {
        let all = figures(desk.books.book(), &desk.house, day);
        all.get(&EUR).map(|f| f.at_most.clone()).unwrap_or_default()
    };
    // Party 2 has the fifty of party 1, once.
    assert_eq!(at_most(&desk, DAY), [(9, 100)]);
    // What waits is not yet tomorrow's.
    assert_eq!(at_most(&desk, DAY + 1), []);
}

#[test]
fn what_could_have_settled_is_still_told_when_the_day_is_over() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 50);
    desk.pay(&eur(1, 1, 2, 100));
    desk.pay(&eur(1, 2, 2, 10));
    let of = |desk: &Desk| {
        figures(desk.books.book(), &desk.house, DAY)[&EUR]
            .at_most
            .clone()
    };
    assert_eq!(of(&desk), [(9, 50)]);
    // Neither money that goes nor payments that are let go change it.
    desk.time(at(600)).unwrap();
    let out = Sum {
        asset: EUR,
        amount: 50,
    };
    desk.house
        .take(&mut desk.books, name(1, 2), out)
        .unwrap()
        .unwrap();
    assert_eq!(of(&desk), [(9, 50), (10, 50)]);
    desk.house
        .change(&mut desk.books, name(1, 1), 1)
        .unwrap()
        .unwrap();
    desk.house.close(&mut desk.books).unwrap().unwrap();
    assert_eq!(of(&desk), [(9, 50), (10, 50)]);
    assert_eq!(of(&desk.restarted()), [(9, 50), (10, 50)]);
}

#[test]
fn what_could_never_have_settled_is_not_counted() {
    let of = |desk: &Desk, day| figures(desk.books.book(), &desk.house, day);
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 50);
    // Nothing was to be paid yet, and no day that has not come has figures.
    assert!(of(&desk, DAY).is_empty());
    let later = |key, from| Order {
        from: minute(from),
        ..eur(1, key, 2, 10)
    };
    desk.pay(&later(1, 660));
    desk.pay(&later(2, 720));
    assert_eq!(of(&desk, DAY)[&EUR].at_most, []);
    assert!(of(&desk, DAY + 1).values().all(|f| f.at_most.is_empty()));
    // The first is taken back before it could go.
    desk.house
        .cancel(&mut desk.books, name(1, 1))
        .unwrap()
        .unwrap();
    desk.time(at(780)).unwrap();
    assert_eq!(of(&desk, DAY)[&EUR].at_most, [(9, 0), (12, 10)]);
}

/// Payments on one day, in the sequence of their seconds.
fn days() -> impl Strategy<Value = Vec<(u64, Order)>> {
    let one = (1u32..6, 1u32..6, 1u64..50, 0u64..120);
    prop::collection::vec(one, 1..40).prop_map(|all| {
        let mut second = at(540);
        let all = all.into_iter().filter(|(from, to, ..)| from != to);
        (1..)
            .zip(all)
            .map(|(key, (from, to, amount, later))| {
                second += later;
                (second, eur(from, key, to, amount))
            })
            .collect()
    })
}

/// No hour has settled more than could have by then.
fn within_the_ceiling(day: &Figures) -> Result<(), TestCaseError> {
    for (hour, settled) in &day.by_hour {
        let by_then = day.at_most.iter().rfind(|(h, _)| h <= hour);
        prop_assert!(by_then.is_some_and(|(_, most)| settled <= most), "{day:?}");
    }
    Ok(())
}

proptest! {
    /// Whatever the house was asked to do, on no day did it settle more by any
    /// hour than there was payments and money for.
    #[test]
    fn no_house_settles_more_than_could_have_settled(steps in steps()) {
        let desk = run(&steps);
        let book = desk.books.book();
        let days: BTreeSet<u32> = book.postings().map(|p| p.effective).collect();
        for day in days {
            for figures in figures(book, &desk.house, day).values() {
                prop_assert!(!figures.at_most.is_empty() || figures.settled == 0);
                within_the_ceiling(figures)?;
            }
        }
    }

    /// What could have settled on a day is never less for anything that
    /// happens after: a payment taken back, money taken out, the day closed,
    /// or the payment settled on another day.
    #[test]
    fn what_could_have_settled_never_shrinks(steps in steps(), cut in 0usize..60) {
        let (then, now) = (run(&steps[..cut.min(steps.len())]), run(&steps));
        let day = date_of(then.books.book().clock() / SECOND);
        let (then, now) = [then, now].map(|d| figures(d.books.book(), &d.house, day)).into();
        for (asset, then) in &then {
            let now = now.get(asset).map_or(&[][..], |f| &f.at_most);
            for (hour, most) in &then.at_most {
                let now = now.iter().find(|(h, _)| h == hour);
                prop_assert!(now.is_some_and(|(_, now)| most <= now), "{then:?} {now:?}");
            }
            prop_assert!(now.is_sorted());
            prop_assert!(now.is_sorted_by_key(|(_, most)| most));
        }
    }

    /// With the least money everything still settles, together at the end if
    /// need be. With the most nothing waits.
    #[test]
    fn a_day_goes_through_on_the_least_money_and_waits_for_none_on_the_most(
        payments in days(),
    ) {
        let assets = BTreeSet::from([EUR]);
        let levels = plan(&payments, &assets, &[0, 50, 100]).unwrap();
        for level in &levels {
            let Some(day) = level.figures.get(&EUR) else { continue };
            prop_assert_eq!(day.settled, payments.len());
            prop_assert_eq!(day.waiting, 0);
            prop_assert_eq!(day.at_most.last().map(|(_, most)| *most), Some(day.value));
            within_the_ceiling(day)?;
            let brought = level.brought.get(&EUR).copied().unwrap_or(0);
            prop_assert!(day.used <= brought);
            prop_assert!(day.money.least <= day.used && day.used <= day.money.most);
            if level.percent == 0 {
                prop_assert_eq!(brought, day.money.least);
            }
            if level.percent == 100 {
                prop_assert_eq!(brought, day.money.most);
                prop_assert_eq!(day.at_once, payments.len());
            }
        }
    }
}

#[test]
fn as_many_wait_as_can_settle_in_one_chain_and_no_more() {
    let mut desk = Desk::open(2);
    let room = desk.house.room();
    // One transfer for each, and two for either party in either asset.
    assert_eq!(room, 70_000 - 8);
    let pay = |desk: &mut Desk, from, key, to| {
        let order = eur(from, key, to, 5);
        desk.house.pay(&mut desk.books, &order).unwrap()
    };
    for key in 1..=room as u64 {
        assert_eq!(pay(&mut desk, 1, key, 2).unwrap().0, Waiting);
    }
    assert_eq!(pay(&mut desk, 2, 1, 1), Err(Refusal::Full(room)));
    assert_eq!(desk.bring(1, 1, 5 * room as u64).settled.len(), room);
    assert_eq!(desk.has(2), 5 * room as i128);
    desk.restarted();
}

#[test]
fn what_is_needed_leaves_out_nothing_that_waits_for_its_time() {
    let mut desk = Desk::open(2);
    let later = Order {
        from: minute(600),
        ..eur(1, 1, 2, 100)
    };
    assert_eq!(desk.pay(&later), (Waiting, vec![]));
    let needs = desk.house.needs(desk.books.book());
    assert_eq!((needs.bring, needs.held), (vec![], vec![name(1, 1)]));
}

#[test]
fn what_is_needed_may_be_more_than_one_payment_could_bring() {
    let mut desk = Desk::open(3);
    desk.pay(&eur(1, 1, 2, u64::MAX));
    desk.pay(&eur(1, 2, 3, u64::MAX));
    let needs = desk.house.needs(desk.books.book());
    let place = Place {
        party: 1,
        asset: EUR,
    };
    assert_eq!(needs.bring, [(place, 2 * u128::from(u64::MAX))]);
}

/// A payment that could settle while nobody told the house the time does so
/// before it is let go, and two that never meet do not settle together.
#[test]
fn time_goes_through_what_was_to_happen_on_the_way() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 100);
    let between = Order {
        from: minute(600),
        till: Some(at(660)),
        ..eur(1, 1, 2, 100)
    };
    desk.pay(&between);
    let done = desk.time(at(720)).unwrap();
    assert_eq!((done.settled, done.let_go), (vec![name(1, 1)], vec![]));
    assert_eq!(desk.standing(1, 1), Some(Settled));

    let mut desk = Desk::open(2);
    let first = Order {
        till: Some(at(600)),
        ..eur(1, 1, 2, 100)
    };
    let second = Order {
        from: minute(660),
        ..eur(2, 1, 1, 100)
    };
    desk.pay(&first);
    desk.pay(&second);
    let done = desk.time(at(720)).unwrap();
    assert_eq!((done.settled, done.let_go), (vec![], vec![name(1, 1)]));
}

/// A limit is of a day, so three days that pass unseen are three of them.
#[test]
fn days_that_pass_at_once_each_have_their_limit() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 100);
    let (house, books) = (&mut desk.house, &mut desk.books);
    house.limit(books, 1, EUR, None, Some(10)).unwrap().unwrap();
    for key in 1..=5 {
        desk.pay(&eur(1, key, 2, 10));
    }
    assert_eq!(desk.has(2), 10);
    desk.time(at(540 + 3 * 1440)).unwrap();
    assert_eq!(desk.has(2), 40);
}

/// The latest of many changes is found without going through all of them.
#[test]
fn a_priority_changed_any_number_of_times_is_the_last_one() {
    let mut desk = Desk::open(2);
    desk.pay(&eur(1, 1, 2, 100));
    for n in 0..70u8 {
        let to = n % 9;
        let done = desk.house.change(&mut desk.books, name(1, 1), to);
        done.unwrap().unwrap();
        let waiting: Vec<u8> = desk.house.all_waiting().map(|w| w.order.priority).collect();
        assert_eq!(waiting, [to]);
        assert_eq!(desk.standing(1, 1), Some(Waiting));
    }
    let done = desk.house.cancel(&mut desk.books, name(1, 1)).unwrap();
    assert!(done.is_ok());
    assert_eq!(desk.standing(1, 1), Some(Cancelled));
}

/// The same money there and back again in two instants is money used, and
/// in one it would not be.
#[test]
fn money_that_goes_and_comes_back_was_used() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 100);
    assert_eq!(desk.pay(&eur(1, 1, 2, 100)).0, Settled);
    assert_eq!(desk.pay(&eur(2, 1, 1, 100)).0, Settled);
    let day = &figures(desk.books.book(), &desk.house, DAY)[&EUR];
    assert_eq!((day.used, day.moved), (100, 200));
}

#[test]
fn what_makes_no_sense_is_refused_and_what_is_said_twice_is_done_once() {
    let mut desk = Desk::open(2);
    let trade = |amount| Order {
        against: Some(Sum { asset: USD, amount }),
        ..eur(1, 1, 2, 100)
    };
    assert_eq!(desk.give(&trade(0)), Err(Refusal::Nothing));
    let too_late = Order {
        from: 1 << 27,
        ..eur(1, 1, 2, 100)
    };
    assert_eq!(desk.give(&too_late), Err(Refusal::TooMuch));
    desk.pay(&eur(1, 1, 2, 100));
    let changed = desk.house.change(&mut desk.books, name(1, 1), 10).unwrap();
    assert_eq!(changed, Err(Refusal::Priority(10)));

    let at = |desk: &Desk| desk.books.book().clock();
    let before = at(&desk);
    let same = desk.house.change(&mut desk.books, name(1, 1), 5).unwrap();
    assert_eq!((same, at(&desk)), (Ok(Effects::default()), before));
    let back = desk.house.readmit(&mut desk.books, 1).unwrap();
    assert_eq!((back, at(&desk)), (Ok(Effects::default()), before));
    let gone = desk.house.suspend(&mut desk.books, 2).unwrap().unwrap();
    assert_eq!(gone.let_go, [name(1, 1)]);
    let after = at(&desk);
    let again = desk.house.suspend(&mut desk.books, 2).unwrap();
    assert_eq!((again, at(&desk)), (Ok(Effects::default()), after));
}

/// Urgent payments may use what is kept, so nobody is asked for it again.
#[test]
fn what_is_kept_is_only_asked_for_where_it_is_kept() {
    let mut desk = Desk::open(2);
    desk.bring(1, 1, 30);
    let kept = Sum {
        asset: EUR,
        amount: 20,
    };
    desk.house.keep(&mut desk.books, 1, kept).unwrap().unwrap();
    desk.pay(&Order {
        priority: 0,
        ..eur(1, 1, 2, 100)
    });
    let needs = |desk: &Desk| desk.house.needs(desk.books.book()).bring[0].1;
    assert_eq!(needs(&desk), 70);
    desk.pay(&eur(1, 2, 2, 1));
    assert_eq!(needs(&desk), 91);
}
