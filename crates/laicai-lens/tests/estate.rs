//! Slices, ownership structures and guidelines keep the lens's promise:
//! nothing is lost, and nothing is tidied away.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, IssuerId, Ppb};
use laicai_lens::estate::{Estate, EstateError};
use laicai_lens::mandate::{Breach, Rule, check, pre_trade};
use laicai_lens::slice::{self, Hedge};
use proptest::prelude::*;

const BANK: IssuerId = IssuerId(1);
const MILL: IssuerId = IssuerId(2);
const UTILITY: IssuerId = IssuerId(3);

/// Scaled exposure of whole units.
fn units(n: i128) -> i128 {
    n * 1_000_000_000
}

fn exposure(parts: &[(IssuerId, i128)]) -> BTreeMap<IssuerId, i128> {
    parts.iter().map(|(i, v)| (*i, units(*v))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Ccy {
    Eur,
    Usd,
}

#[test]
fn a_slice_adds_up_and_keeps_what_nobody_labelled() {
    let held = exposure(&[
        (BANK, 50),
        (MILL, 30),
        (UTILITY, 15),
        (IssuerId::UNMAPPED, 5),
    ]);
    let labels = BTreeMap::from([(BANK, Ccy::Usd), (MILL, Ccy::Eur)]);
    let s = slice::by(&held, &labels);
    assert_eq!(
        s.parts,
        BTreeMap::from([(Ccy::Eur, units(30)), (Ccy::Usd, units(50))])
    );
    assert_eq!(s.unclassified, units(20));
    assert_eq!(s.total(), units(100));
}

#[test]
fn a_hedge_moves_exposure_and_makes_none() {
    let held = exposure(&[(BANK, 50), (MILL, 30)]);
    let labels = BTreeMap::from([(BANK, Ccy::Usd), (MILL, Ccy::Eur)]);
    let sold_forty = Hedge {
        from: Ccy::Usd,
        to: Ccy::Eur,
        amount: units(40),
    };
    let s = slice::by(&held, &labels).hedged(&[sold_forty]);
    assert_eq!(
        s.parts,
        BTreeMap::from([(Ccy::Eur, units(70)), (Ccy::Usd, units(10))])
    );
    assert_eq!(s.total(), units(80));
    // Hedging more than is held shows as a short, not as zero.
    let s = s.hedged(&[sold_forty]);
    assert_eq!(s.parts[&Ccy::Usd], units(-30));
    // Hedging exactly what is held removes the bucket.
    let flat = slice::by(&held, &labels).hedged(&[Hedge {
        amount: units(50),
        ..sold_forty
    }]);
    assert_eq!(flat.parts, BTreeMap::from([(Ccy::Eur, units(80))]));
}

const FAMILY: CellId = CellId(1);
const HOLDING: CellId = CellId(2);
const FOUNDATION: CellId = CellId(3);
const PARTNERSHIP: CellId = CellId(4);

/// The family owns the holding company and the foundation outright; they
/// own 60% and 40% of a partnership.
fn family() -> Estate {
    Estate::build(BTreeMap::from([
        (FAMILY, vec![(HOLDING, Ppb::ONE), (FOUNDATION, Ppb::ONE)]),
        (HOLDING, vec![(PARTNERSHIP, Ppb::percent(60))]),
        (FOUNDATION, vec![(PARTNERSHIP, Ppb::percent(40))]),
    ]))
    .unwrap()
}

#[test]
fn ownership_is_followed_down_every_path() {
    let estate = family();
    assert_eq!(estate.effective(FAMILY, PARTNERSHIP), Ppb::ONE);
    assert_eq!(estate.effective(HOLDING, PARTNERSHIP), Ppb::percent(60));
    assert_eq!(estate.effective(PARTNERSHIP, FAMILY), Ppb::ZERO);
    assert_eq!(estate.effective(HOLDING, FOUNDATION), Ppb::ZERO);

    let own = BTreeMap::from([
        (HOLDING, exposure(&[(BANK, 100)])),
        (PARTNERSHIP, exposure(&[(BANK, 50), (MILL, 10)])),
        (CellId(9), exposure(&[(MILL, 7)])), // somebody else entirely
    ]);
    let all = estate.consolidated(&own);
    assert_eq!(all[&PARTNERSHIP], exposure(&[(BANK, 50), (MILL, 10)]));
    assert_eq!(all[&HOLDING], exposure(&[(BANK, 130), (MILL, 6)]));
    assert_eq!(all[&FOUNDATION], exposure(&[(BANK, 20), (MILL, 4)]));
    // The partnership is counted once at the top, not once per path.
    assert_eq!(all[&FAMILY], exposure(&[(BANK, 150), (MILL, 10)]));
    assert_eq!(all[&CellId(9)], exposure(&[(MILL, 7)]));
}

#[test]
fn impossible_structures_are_refused_by_name() {
    let build = |stakes: &[(CellId, CellId, Ppb)]| {
        let mut map: BTreeMap<CellId, Vec<(CellId, Ppb)>> = BTreeMap::new();
        for (owner, owned, stake) in stakes {
            map.entry(*owner).or_default().push((*owned, *stake));
        }
        Estate::build(map).map(|_| ())
    };
    let half = Ppb::percent(50);
    assert_eq!(
        build(&[(FAMILY, FAMILY, half)]),
        Err(EstateError::Circular(FAMILY))
    );
    assert!(matches!(
        build(&[
            (FAMILY, HOLDING, half),
            (HOLDING, FOUNDATION, half),
            (FOUNDATION, FAMILY, half)
        ]),
        Err(EstateError::Circular(_))
    ));
    assert_eq!(
        build(&[
            (FAMILY, PARTNERSHIP, Ppb::percent(70)),
            (HOLDING, PARTNERSHIP, Ppb::percent(31))
        ]),
        Err(EstateError::OwnedTwice(PARTNERSHIP))
    );
    assert_eq!(
        build(&[(FAMILY, HOLDING, Ppb(-1))]),
        Err(EstateError::BadStake {
            owner: FAMILY,
            owned: HOLDING
        })
    );
    assert_eq!(
        build(&[(FAMILY, HOLDING, Ppb(Ppb::ONE.0 + 1))]),
        Err(EstateError::BadStake {
            owner: FAMILY,
            owned: HOLDING
        })
    );
    // A diamond is not a cycle.
    assert_eq!(
        build(&[
            (FAMILY, HOLDING, half),
            (FAMILY, FOUNDATION, half),
            (HOLDING, PARTNERSHIP, half),
            (FOUNDATION, PARTNERSHIP, half)
        ]),
        Ok(())
    );
}

#[test]
fn a_very_deep_structure_does_not_overflow_the_stack() {
    let chain: BTreeMap<CellId, Vec<(CellId, Ppb)>> = (1..200_000u32)
        .map(|i| (CellId(i), vec![(CellId(i + 1), Ppb::ONE)]))
        .collect();
    let estate = Estate::build(chain).unwrap();
    assert_eq!(estate.entities().count(), 200_000);
    assert_eq!(estate.effective(CellId(1), CellId(200_000)), Ppb::ONE);
}

fn mandate() -> Vec<Rule> {
    vec![
        Rule::EachIssuerAtMost(Ppb::percent(40)),
        Rule::TogetherAtMost(BTreeSet::from([BANK, MILL]), Ppb::percent(70)),
        Rule::TogetherAtLeast(BTreeSet::from([UTILITY]), Ppb::percent(10)),
        Rule::Never(BTreeSet::from([IssuerId(13)])),
        Rule::UnplacedAtMost(Ppb::percent(5)),
    ]
}

#[test]
fn each_kind_of_rule_is_measured_against_the_whole() {
    let rules = mandate();
    assert_eq!(
        check(
            &rules,
            &exposure(&[
                (BANK, 40),
                (MILL, 30),
                (UTILITY, 25),
                (IssuerId::UNMAPPED, 5)
            ])
        ),
        []
    );
    assert_eq!(
        check(
            &rules,
            &exposure(&[
                (BANK, 45),
                (MILL, 30),
                (UTILITY, 5),
                (IssuerId(13), 10),
                (IssuerId::UNMAPPED, 10)
            ])
        ),
        [
            Breach {
                rule: 0,
                issuer: Some(BANK),
                measured: Ppb::percent(45),
                limit: Ppb::percent(40)
            },
            Breach {
                rule: 1,
                issuer: None,
                measured: Ppb::percent(75),
                limit: Ppb::percent(70)
            },
            Breach {
                rule: 2,
                issuer: None,
                measured: Ppb::percent(5),
                limit: Ppb::percent(10)
            },
            Breach {
                rule: 3,
                issuer: Some(IssuerId(13)),
                measured: Ppb::percent(10),
                limit: Ppb::ZERO
            },
            Breach {
                rule: 4,
                issuer: None,
                measured: Ppb::percent(10),
                limit: Ppb::percent(5)
            },
        ]
    );
    // What cannot be placed is a gap in the data, not a concentrated issuer.
    assert_eq!(
        check(
            &[Rule::EachIssuerAtMost(Ppb::percent(40))],
            &exposure(&[(IssuerId::UNMAPPED, 90), (BANK, 10)])
        ),
        []
    );
    // An empty portfolio breaks nothing, not even a minimum.
    assert_eq!(check(&rules, &BTreeMap::new()), []);
}

#[test]
fn a_trade_is_judged_by_what_it_changes() {
    let rules = mandate();
    // The bank has drifted to 50%; utilities are short of their minimum.
    let now = exposure(&[(BANK, 50), (MILL, 20), (UTILITY, 5), (IssuerId(4), 25)]);

    // Selling bank for utilities cures one breach and leaves one standing.
    let better = exposure(&[(BANK, 42), (MILL, 20), (UTILITY, 13), (IssuerId(4), 25)]);
    let v = pre_trade(&rules, &now, &better);
    assert!(v.clear());
    assert_eq!(v.standing.len(), 1);
    assert_eq!(
        v.cured,
        [Breach {
            rule: 2,
            issuer: None,
            measured: Ppb::percent(5),
            limit: Ppb::percent(10)
        }]
    );

    // Buying more bank deepens a breach the portfolio already had, and
    // takes bank and mill together over a limit they were exactly at.
    let worse = exposure(&[(BANK, 55), (MILL, 20), (UTILITY, 5), (IssuerId(4), 20)]);
    let v = pre_trade(&rules, &now, &worse);
    assert!(!v.clear());
    assert_eq!(v.worsened.iter().map(|b| b.rule).collect::<Vec<_>>(), [0]);
    assert_eq!(v.caused.iter().map(|b| b.rule).collect::<Vec<_>>(), [1]);

    // Buying an excluded name causes a breach that was not there.
    let excluded = exposure(&[
        (BANK, 50),
        (MILL, 20),
        (UTILITY, 5),
        (IssuerId(4), 24),
        (IssuerId(13), 1),
    ]);
    let v = pre_trade(&rules, &now, &excluded);
    assert_eq!(
        v.caused,
        [Breach {
            rule: 3,
            issuer: Some(IssuerId(13)),
            measured: Ppb::percent(1),
            limit: Ppb::ZERO
        }]
    );

    // Doing nothing is always allowed.
    assert!(pre_trade(&rules, &now, &now).clear());
}

fn arb_exposure() -> impl Strategy<Value = BTreeMap<IssuerId, i128>> {
    proptest::collection::btree_map(
        (0u32..12).prop_map(IssuerId),
        -1_000_000_000_000i128..1_000_000_000_000_000,
        0..12,
    )
}

proptest! {
    #[test]
    fn slicing_and_hedging_conserve_the_total(
        held in arb_exposure(),
        labels in proptest::collection::btree_map((0u32..12).prop_map(IssuerId), 0u8..4, 0..12),
        hedges in proptest::collection::vec((0u8..4, 0u8..4, -1_000_000_000i128..1_000_000_000), 0..6),
    ) {
        let total: i128 = held.values().sum();
        let sliced = slice::by(&held, &labels);
        prop_assert_eq!(sliced.total(), total);
        let hedges: Vec<_> = hedges.into_iter().map(|(from, to, amount)| Hedge { from, to, amount }).collect();
        let hedged = sliced.hedged(&hedges);
        prop_assert_eq!(hedged.total(), total);
        prop_assert!(hedged.parts.values().all(|v| *v != 0));
    }

    /// A wholly owned tree consolidates to exactly the sum of its parts.
    #[test]
    fn a_wholly_owned_structure_loses_nothing(
        own in proptest::collection::btree_map((1u32..20).prop_map(CellId), arb_exposure(), 1..20),
        parents in proptest::collection::vec(0u32..20, 19),
    ) {
        // Entity i (2..=19) is wholly owned by some entity below it in number.
        let mut stakes: BTreeMap<CellId, Vec<(CellId, Ppb)>> = BTreeMap::new();
        for i in 2u32..20 {
            let parent = 1 + parents[(i - 1) as usize] % (i - 1);
            stakes.entry(CellId(parent)).or_default().push((CellId(i), Ppb::ONE));
        }
        let estate = Estate::build(stakes).unwrap();
        let all = estate.consolidated(&own);
        let mut sum: BTreeMap<IssuerId, i128> = BTreeMap::new();
        for cell in own.values() {
            for (issuer, v) in cell {
                *sum.entry(*issuer).or_default() += v;
            }
        }
        sum.retain(|_, v| *v != 0);
        prop_assert_eq!(&all[&CellId(1)], &sum);
    }

    /// A trade is clear exactly when it adds no breach and deepens none,
    /// and every breach before or after is accounted for once.
    #[test]
    fn every_breach_is_accounted_for_once(before in arb_exposure(), after in arb_exposure()) {
        let rules = mandate();
        let v = pre_trade(&rules, &before, &after);
        prop_assert_eq!(v.caused.len() + v.worsened.len() + v.standing.len(), check(&rules, &after).len());
        prop_assert_eq!(v.cured.len() + v.worsened.len() + v.standing.len(), check(&rules, &before).len());
        prop_assert!(pre_trade(&rules, &before, &before).clear());
    }
}
