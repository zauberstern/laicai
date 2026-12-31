//! Runs that somebody wrote down: a tape decides them, and nothing else.

use laicai_sim::{run, run_tape};

/// `len` choices that no one made.
fn blind(seed: u8, len: usize) -> Vec<u8> {
    let mut state = u32::from(seed) + 1;
    let mut byte = || {
        state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        state.to_be_bytes()[0]
    };
    let choices = (0..len).map(|_| byte()).collect::<Vec<_>>();
    [vec![seed], choices].concat()
}

#[test]
fn a_tape_replays_exactly() {
    for seed in 0..4 {
        let tape = blind(seed, 600);
        assert_eq!(run_tape(&tape), run_tape(&tape));
    }
}

#[test]
fn a_tape_of_nothing_is_a_run_of_nothing() {
    for tape in [&[][..], &[0], &[1]] {
        let out = run_tape(tape);
        assert_eq!((out.calls, out.settled, out.violations), (0, 0, vec![]));
    }
}

#[test]
fn a_changed_choice_changes_the_run() {
    let one = blind(1, 600);
    let ran = run_tape(&one);
    assert_eq!(ran.violations, vec![]);
    assert!(ran.calls > 100 && ran.reserved > 10, "{ran:?}");
    assert!(ran.faults > 0 && ran != run(1, 400), "{ran:?}");
    let mut other = one.clone();
    other[1] ^= 0x80;
    assert_ne!(ran, run_tape(&other));
}
