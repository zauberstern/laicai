//! Proof that the ledger takes whatever the market calls certain, run by
//! `cargo kani`.
//!
//! Two facts hold between any two orders, for every account of the market,
//! where `waiting` is all that waits in escrow on that side:
//!
//! - [`countable`]: each of its totals, `waiting` and what [`Countable`] has
//!   left can be counted together;
//! - [`covered`]: what [`Free`] says is free is free in the ledger.
//!
//! They hold when the books leave, and each proof below takes them through one
//! step of an order's chain, with the ledger's own functions ([`moves`],
//! [`resolves`]) and any accounts and amounts in all 128 bits. Every step is
//! accepted. So by induction every chain is, however long, and however many
//! orders came before.
//!
//! An order that takes the last of what can be counted is judged by the books,
//! and from then on only giving up is certain. That needs neither fact: the
//! book's `a_reservation_can_always_be_released` says so.
//!
//! In between, on the side the arriving order is paid from, escrow has
//! `gathered` what the orders it met gave up, and has not yet paid it out.
//!
//! What the steps are is `Venue::paid`, `Venue::chain` and `Venue::cancel`,
//! read by a person. So is that the parts of an order cost no more than the
//! whole: `price` times each part, at that price or a better one.

use laicai_book::{Account, AccountFlags, Ledger, moves, resolves};
use laicai_core::{AccountId, CellId};

use super::{Countable, Free};
use crate::tandem::highest_total;
use crate::venue::room_between;

const MOST: u128 = i128::MAX.unsigned_abs();

/// Any account that a market pays, a trader's or escrow.
fn any_account(id: u128) -> Account {
    let mut a = Account::new(AccountId(id), CellId(1), Ledger(978), 1);
    a.flags = AccountFlags {
        debits_must_not_exceed_credits: kani::any(),
        credits_must_not_exceed_debits: false,
    };
    a.debits_pending = kani::any();
    a.debits_posted = kani::any();
    a.credits_pending = kani::any();
    a.credits_posted = kani::any();
    kani::assume(covered(&a, 0) && countable(&a, Some(0)));
    a
}

/// Each total of `a` and `more` can be counted together.
fn countable(a: &Account, more: Option<u128>) -> bool {
    more.and_then(|more| MOST.checked_sub(more))
        .is_some_and(|most| {
            a.debits_pending <= most
                && a.debits_posted <= most
                && a.credits_pending <= most
                && a.credits_posted <= most
        })
}

/// `a + b + c + d`, if there is such a number.
fn sum(a: u128, b: u128, c: u128, d: u128) -> Option<u128> {
    a.checked_add(b)?.checked_add(c)?.checked_add(d)
}

/// `total` can still have `amount` added, on top of all that waits.
fn can_grow(total: u128, amount: u128, escrow: &Account, left: u128) -> bool {
    sum(total, amount, escrow.credits_pending, left).is_some_and(|sum| sum <= MOST)
}

/// `amount` can be taken out of `a`, whose constraint holds.
fn covered(a: &Account, amount: u128) -> bool {
    let spent = a.debits_posted.checked_add(a.debits_pending);
    !a.flags.debits_must_not_exceed_credits
        || spent
            .and_then(|spent| spent.checked_add(amount))
            .is_some_and(|spent| spent <= a.credits_posted)
}

#[kani::proof]
fn the_books_leave_with_both_facts_true() {
    let (own, escrow) = (any_account(1), any_account(2));
    let most: u128 = kani::any();
    kani::assume(highest_total(&own) <= most && highest_total(&escrow) <= most);
    let left = Countable::beyond(most);
    if left.0 > 0 {
        assert!(countable(&own, sum(escrow.credits_pending, left.0, 0, 0)));
        assert!(countable(
            &escrow,
            sum(escrow.credits_pending, left.0, 0, 0)
        ));
    }
    assert!(covered(&own, room_between(&own, &escrow)));
    kani::cover!(left.0 > 0, "something can be counted");
}

/// What [`Books::covers`](crate::Books::covers) leaves behind when it says
/// yes: the order's own amount is set aside, and twice that can be counted on
/// top of what later orders may use.
#[kani::proof]
fn a_certain_order_is_set_aside() {
    let (own, any, other) = (any_account(1), any_account(2), any_account(3));
    let [waiting, waiting_other]: [u128; 2] = kani::any();
    let (mut left, mut free) = (Countable(kani::any()), Free(kani::any()));
    kani::assume(covered(&own, free.0));
    kani::assume(countable(&any, sum(waiting, left.0, 0, 0)));
    kani::assume(countable(&other, sum(waiting_other, left.0, 0, 0)));
    let [cash, units]: [u128; 2] = kani::any();
    let wanted = if kani::any() { cash } else { units };
    let counted = left.count(cash, units);
    let certain = counted && free.spend(wanted);
    if certain {
        assert!(covered(&own, wanted) && covered(&own, free.0 + wanted));
    }
    // Also if it is not certain, for then the books may still take it.
    if counted {
        assert!(countable(&any, sum(waiting, left.0, wanted, wanted)));
    } else {
        // Nor is any order after it, for each moves something.
        let later: u128 = kani::any();
        assert!(later == 0 || !left.count(later, 0));
        assert!(left.0 == 0);
    }
    // An order that is not certain leaves the facts as they were.
    assert!(countable(&other, sum(waiting_other, left.0, 0, 0)));
    assert!(covered(&own, free.0));
    kani::cover!(certain && wanted > 0, "some order is certain");
    kani::cover!(
        counted && !certain && wanted > 0,
        "some order is the books' to judge"
    );
}

/// The books were asked, and take the order or refuse it.
#[kani::proof]
fn asking_the_books_starts_the_count_again() {
    let (mut own, mut escrow) = (any_account(1), any_account(2));
    let [wanted, left]: [u128; 2] = kani::any();
    let more = sum(escrow.credits_pending, left, wanted, wanted);
    kani::assume(countable(&own, more) && countable(&escrow, more));
    let free = Free(room_between(&own, &escrow)).after(wanted);
    assert!(covered(&own, free.0));
    let before = own.clone();
    if moves(&mut own, &mut escrow, wanted, true) {
        assert!(covered(&own, free.0));
        let more = sum(escrow.credits_pending, left, 0, 0);
        assert!(countable(&own, more) && countable(&escrow, more));
    } else {
        assert!(covered(&before, free.0));
    }
    kani::cover!(free.0 > 0 && wanted > 0);
}

/// One waiting order is met. `aside` is what the arriving order may still
/// spend, `gathered` what escrow holds for it.
#[kani::proof]
fn a_fill_is_taken() {
    let (mut taker, mut paid) = (any_account(1), any_account(2));
    let (mut maker, mut escrow) = (any_account(3), any_account(4));
    let [left, waiting, aside, gathered]: [u128; 4] = kani::any();
    let [taker_free, maker_free]: [u128; 2] = kani::any();
    kani::assume(taker_free.checked_add(aside).is_some());
    kani::assume(covered(&taker, taker_free + aside));
    kani::assume(covered(&maker, maker_free) && covered(&escrow, gathered));
    kani::assume(countable(&taker, sum(waiting, left, aside, aside)));
    kani::assume(countable(&paid, sum(waiting, left, aside, aside)));
    kani::assume(countable(&maker, sum(escrow.credits_pending, left, 0, 0)));
    kani::assume(countable(&escrow, sum(escrow.credits_pending, left, 0, 0)));
    kani::assume(can_grow(escrow.debits_posted, gathered, &escrow, left));
    let [owed, traded, again]: [u128; 3] = kani::any();
    kani::assume(owed <= aside);
    let held = traded.checked_add(again);
    kani::assume(held.is_some());
    let held = held.unwrap();
    // The reservation is open, so both accounts still carry it.
    kani::assume(held <= maker.debits_pending && held <= escrow.credits_pending);
    let before = escrow.credits_pending;

    assert!(moves(&mut taker, &mut paid, owed, false));
    assert!(resolves(&mut maker, &mut escrow, held, traded));
    if again > 0 {
        assert!(moves(&mut maker, &mut escrow, again, true));
    }

    let (aside, gathered) = (aside - owed, gathered + traded);
    assert!(covered(&taker, taker_free + aside) && covered(&paid, 0));
    assert!(covered(&maker, maker_free) && covered(&escrow, gathered));
    assert!(countable(&taker, sum(waiting, left, aside, aside)));
    assert!(countable(&paid, sum(waiting, left, aside, aside)));
    assert!(countable(&maker, sum(escrow.credits_pending, left, 0, 0)));
    assert!(countable(&escrow, sum(escrow.credits_pending, left, 0, 0)));
    assert!(can_grow(escrow.debits_posted, gathered, &escrow, left));
    // So nothing has changed for whoever had no part in it, nor for the
    // account that is to get what was gathered.
    assert!(escrow.credits_pending <= before);
    assert!(escrow.credits_pending + traded <= before);
    kani::cover!(owed > 0 && traded > 0 && again > 0, "a fill in part");
}

/// Escrow hands on what it gathered, all of it or a part.
#[kani::proof]
fn what_was_gathered_is_paid_out() {
    let (mut escrow, mut to) = (any_account(1), any_account(2));
    let [left, gathered, part, free]: [u128; 4] = kani::any();
    kani::assume(part <= gathered);
    kani::assume(covered(&escrow, gathered) && covered(&to, free));
    let more = sum(escrow.credits_pending, left, 0, 0);
    kani::assume(countable(&escrow, more) && countable(&to, more));
    kani::assume(can_grow(escrow.debits_posted, gathered, &escrow, left));
    kani::assume(can_grow(to.credits_posted, gathered, &escrow, left));
    assert!(moves(&mut escrow, &mut to, part, false));
    let gathered = gathered - part;
    assert!(covered(&escrow, gathered) && covered(&to, free));
    assert!(sum(escrow.credits_pending, left, 0, 0) == more);
    assert!(countable(&escrow, more) && countable(&to, more));
    assert!(can_grow(escrow.debits_posted, gathered, &escrow, left));
    assert!(can_grow(to.credits_posted, gathered, &escrow, left));
    kani::cover!(part > 0 && gathered > 0, "a part of it");
}

/// What is left of an order waits, and both facts hold again.
#[kani::proof]
fn the_rest_waits() {
    let (mut own, mut escrow, any) = (any_account(1), any_account(2), any_account(3));
    let [left, aside, rest, free]: [u128; 4] = kani::any();
    kani::assume(rest <= aside && free.checked_add(aside).is_some());
    kani::assume(covered(&own, free + aside));
    kani::assume(countable(
        &own,
        sum(escrow.credits_pending, left, aside, aside),
    ));
    kani::assume(countable(
        &escrow,
        sum(escrow.credits_pending, left, aside, aside),
    ));
    kani::assume(countable(
        &any,
        sum(escrow.credits_pending, left, aside, aside),
    ));
    assert!(moves(&mut own, &mut escrow, rest, true));
    assert!(covered(&own, free) && covered(&escrow, 0));
    assert!(countable(&own, sum(escrow.credits_pending, left, 0, 0)));
    assert!(countable(&escrow, sum(escrow.credits_pending, left, 0, 0)));
    assert!(countable(&any, sum(escrow.credits_pending, left, 0, 0)));
    kani::cover!(0 < rest && rest < aside, "less than was set aside");
}

/// The other way to book an order: hold it whole, then settle that for the
/// `gives` it traded. What is left can still be made to wait.
#[kani::proof]
fn an_order_held_whole_is_settled() {
    let (mut own, mut escrow, any) = (any_account(1), any_account(2), any_account(3));
    let [left, wanted, gives, free]: [u128; 4] = kani::any();
    kani::assume(gives <= wanted && free.checked_add(wanted).is_some());
    kani::assume(covered(&own, free + wanted));
    let more = sum(escrow.credits_pending, left, wanted, wanted);
    kani::assume(countable(&own, more));
    kani::assume(countable(&escrow, more));
    kani::assume(countable(&any, more));
    assert!(moves(&mut own, &mut escrow, wanted, true));
    assert!(resolves(&mut own, &mut escrow, wanted, gives));
    let rest = wanted - gives;
    assert!(covered(&own, free + rest) && covered(&escrow, gives));
    // `gives` is still to be paid out, and `rest` may wait.
    let more = sum(escrow.credits_pending, left, gives + rest, rest);
    assert!(countable(&own, more));
    assert!(countable(&escrow, more));
    assert!(countable(&any, more));
    kani::cover!(gives > 0 && rest > 0, "it trades in part");
}

#[kani::proof]
fn giving_up_is_taken_and_frees_what_was_held() {
    let (mut own, mut escrow, any) = (any_account(1), any_account(2), any_account(3));
    let [left, held]: [u128; 2] = kani::any();
    let mut free = Free(kani::any());
    kani::assume(covered(&own, free.0));
    kani::assume(countable(&own, sum(escrow.credits_pending, left, 0, 0)));
    kani::assume(countable(&escrow, sum(escrow.credits_pending, left, 0, 0)));
    kani::assume(countable(&any, sum(escrow.credits_pending, left, 0, 0)));
    kani::assume(held <= own.debits_pending && held <= escrow.credits_pending);
    assert!(resolves(&mut own, &mut escrow, held, 0));
    free.give_back(held);
    assert!(covered(&own, free.0) && covered(&escrow, 0));
    assert!(countable(&own, sum(escrow.credits_pending, left, 0, 0)));
    assert!(countable(&escrow, sum(escrow.credits_pending, left, 0, 0)));
    assert!(countable(&any, sum(escrow.credits_pending, left, 0, 0)));
    kani::cover!(held > 0);
}
