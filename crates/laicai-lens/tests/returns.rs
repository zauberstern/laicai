//! Performance figures two people can agree on.

use laicai_core::Ppb;
use laicai_lens::returns::{
    Day, Growth, Revised, Timing, Unmeasured, modified_dietz, restate, time_weighted,
};
use proptest::prelude::*;

fn day(day: u32, value: i128, flow: i128) -> Day {
    Day { day, value, flow }
}

#[test]
fn a_deposit_is_not_performance() {
    // 100 grows to 110, the client adds 100 at the next open, and the 210
    // grows to 231. Both days made 10%; the manager made 21%, whatever the
    // client's timing.
    let days = [day(0, 10_000, 0), day(1, 11_000, 0), day(2, 23_100, 10_000)];
    let growth = time_weighted(&days, Timing::Open).unwrap();
    assert_eq!(growth.rate(), (Ppb::percent(21), true));
    assert!(growth.contains(121, 100));

    // The same closes with the deposit taken to arrive at the close mean a
    // different second day: (231 - 100) / 110.
    let growth = time_weighted(&days, Timing::Close).unwrap();
    assert!(growth.contains(131, 100));
}

#[test]
fn a_return_that_cannot_be_measured_says_why() {
    assert_eq!(
        time_weighted(&[day(0, 100, 0)], Timing::Open),
        Err(Unmeasured::NoPeriod)
    );
    assert_eq!(
        time_weighted(&[day(1, 100, 0), day(1, 100, 0)], Timing::Open),
        Err(Unmeasured::NoPeriod)
    );
    // Everything was withdrawn: the next day has nothing to grow from.
    assert_eq!(
        time_weighted(
            &[day(0, 100, 0), day(1, 0, -100), day(2, 50, 50)],
            Timing::Close
        ),
        Err(Unmeasured::NoCapital { day: 2 })
    );
    assert_eq!(
        time_weighted(&[day(0, 100, 0), day(1, -5, 0)], Timing::Open),
        Err(Unmeasured::Underwater { day: 1 })
    );
    assert_eq!(
        time_weighted(&[day(0, i128::MAX, 0), day(1, 1, 1)], Timing::Open),
        Err(Unmeasured::OutOfRange)
    );
    // A total loss is a return, of minus one hundred percent.
    let lost = time_weighted(&[day(0, 100, 0), day(1, 0, 0)], Timing::Open).unwrap();
    assert_eq!(lost.rate(), (Ppb::percent(-100), true));
}

#[test]
fn modified_dietz_weights_a_flow_by_the_time_it_was_invested() {
    // The textbook case: 100,000 opens, 10,000 arrives a third of the way
    // through a 30-day month, 115,000 closes. Gain 5,000 on average capital
    // of 100,000 + 10,000 * 20/30.
    let r = modified_dietz(10_000_000, 11_500_000, &[(10, 1_000_000)], 0, 30).unwrap();
    assert_eq!(r, Ppb(46_875_000)); // 5,000 / 106,666.67 = 4.6875%
    // With no flows it is the simple return.
    assert_eq!(modified_dietz(200, 250, &[], 3, 9), Ok(Ppb::percent(25)));
    // A flow on the last day earned nothing and weighs nothing.
    assert_eq!(
        modified_dietz(200, 350, &[(9, 100)], 3, 9),
        Ok(Ppb::percent(25))
    );
}

#[test]
fn modified_dietz_refuses_what_it_cannot_weigh() {
    assert_eq!(modified_dietz(1, 1, &[], 5, 5), Err(Unmeasured::NoPeriod));
    assert_eq!(
        modified_dietz(1, 1, &[(9, 1)], 0, 8),
        Err(Unmeasured::NoPeriod)
    );
    assert_eq!(
        modified_dietz(1, 1, &[(0, 1)], 0, 8),
        Err(Unmeasured::NoPeriod)
    );
    assert_eq!(modified_dietz(100, 0, &[(1, -100)], 0, 10), Ok(Ppb(0)));
    assert_eq!(
        modified_dietz(100, 0, &[(1, -200)], 0, 10),
        Err(Unmeasured::NoCapital { day: 10 })
    );
    assert_eq!(
        modified_dietz(i128::MAX, 0, &[], 0, 2),
        Err(Unmeasured::OutOfRange)
    );
}

#[test]
fn a_restatement_names_the_days_and_both_returns() {
    let reported = [day(0, 1_000, 0), day(1, 1_100, 0), day(2, 1_210, 0)];
    // A dividend booked late: day 1 was really worth 1,120, and a day 3
    // has since been valued.
    let known = [
        day(0, 1_000, 0),
        day(1, 1_120, 0),
        day(2, 1_210, 0),
        day(3, 1_210, 0),
    ];
    let r = restate(&reported, &known, Timing::Open);
    assert_eq!(
        r.revised,
        [
            Revised {
                day: 1,
                was: Some(reported[1]),
                now: Some(known[1])
            },
            Revised {
                day: 3,
                was: None,
                now: Some(known[3])
            },
        ]
    );
    // The total did not change, only how it was earned.
    assert_eq!(r.reported.unwrap().rate().0, Ppb::percent(21));
    assert_eq!(r.known.unwrap().rate().0, Ppb::percent(21));
    assert_eq!(restate(&known, &known, Timing::Open).revised, []);
    // A day that vanished is reported as such.
    assert_eq!(
        restate(&known, &reported, Timing::Open).revised[1],
        Revised {
            day: 3,
            was: Some(known[3]),
            now: None
        }
    );
}

/// However narrow, an interval can lie across the point where one billionth
/// rounds up to the next. Then, and only then, there is no one figure.
fn names_one_figure_or_straddles(growth: &Growth) -> bool {
    let (rate, one_figure) = growth.rate();
    let half_way_up = u128::try_from(2 * (1_000_000_000 + i128::from(rate.0)) + 1).unwrap();
    one_figure || growth.contains(half_way_up, 2_000_000_000)
}

#[test]
fn a_return_on_the_edge_between_two_figures_says_so() {
    // Found by the property below.
    let days = [
        day(1, 1_185, 0),
        day(2, 1_181, -19),
        day(3, 286, -37),
        day(4, 887, 10),
        day(5, 720, -29),
    ];
    let growth = time_weighted(&days, Timing::Close).unwrap();
    assert!(growth.slack() < 10_000);
    assert!(!growth.rate().1);
    assert!(names_one_figure_or_straddles(&growth));
}

/// A history of small integers, so the exact product fits in `u128`.
fn history() -> impl Strategy<Value = Vec<Day>> {
    proptest::collection::vec((1u32..5, 1i128..2_000, -50i128..50), 2..7).prop_map(|steps| {
        let mut at = 0;
        steps
            .into_iter()
            .map(|(gap, value, flow)| {
                at += gap;
                day(at, value, flow)
            })
            .collect()
    })
}

proptest! {
    /// The interval always holds the exact rational answer, and is tight.
    #[test]
    fn the_bounds_hold_the_exact_answer(days in history(), open in any::<bool>()) {
        let timing = if open { Timing::Open } else { Timing::Close };
        let (mut num, mut den) = (1u128, 1u128);
        let mut measurable = true;
        for pair in days.windows(2) {
            let (base, result) = match timing {
                Timing::Open => (pair[0].value + pair[1].flow, pair[1].value),
                Timing::Close => (pair[0].value, pair[1].value - pair[1].flow),
            };
            if base <= 0 || result < 0 {
                measurable = false;
                break;
            }
            num *= result.unsigned_abs();
            den *= base.unsigned_abs();
        }
        match time_weighted(&days, timing) {
            Ok(growth) => {
                prop_assert!(measurable);
                prop_assert!(growth.contains(num, den), "{growth:?} does not hold {num}/{den}");
                // Two roundings a link, each under one unit, compounding
                // through at most six links of at most 2,000-fold growth.
                prop_assert!(growth.slack() >= 0);
                if num <= den.saturating_mul(4) {
                    prop_assert!(growth.slack() < 10_000, "slack {}", growth.slack());
                    prop_assert!(names_one_figure_or_straddles(&growth), "{growth:?}");
                }
            }
            Err(Unmeasured::NoCapital { .. } | Unmeasured::Underwater { .. }) => prop_assert!(!measurable),
            Err(Unmeasured::OutOfRange) => prop_assert!(num / den > 1_000),
            Err(Unmeasured::NoPeriod) => prop_assert!(false, "days were in order"),
        }
    }

    /// Splitting a quiet period into more valuation days changes nothing.
    #[test]
    fn more_valuations_of_the_same_path_give_the_same_return(
        closes in proptest::collection::vec(1i128..1_000_000_000, 3..40),
    ) {
        let all: Vec<Day> = (0u32..).zip(&closes).map(|(d, v)| day(d, *v, 0)).collect();
        let ends = [all[0], *all.last().unwrap()];
        let linked = time_weighted(&all, Timing::Open).unwrap();
        let direct = time_weighted(&ends, Timing::Open).unwrap();
        let (first, last) = (closes[0].unsigned_abs(), closes[closes.len() - 1].unsigned_abs());
        prop_assert!(direct.contains(last, first));
        prop_assert!(linked.contains(last, first));
    }

    /// With no flows, Dietz and time-weighting are the same number.
    #[test]
    fn without_flows_the_two_measures_agree(open in 1i128..1_000_000_000_000, close in 0i128..1_000_000_000_000) {
        prop_assume!(close < open * 1_000);
        let dietz = modified_dietz(open, close, &[], 0, 30).unwrap();
        let growth = time_weighted(&[day(0, open, 0), day(30, close, 0)], Timing::Open).unwrap();
        let (twr, one_figure) = growth.rate();
        prop_assert!(names_one_figure_or_straddles(&growth), "{growth:?}");
        // On the edge between two figures, Dietz is one of the two.
        prop_assert!(dietz == twr || (!one_figure && dietz.0 == twr.0 + 1), "{dietz:?} {growth:?}");
    }
}

#[test]
fn no_change_is_no_growth() {
    assert_eq!(Growth::NONE.rate(), (Ppb(0), true));
    assert_eq!(Growth::NONE.slack(), 0);
}
