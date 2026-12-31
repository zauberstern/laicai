//! Proofs about the gate's arithmetic, run by `cargo kani`, for any figures
//! an agent can write and any account a proposal is booked to.
//!
//! That the right accounts and figures are handed to these rules is for
//! `tests/gate.rs` and the simulator. So are the 128-bit divisions in a
//! sale's share of the cost and in the units a split leaves, beyond the small
//! numbers they are proved for here: a solver does not finish those.

use laicai_book::{Account, AccountFlags, Ledger, moves};
use laicai_core::{AccountId, CellId, Units};

use super::{Not, dividend, free, released, sale, taken, whole};

const MOST: u128 = i128::MAX.unsigned_abs();

/// Any account the gate books to: none of them has a limit on what comes in.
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
    for total in [a.debits_pending, a.debits_posted, a.credits_pending] {
        kani::assume(total <= MOST);
    }
    kani::assume(a.credits_posted <= MOST);
    let spent = a.debits_posted + a.debits_pending;
    kani::assume(!a.flags.debits_must_not_exceed_credits || spent <= a.credits_posted);
    a
}

#[kani::proof]
fn a_dividends_legs_are_its_gross() {
    let (gross, withheld): (i128, i128) = kani::any();
    let legs = dividend(gross, withheld);
    match legs {
        Ok((net, tax)) => {
            assert!(net >= 0 && tax >= 0 && tax == withheld);
            assert!(net.checked_add(tax) == Some(gross) && gross > 0);
        }
        Err(Not::Positive) => assert!(gross <= 0 || withheld < 0),
        Err(Not::Covered) => assert!(withheld > gross),
    }
    kani::cover!(matches!(legs, Ok((net, tax)) if net > 0 && tax > 0));
}

/// What the gate lets through, the book reserves: it is there, even after
/// everything already reserved. Only a total too large to count can stop it.
#[kani::proof]
fn what_the_gate_finds_free_the_book_reserves() {
    let (mut from, mut to) = (any_account(1), any_account(2));
    let there = free(&from);
    let Ok(amount) = taken(kani::any(), there) else {
        return;
    };
    assert!(0 < amount && amount <= there);
    let amount = amount.unsigned_abs();
    kani::assume(from.debits_pending + amount <= MOST && to.credits_pending + amount <= MOST);
    assert!(moves(&mut from, &mut to, amount, true));
    assert!(free(&from) == there - i128::try_from(amount).unwrap());
    kani::cover!(
        from.debits_pending > amount,
        "something was reserved before"
    );
}

#[kani::proof]
fn what_is_not_there_is_not_taken() {
    let (amount, there): (i128, i128) = kani::any();
    let took = taken(amount, there);
    assert!(took.is_ok() == (0 < amount && amount <= there));
    kani::cover!(took.is_ok());
    kani::cover!(took.is_err());
}

/// Cash gets what the sale fetched, the cost gives what was released, and
/// gains the difference.
#[kani::proof]
fn a_sale_accounts_for_every_cent() {
    let (cost, net): (i128, i128) = kani::any();
    kani::assume(cost >= 0 && net > 0);
    let legs = sale(cost, net);
    assert!(legs.cost_back >= 0 && legs.gain >= 0 && legs.loss >= 0);
    assert!(legs.cost_back + legs.gain == net);
    assert!(legs.cost_back + legs.loss == cost);
    assert!(legs.gain - legs.loss == net - cost);
    kani::cover!(legs.gain > 0 && legs.cost_back > 0);
    kani::cover!(legs.loss > 0);
}

#[kani::proof]
fn the_last_unit_takes_the_last_cent() {
    let (cost, sold, held): (i128, i128, i128) = kani::any();
    kani::assume(sold >= held);
    assert!(released(cost, sold, held) == Some(cost));
    kani::cover!(sold > held);
}

/// For costs and holdings of up to seven bits: never more than there is, and
/// within half a cent of the exact share.
#[kani::proof]
fn a_part_takes_its_share_of_a_small_cost() {
    let small = || i128::from(kani::any::<u8>() >> 1);
    let (cost, sold, held) = (small(), small(), small());
    kani::assume(0 < sold && sold < held);
    let share = released(cost, sold, held).unwrap();
    assert!(0 <= share && share <= cost);
    let off = (share * held - cost * sold).abs();
    assert!(2 * off <= held);
    kani::cover!(2 * off == held, "exactly half");
}

/// For up to 4,294 units, in millionths.
#[kani::proof]
fn a_split_leaves_whole_units_and_less_than_one_more() {
    let units: i128 = i128::from(kani::any::<u32>());
    let (kept, fraction) = whole(units);
    assert!(kept + fraction == units);
    assert!(0 <= fraction && fraction < Units::ONE.0);
    assert!(kept % Units::ONE.0 == 0);
    kani::cover!(kept > 0 && fraction > 0);
}
