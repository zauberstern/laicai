//! Who is cut, held against every other way of cutting.

use laicai_lens::cuts::{Fault, Held, Move, Rule, Unfit, check, cut, least_unpaid, unpaid};
use proptest::prelude::*;

const GO: Move = Move { lost: 3, parts: 2 };

fn held(of: &[(u64, u64)]) -> Vec<Held> {
    let one = |(units, worth): &(u64, u64)| Held {
        units: *units,
        worth: *worth,
    };
    of.iter().map(one).collect()
}

/// Every way to keep `left` units.
fn ways(held: &[Held], left: u64) -> Vec<Vec<u64>> {
    let Some((first, rest)) = held.split_first() else {
        return if left == 0 { vec![vec![]] } else { vec![] };
    };
    let mut all = Vec::new();
    for keeps in 0..=first.units.min(left) {
        for mut way in ways(rest, left - keeps) {
            way.insert(0, keeps);
            all.push(way);
        }
    }
    all
}

/// The most anybody keeps for each unit of weight, and what every unit kept
/// comes to if each counts for as much as its holder had with it, both over
/// one denominator.
fn heights(kept: &[u64], weights: &[u64]) -> (u64, u64) {
    let all: u64 = weights.iter().product();
    let each = || kept.iter().zip(weights);
    let highest = each().map(|(k, w)| k * all / w).max().unwrap_or(0);
    (highest, each().map(|(k, w)| k * (k + 1) * all / w).sum())
}

/// Whether neither is more than the other way has.
fn no_higher(ours: (u64, u64), theirs: (u64, u64)) -> bool {
    ours.0 <= theirs.0 && ours.1 <= theirs.1
}

fn few() -> impl Strategy<Value = Vec<Held>> {
    prop::collection::vec((1..6_u64, 1..12_u64), 1..5).prop_map(|of| held(&of))
}

/// Amounts of every size, up to the largest that can be added up.
fn many() -> impl Strategy<Value = Vec<Held>> {
    let of_any_size = |most: u32| (0..most, any::<u64>()).prop_map(|(s, n)| (n >> (63 - s)).max(1));
    let one = (of_any_size(56), of_any_size(56));
    prop::collection::vec(one, 1..60).prop_map(|of| held(&of))
}

fn some_of(held: &[Held], part: u64) -> u64 {
    let all: u64 = held.iter().map(|h| h.units).sum();
    u64::try_from(u128::from(all) * u128::from(part) / 1_000).unwrap()
}

proptest! {
    #[test]
    fn no_other_cut_leaves_a_lower_leverage(held in few(), part in 0..=1_000_u64) {
        let off = some_of(&held, part);
        let kept = cut(&held, off, Rule::Leverage).unwrap();
        let left = held.iter().map(|h| h.units).sum::<u64>() - off;
        let worth: Vec<u64> = held.iter().map(|h| h.worth).collect();
        let ours = heights(&kept, &worth);
        for way in ways(&held, left) {
            prop_assert!(no_higher(ours, heights(&way, &worth)), "{kept:?} {way:?}");
            // And the checker lets through this one alone.
            let said = check(&held, off, Rule::Leverage, &way);
            prop_assert_eq!(said.is_ok(), way == kept, "{:?} {:?}", way, said);
        }
    }

    #[test]
    fn an_even_cut_is_the_most_even_of_those_with_the_least_unpaid(
        held in few(), part in 0..=1_000_u64, lost in 1..9_u64, parts in 1..9_u64,
    ) {
        let (off, go) = (some_of(&held, part), Move { lost, parts });
        let kept = cut(&held, off, Rule::Even(go)).unwrap();
        let left = held.iter().map(|h| h.units).sum::<u64>() - off;
        let units: Vec<u64> = held.iter().map(|h| h.units).collect();
        let ours = heights(&kept, &units);
        // Units are whole, so what stays unpaid may be more than the least
        // by less than a unit an account.
        let least = least_unpaid(&held, off, go).unwrap();
        let slack = u128::from(lost) * held.len() as u128;
        prop_assert!(unpaid(&held, &kept, go).unwrap() < least + slack);
        for way in ways(&held, left) {
            let theirs = unpaid(&held, &way, go).unwrap();
            prop_assert!(theirs >= least);
            if theirs == least {
                prop_assert!(no_higher(ours, heights(&way, &units)), "{kept:?} {way:?}");
            }
            let said = check(&held, off, Rule::Even(go), &way);
            prop_assert_eq!(said.is_ok(), way == kept, "{:?} {:?}", way, said);
        }
    }

    #[test]
    fn by_leverage_the_least_stays_unpaid_wherever_the_price_goes(
        held in many(), part in 0..=1_000_u64, lost in 1..1_000_000_u64, parts in 1..1_000_000_u64,
    ) {
        let (off, go) = (some_of(&held, part), Move { lost, parts });
        let kept = cut(&held, off, Rule::Leverage).unwrap();
        let least = least_unpaid(&held, off, go).unwrap();
        let slack = u128::from(lost) * held.len() as u128;
        let ours = unpaid(&held, &kept, go).unwrap();
        prop_assert!((least..least + slack).contains(&ours), "{ours} {least}");
        // The other rule is no better there, and no worse by more.
        let even = cut(&held, off, Rule::Even(go)).unwrap();
        prop_assert!((least..least + slack).contains(&unpaid(&held, &even, go).unwrap()));
    }

    #[test]
    fn an_answer_of_any_size_is_checked_and_a_touched_one_is_not_believed(
        held in many(), part in 0..=1_000_u64, even in any::<bool>(),
        from in any::<prop::sample::Index>(), to in any::<prop::sample::Index>(),
        by in 0..60_u32,
    ) {
        let off = some_of(&held, part);
        let rule = if even { Rule::Even(GO) } else { Rule::Leverage };
        let kept = cut(&held, off, rule).unwrap();
        prop_assert_eq!(check(&held, off, rule, &kept), Ok(()));
        let (from, to, by) = (from.index(held.len()), to.index(held.len()), 1 << by);
        let mut touched = kept.clone();
        if from != to && touched[from] >= by {
            touched[from] -= by;
            touched[to] += by;
            prop_assert!(check(&held, off, rule, &touched).is_err());
        }
        touched = kept.clone();
        touched[to] += 1;
        // It cuts another sum, whatever else is wrong with it.
        prop_assert_eq!(check(&held, off, rule, &touched), Err(Fault::Sum));
        prop_assert_eq!(check(&held, off, rule, &kept[1..]), Err(Fault::Shape));
    }

    #[test]
    fn to_cut_twice_is_to_cut_once_by_the_sum(
        held in many(), one in 0..=1_000_u64, other in 0..=1_000_u64,
    ) {
        let all = some_of(&held, one);
        let first = u64::try_from(u128::from(all) * u128::from(other) / 1_000).unwrap();
        let mut half = held.clone();
        for (h, kept) in half.iter_mut().zip(cut(&held, first, Rule::Leverage).unwrap()) {
            h.units = kept;
        }
        let at_once = cut(&held, all, Rule::Leverage).unwrap();
        // Whoever has nothing left is not asked again.
        let open: Vec<usize> = (0..held.len()).filter(|i| half[*i].units > 0).collect();
        let still: Vec<Held> = open.iter().map(|i| half[*i]).collect();
        let mut twice = vec![0; held.len()];
        for (i, kept) in open.iter().zip(cut(&still, all - first, Rule::Leverage).unwrap()) {
            twice[*i] = kept;
        }
        prop_assert_eq!(twice, at_once);
    }

    #[test]
    fn nobody_gains_by_being_two(held in many(), part in 0..=1_000_u64, share in 1..100_u64) {
        let off = some_of(&held, part);
        let me = held[0];
        let of = |n: u64| u64::try_from(u128::from(n) * u128::from(share) / 100).unwrap();
        let one = Held { units: of(me.units), worth: of(me.worth) };
        let other = Held { units: me.units - one.units, worth: me.worth - one.worth };
        prop_assume!(one.units > 0 && one.worth > 0);
        let whole = cut(&held, off, Rule::Leverage).unwrap()[0];
        let mut split = vec![one, other];
        split.extend(&held[1..]);
        let split = cut(&split, off, Rule::Leverage).unwrap();
        // Two halves of the same leverage keep what the whole did. These are
        // rounded, so one of them is a little less leveraged, by less than
        // a unit of worth and one of units.
        let gained = (split[0] + split[1]).saturating_sub(whole);
        let slack = me.units / me.worth + 4;
        prop_assert!(gained <= slack, "{gained} more, allowed {slack}");
    }
}

#[test]
fn the_most_leveraged_give_way_down_to_one_leverage() {
    // Ten, five, two and one times what they are worth.
    let of = held(&[(1_000, 100), (500, 100), (200, 100), (100, 100)]);
    let kept = |off| cut(&of, off, Rule::Leverage).unwrap();
    assert_eq!(kept(0), [1_000, 500, 200, 100]);
    assert_eq!(kept(500), [500, 500, 200, 100]);
    assert_eq!(kept(700), [400, 400, 200, 100]);
    assert_eq!(kept(1_401), [100, 100, 100, 99]);
    assert_eq!(kept(1_800), [0, 0, 0, 0]);
    // The same 700, when the price is to go against them by a fifth of a
    // unit of money: whoever is worth 100 can hold 500 and still pay.
    let go = Move { lost: 1, parts: 5 };
    let even = cut(&of, 700, Rule::Even(go)).unwrap();
    assert_eq!(even, [500, 375, 150, 75]);
    assert_eq!(unpaid(&of, &even, go), Ok(0));
}

#[test]
fn a_question_that_is_none_is_refused() {
    let of = |of: &[(u64, u64)], off, rule| cut(&held(of), off, rule);
    let big = u64::MAX / 2;
    for (positions, off, rule, said) in [
        (&[(1, 1), (0, 1)][..], 0, Rule::Leverage, Unfit::Account(1)),
        (&[(1, 0)], 0, Rule::Leverage, Unfit::Account(0)),
        (&[(1, 1)], 2, Rule::Leverage, Unfit::TooMuch),
        (&[(big, 1), (1, 1)], 0, Rule::Leverage, Unfit::TooLarge),
        (&[(1, big), (1, 1)], 0, Rule::Leverage, Unfit::TooLarge),
        (
            &[(1, 1)],
            0,
            Rule::Even(Move { lost: 0, parts: 1 }),
            Unfit::Move,
        ),
        (
            &[(1, 1)],
            0,
            Rule::Even(Move { lost: 1, parts: 0 }),
            Unfit::Move,
        ),
        (
            &[(1, 1)],
            0,
            Rule::Even(Move {
                lost: u64::MAX,
                parts: 1,
            }),
            Unfit::Move,
        ),
    ] {
        assert_eq!(of(positions, off, rule), Err(said), "{positions:?}");
        assert_eq!(
            check(&held(positions), off, rule, &[]),
            Err(Fault::Unfit(said))
        );
    }
    assert_eq!(of(&[], 0, Rule::Leverage), Ok(vec![]));
    // The largest there is.
    assert_eq!(of(&[(big, big)], 1, Rule::Leverage), Ok(vec![big - 1]));
    assert_eq!(of(&[(big, 1)], 1, Rule::Leverage), Ok(vec![big - 1]));
    let go = Move {
        lost: big,
        parts: big,
    };
    assert_eq!(of(&[(big, big)], 1, Rule::Even(go)), Ok(vec![big - 1]));
}
