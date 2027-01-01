//! Edges of the tree's proofs and of the reading of figures.

use laicai_core::{Currency, Digest, Domain};
use laicai_seal::claims::{self, Decimal, Fact, Kind};
use laicai_seal::tree::{
    self, ProofError, Tree, verify_consistency, verify_inclusion, verify_inclusions,
};

fn leaves(n: u64) -> Tree {
    let mut t = Tree::new();
    for i in 0..n {
        t.push(Domain::SealLeaf.hash(&i.to_le_bytes()));
    }
    t
}

#[test]
fn an_inclusion_path_holds_for_its_leaf_and_length_only() {
    let t = leaves(17);
    for size in 1..=17 {
        let root = t.root_at(size).unwrap();
        for i in 0..size {
            let leaf = t.leaf(i).unwrap();
            let mut path = t.inclusion(i, size).unwrap();
            assert_eq!(verify_inclusion(&leaf, i, size, &path, &root), Ok(()));
            path.push(leaf);
            assert_eq!(
                verify_inclusion(&leaf, i, size, &path, &root),
                Err(ProofError::WrongLength)
            );
            path.pop();
            if path.pop().is_some() {
                assert_eq!(
                    verify_inclusion(&leaf, i, size, &path, &root),
                    Err(ProofError::WrongLength)
                );
            }
        }
    }
    let leaf = t.leaf(0).unwrap();
    assert_eq!(
        verify_inclusion(&leaf, 1, 1, &[], &leaf),
        Err(ProofError::OutOfRange)
    );
    assert_eq!(t.inclusion(3, 3), Err(ProofError::OutOfRange));
    assert_eq!(t.inclusion(0, 18), Err(ProofError::OutOfRange));
    assert_eq!(t.root_at(18), None);
    assert_eq!(t.leaf(17), None);
}

#[test]
fn a_consistency_proof_holds_for_both_roots_and_its_length_only() {
    let t = leaves(17);
    let other = Domain::SealLeaf.hash(b"other");
    for new in 1..=17 {
        for old in 1..new {
            let (a, b) = (t.root_at(old).unwrap(), t.root_at(new).unwrap());
            let mut proof = t.consistency(old, new).unwrap();
            let check =
                |a: &Digest, b: &Digest, p: &[Digest]| verify_consistency(old, a, new, b, p);
            assert_eq!(check(&a, &b, &proof), Ok(()), "{old} {new}");
            assert_eq!(check(&other, &b, &proof), Err(ProofError::RootMismatch));
            assert_eq!(check(&a, &other, &proof), Err(ProofError::RootMismatch));
            proof.push(other);
            assert_eq!(check(&a, &b, &proof), Err(ProofError::WrongLength));
            proof.truncate(proof.len() - 2);
            assert_eq!(check(&a, &b, &proof), Err(ProofError::WrongLength));
        }
    }
}

#[test]
fn equal_and_empty_sizes_need_no_proof_and_the_right_root() {
    let t = leaves(5);
    let (three, five) = (t.root_at(3).unwrap(), t.root());
    assert_eq!(t.consistency(5, 5), Ok(vec![]));
    assert_eq!(t.consistency(0, 5), Ok(vec![]));
    assert_eq!(t.consistency(4, 3), Err(ProofError::OutOfRange));
    assert_eq!(t.consistency(3, 6), Err(ProofError::OutOfRange));
    assert_eq!(verify_consistency(5, &five, 5, &five, &[]), Ok(()));
    assert_eq!(verify_consistency(0, &tree::empty(), 5, &five, &[]), Ok(()));
    assert_eq!(
        verify_consistency(0, &five, 5, &five, &[]),
        Err(ProofError::RootMismatch)
    );
    assert_eq!(
        verify_consistency(5, &three, 5, &five, &[]),
        Err(ProofError::RootMismatch)
    );
    assert_eq!(
        verify_consistency(5, &five, 5, &five, &[three]),
        Err(ProofError::WrongLength)
    );
    assert_eq!(
        verify_consistency(5, &five, 3, &three, &[]),
        Err(ProofError::OutOfRange)
    );
    assert!(Tree::new().is_empty() && !t.is_empty());
}

/// The quantities found in `text`, as written.
fn found(text: &str) -> Vec<&str> {
    claims::check(text, &[])
        .into_iter()
        .map(|f| &text[f.span])
        .collect()
}

#[test]
fn a_unit_or_currency_is_a_whole_word_in_its_place() {
    assert_eq!(found("5 km"), ["5"]);
    assert_eq!(found("5 m and 5m"), ["5", "5m"]);
    assert_eq!(found("7 bpx"), ["7"]);
    assert_eq!(found("5 Eurozone"), ["5"]);
    assert_eq!(found("5 EURO5"), ["5"]);
    assert_eq!(found("XEUR 5"), ["5"]);
    assert_eq!(found("EUR 5"), ["EUR 5"]);
    assert_eq!(found("$ 5, £7"), ["$ 5", "£7"]);
    assert_eq!(found("francs 5"), ["5"]);
    assert_eq!(found("5 TEUR"), ["5 TEUR"]);
    let thousands = Fact {
        value: Decimal::new(5000, 0),
        kind: Kind::Money(Currency::EUR),
    };
    assert!(claims::states("5 TEUR", thousands));
}

#[test]
fn digits_that_are_part_of_a_name_or_badly_grouped_are_left_alone() {
    assert_eq!(found("the 3rd, a 5-year note, _7 A1"), Vec::<&str>::new());
    assert_eq!(
        found("1,2,3 and 1234,567.8 and 1.23.456"),
        Vec::<&str>::new()
    );
    assert_eq!(found("1'234'567"), ["1'234'567"]);
}

#[test]
fn decimals_divide_print_and_shift_exactly_or_not_at_all() {
    let d = Decimal::new;
    assert_eq!(d(1, 0).ratio(d(8, 0), 2), Some(d(12, 2)));
    assert_eq!(d(1, 0).ratio(d(0, 0), 2), None);
    assert_eq!(d(1, 0).ratio(d(-1, 0), 2), None);
    assert_eq!(d(15, 1).checked_add(d(5, 2)), Some(d(155, 2)));
    assert_eq!(d(15, 1).checked_sub(d(5, 2)), Some(d(145, 2)));
    assert_eq!(d(421, 4).shifted(2), Some(d(421, 2)));
    assert_eq!(d(421, 1).shifted(2), None);
    assert_eq!(d(-5, 3).to_string(), "-0.005");
    assert_eq!(d(1234, 2).to_string(), "12.34");
    assert_eq!(d(-7, 0).to_string(), "-7");
}

#[test]
fn a_date_has_its_own_separator_and_no_other() {
    assert_eq!(claims::dates("2025-06-30, 30.06.2025").len(), 2);
    for text in [
        "2025/06/30",
        "2025.06.30",
        "30-06-2025",
        "2025-06.30",
        "30.06 2025",
    ] {
        assert_eq!(claims::dates(text), [], "{text}");
    }
}

#[test]
fn one_proof_holds_for_any_leaves_of_a_tree_and_for_those_only() {
    let t = leaves(9);
    for size in 1..=9 {
        let root = t.root_at(size).unwrap();
        for chosen in 1u32..1 << size {
            let places: Vec<u64> = (0..size).filter(|i| chosen >> i & 1 == 1).collect();
            let mut proof = t.inclusions(&places, size).unwrap();
            let mut told: Vec<_> = places.iter().map(|i| (*i, t.leaf(*i).unwrap())).collect();
            assert_eq!(verify_inclusions(&told, size, &proof, &root), Ok(()));

            proof.push(root);
            let long = verify_inclusions(&told, size, &proof, &root);
            assert_eq!(long, Err(ProofError::WrongLength));
            proof.pop();
            if proof.pop().is_some() {
                let short = verify_inclusions(&told, size, &proof, &root);
                assert_eq!(short, Err(ProofError::WrongLength));
                proof = t.inclusions(&places, size).unwrap();
            }
            told[0].1 = root;
            if size > 1 {
                let other = verify_inclusions(&told, size, &proof, &root);
                assert_eq!(other, Err(ProofError::RootMismatch));
            }
        }
    }
    let leaf = |at| (at, t.leaf(at).unwrap());
    let root = t.root_at(9).unwrap();
    for wrong in [vec![], vec![leaf(3), leaf(3)], vec![leaf(4), leaf(3)]] {
        let refused = verify_inclusions(&wrong, 9, &[root], &root);
        assert_eq!(refused, Err(ProofError::OutOfRange));
    }
    let beyond = verify_inclusions(&[leaf(8)], 8, &[], &root);
    assert_eq!(beyond, Err(ProofError::OutOfRange));
    assert_eq!(t.inclusions(&[], 9), Err(ProofError::OutOfRange));
    assert_eq!(t.inclusions(&[9], 9), Err(ProofError::OutOfRange));
}
