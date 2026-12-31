//! Proofs about the arithmetic of the book, run by `cargo kani`.
//!
//! Every change to a balance goes through [`move_value`], [`settle`] or
//! [`release`]. For any two [`sound`] accounts and any amount, all 128 bits,
//! each keeps both sound and changes both sides alike. A new account is
//! sound, so by induction no booking creates value and no guarded account
//! goes below zero. That the book picks the right two accounts is held by
//! `tests/exhaustive.rs` and the simulator.

use laicai_core::{AccountId, CellId};

use super::moving::{check_constraints, move_value, release, settle};
use crate::model::{Account, AccountFlags, Ledger};

const MOST: u128 = i128::MAX.unsigned_abs();

/// What booking a transfer of `amount` does, to accounts that are only used
/// further if it is accepted.
pub fn moves(dr: &mut Account, cr: &mut Account, amount: u128, pending: bool) -> bool {
    move_value(dr, cr, amount, pending).is_ok()
}

/// What ending a reservation of `held` does, posting `settled` of it.
pub fn resolves(dr: &mut Account, cr: &mut Account, held: u128, settled: u128) -> bool {
    settle(dr, cr, held, settled).is_ok()
}

/// What is true of every account the book holds: its constraint holds,
/// and no total is past what a balance can be computed from.
fn sound(a: &Account) -> bool {
    check_constraints(a).is_ok()
        && a.debits_pending <= MOST
        && a.debits_posted <= MOST
        && a.credits_pending <= MOST
        && a.credits_posted <= MOST
}

/// Any account at all.
fn any_account(id: u128) -> Account {
    let mut a = Account::new(AccountId(id), CellId(1), Ledger(978), 1);
    a.flags = AccountFlags {
        debits_must_not_exceed_credits: kani::any(),
        credits_must_not_exceed_debits: kani::any(),
    };
    a.debits_pending = kani::any();
    a.debits_posted = kani::any();
    a.credits_pending = kani::any();
    a.credits_posted = kani::any();
    a
}

/// Any account the book could hold.
fn any_sound_account(id: u128) -> Account {
    let a = any_account(id);
    kani::assume(sound(&a));
    a
}

/// `a` differs from `b` in its running totals and nothing else.
fn same_but_for_totals(a: &Account, b: &Account) -> bool {
    a.id == b.id && a.cell == b.cell && a.ledger == b.ledger && a.flags == b.flags
}

#[kani::proof]
fn a_new_account_is_sound() {
    let mut a = any_account(1);
    a.debits_pending = 0;
    a.debits_posted = 0;
    a.credits_pending = 0;
    a.credits_posted = 0;
    assert!(sound(&a));
    kani::cover!(a.flags.debits_must_not_exceed_credits);
}

#[kani::proof]
fn a_movement_creates_nothing_and_overdraws_nobody() {
    let (dr, cr) = (any_sound_account(1), any_sound_account(2));
    let (amount, pending): (u128, bool) = (kani::any(), kani::any());
    let (mut d, mut c) = (dr.clone(), cr.clone());
    let moved = move_value(&mut d, &mut c, amount, pending);
    if moved.is_ok() {
        assert!(sound(&d) && sound(&c));
        assert!(same_but_for_totals(&d, &dr) && same_but_for_totals(&c, &cr));
        // One side's debits grew by exactly what the other's credits did.
        let (posted, reserved) = if pending { (0, amount) } else { (amount, 0) };
        assert!(d.debits_posted - dr.debits_posted == posted);
        assert!(c.credits_posted - cr.credits_posted == posted);
        assert!(d.debits_pending - dr.debits_pending == reserved);
        assert!(c.credits_pending - cr.credits_pending == reserved);
        // And nothing else moved.
        assert!(d.credits_posted == dr.credits_posted && d.credits_pending == dr.credits_pending);
        assert!(c.debits_posted == cr.debits_posted && c.debits_pending == cr.debits_pending);
    }
    kani::cover!(moved.is_ok(), "some movement is accepted");
}

#[kani::proof]
fn settling_moves_what_was_settled_and_frees_the_rest() {
    let (dr, cr) = (any_sound_account(1), any_sound_account(2));
    let (held, settled): (u128, u128) = (kani::any(), kani::any());
    // The reservation is open, so both accounts still carry it.
    kani::assume(held <= dr.debits_pending && held <= cr.credits_pending);
    kani::assume(settled <= held);
    let (mut d, mut c) = (dr.clone(), cr.clone());
    let done = settle(&mut d, &mut c, held, settled);
    if done.is_ok() {
        assert!(sound(&d) && sound(&c));
        assert!(same_but_for_totals(&d, &dr) && same_but_for_totals(&c, &cr));
        assert!(d.debits_posted - dr.debits_posted == settled);
        assert!(c.credits_posted - cr.credits_posted == settled);
        assert!(dr.debits_pending - d.debits_pending == held);
        assert!(cr.credits_pending - c.credits_pending == held);
        assert!(d.credits_posted == dr.credits_posted && d.credits_pending == dr.credits_pending);
        assert!(c.debits_posted == cr.debits_posted && c.debits_pending == cr.debits_pending);
    }
    kani::cover!(
        done.is_ok() && settled < held,
        "a partial settlement is accepted"
    );
}

/// Letting go is always possible, and moves nothing. A reservation that
/// could be made can lapse or be voided, whatever happened to the two
/// accounts since.
#[kani::proof]
fn a_reservation_can_always_be_released() {
    let (dr, cr) = (any_sound_account(1), any_sound_account(2));
    let held: u128 = kani::any();
    kani::assume(held <= dr.debits_pending && held <= cr.credits_pending);

    let (mut d, mut c) = (dr.clone(), cr.clone());
    release(&mut d, &mut c, held);
    assert!(sound(&d) && sound(&c));
    assert!(same_but_for_totals(&d, &dr) && same_but_for_totals(&c, &cr));
    assert!(dr.debits_pending - d.debits_pending == held);
    assert!(cr.credits_pending - c.credits_pending == held);
    assert!(d.debits_posted == dr.debits_posted && c.debits_posted == cr.debits_posted);
    assert!(d.credits_posted == dr.credits_posted && c.credits_posted == cr.credits_posted);
    assert!(d.credits_pending == dr.credits_pending && c.debits_pending == cr.debits_pending);

    let (mut d, mut c) = (dr.clone(), cr.clone());
    assert!(settle(&mut d, &mut c, held, 0).is_ok());
    kani::cover!(0 < held && held < dr.debits_pending);
}
