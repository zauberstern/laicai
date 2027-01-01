//! A total everybody can check their own part of.

use laicai_core::{Digest, Domain};
use laicai_seal::Notary;
use laicai_seal::total::{NoTotal, Node, Of, Part, Unproven};
use proptest::prelude::*;

const OF: Of = Of {
    cell: 7,
    asset: 978,
    second: 1_798_000_000,
    count: 12,
};
const SECRET: [u8; 32] = [9; 32];

fn notary() -> Notary {
    Notary::from_seed(&[3; 32])
}

fn parts(amounts: &[u128]) -> Vec<Part> {
    let part = |(party, amount): (u32, &u128)| Part {
        party,
        amount: *amount,
    };
    (1..).zip(amounts).map(part).collect()
}

#[test]
fn everybody_in_a_total_can_check_that_they_are() {
    for n in 1..40 {
        let amounts: Vec<u128> = (0..n).map(|i| i * i).collect();
        let (total, proofs) = notary().total(&SECRET, OF, &parts(&amounts)).unwrap();
        assert_eq!(total.sum, amounts.iter().sum::<u128>());
        assert_eq!(proofs.len(), amounts.len());
        for (part, proof) in parts(&amounts).iter().zip(&proofs) {
            assert_eq!(proof.part, *part);
            assert_eq!(total.verify(&notary().public(), proof), Ok(()));
        }
    }
}

/// The hole in the tree as it was first proposed: two parties are each shown
/// the larger of the two amounts, and the smaller is counted nowhere.
#[test]
fn a_node_does_not_let_two_parties_share_one_amount() {
    let (total, proofs) = notary().total(&SECRET, OF, &parts(&[50, 80])).unwrap();
    for proof in &proofs {
        let mut shared = proof.clone();
        for sum in [0, 80 - 50, 50, 80] {
            shared.beside[0].sum = sum;
            let believed = total.verify(&notary().public(), &shared).is_ok();
            assert_eq!(believed, shared == *proof);
        }
    }
    // Spelled out: what is hashed is both sums and not only the two added.
    let node = |a: u128, b: u128| {
        let hash = Digest::ZERO.0;
        Domain::TotalNode.hash_parts(&[&a.to_le_bytes(), &hash, &b.to_le_bytes(), &hash])
    };
    assert_ne!(node(50, 80), node(80, 50));
}

#[test]
fn a_total_that_cannot_be_is_not_signed() {
    let refused = |parts: &[Part]| notary().total(&SECRET, OF, parts).unwrap_err();
    assert_eq!(refused(&[]), NoTotal::Nobody);
    assert_eq!(refused(&parts(&[u128::MAX, 1])), NoTotal::TooMuch);
    let one = Part {
        party: 4,
        amount: 1,
    };
    assert_eq!(refused(&[one, one]), NoTotal::Twice(4));
}

#[test]
fn another_notary_or_another_hour_is_not_believed() {
    let (total, proofs) = notary().total(&SECRET, OF, &parts(&[1, 2, 3])).unwrap();
    let other = Notary::from_seed(&[4; 32]).public();
    assert_eq!(total.verify(&other, &proofs[0]), Err(Unproven::Signature));
    let mut later = total;
    later.of.second += 1;
    let key = notary().public();
    assert_eq!(later.verify(&key, &proofs[0]), Err(Unproven::Signature));
}

proptest! {
    /// Whatever is changed in a proof, it is not believed any more.
    #[test]
    fn a_proof_with_anything_changed_is_not_believed(
        amounts in prop::collection::vec(0u128..1_000, 1..20),
        who in any::<prop::sample::Index>(),
        change in 0u8..7,
        by in 1u8..=255,
    ) {
        let (total, proofs) = notary().total(&SECRET, OF, &parts(&amounts)).unwrap();
        let mut proof = who.get(&proofs).clone();
        let first = proof.beside.first_mut();
        match (change, first) {
            (0, _) => proof.part.amount += u128::from(by),
            (1, _) => proof.part.party += u32::from(by),
            (2, _) => proof.salt[0] ^= by,
            (3, Some(node)) => node.sum += u128::from(by),
            (4, Some(node)) => node.hash.0[usize::from(by) % 32] ^= by,
            (5, Some(_)) => { proof.beside.pop(); }
            _ => proof.beside.push(Node { sum: 0, hash: Digest::ZERO }),
        }
        prop_assert_eq!(total.verify(&notary().public(), &proof), Err(Unproven::Path));
        // Nor at any place but its own, unless that is the same way up.
        let mut moved = who.get(&proofs).clone();
        moved.place = moved.place.wrapping_add(by.into());
        prop_assert!(total.verify(&notary().public(), &moved).is_err());
    }
}
