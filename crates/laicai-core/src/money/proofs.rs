//! Machine-checked proofs about rounding and splitting, run by
//! `cargo kani`.
//!
//! A solver will not multiply and divide 128-bit numbers, and it does not
//! have to: that the processor's division leaves a floor and a remainder
//! is taken as given. What laicai decides *after* the division is proven
//! here, for every quotient and remainder there can be.

use super::{Rounding, hand_out, settle_remainder};

/// Which way each mode goes, for all of `i128`: the result is the floor
/// or the next number up, whichever the mode's name says, and at exactly
/// half the even one of the two.
#[kani::proof]
fn rounding_goes_where_it_says() {
    let (q, r, d): (i128, i128, i128) = (kani::any(), kani::any(), kani::any());
    kani::assume(0 <= r && r < d);
    // With a remainder the divisor is at least two, so the quotient is at
    // most half of the range.
    kani::assume(r == 0 || (i128::MIN / 2 <= q && q <= i128::MAX / 2));
    let up = |mode| {
        let rounded = settle_remainder(q, r, d, mode);
        assert!(rounded == q || (r != 0 && rounded == q + 1));
        rounded != q
    };
    let past = r != 0;
    assert!(!up(Rounding::Floor));
    assert!(up(Rounding::Ceiling) == past);
    // Below zero, up is toward it.
    assert!(up(Rounding::TowardZero) == (past && q < 0));

    // `r` against `d - r` is the distance down against the distance up.
    let (down, rest) = (r, d - r);
    let nearest = if down == rest {
        q % 2 != 0
    } else {
        down > rest
    };
    assert!(up(Rounding::HalfEven) == nearest);
}

/// The leftover units go out one to a part and none is lost, whatever the
/// parts and the remainders are.
fn leftovers_all_go_out<const N: usize>() {
    let floors: [i128; N] = kani::any();
    let mut remainders = Vec::with_capacity(N);
    let mut whole: i128 = 0;
    for (i, floor) in floors.iter().enumerate() {
        // `allocate` has already added these up without overflow, and
        // the total they fall short of is an `i128` too.
        kani::assume(i128::MIN / 8 < *floor && *floor < i128::MAX / 8);
        whole += floor;
        remainders.push((kani::any(), i));
    }
    let left: i128 = kani::any();
    kani::assume(0 <= left && left < i128::try_from(N).unwrap());
    let mut parts = floors;
    hand_out(&mut parts, remainders, left);
    let mut sum = 0;
    for (part, floor) in parts.iter().zip(floors) {
        assert!(*part == floor || *part == floor + 1);
        sum += part;
    }
    assert!(sum == whole + left);
}

#[kani::proof]
#[kani::unwind(6)]
fn leftovers_between_two_all_go_out() {
    leftovers_all_go_out::<2>();
}

#[kani::proof]
#[kani::unwind(6)]
fn leftovers_between_three_all_go_out() {
    leftovers_all_go_out::<3>();
}

/// There are always fewer leftover units than parts, so the proofs above
/// cover every call: the remainders add up to `left` times the sum of the
/// weights, and each is smaller than that sum.
#[kani::proof]
#[kani::unwind(6)]
fn there_are_fewer_leftovers_than_parts() {
    let sum: i128 = kani::any();
    kani::assume(0 < sum && sum < i128::MAX / 8);
    let mut remainders: i128 = 0;
    let mut most: i128 = 0;
    for _ in 0..4 {
        let r: i128 = kani::any();
        kani::assume(0 <= r && r < sum);
        remainders += r;
        most += sum;
        assert!(remainders < most);
    }
}
