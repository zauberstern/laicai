//! The simulator holds the line on a spread of seeds, and replays exactly.

use laicai_sim::run;

#[test]
fn thirty_two_seeds_break_nothing() {
    // CI runs a thousand in release (`laicai sim --seeds 1000`); this is the
    // quick version every `cargo test` gets.
    let mut totals = (0, 0, 0, 0, 0);
    let mut house = (0, 0, 0);
    for seed in 0..32 {
        let out = run(seed, 300);
        assert_eq!(out.violations, vec![], "seed {seed}");
        totals.0 += out.reserved;
        totals.1 += out.refused;
        totals.2 += out.posted;
        totals.3 += out.faults;
        totals.4 += out.checkpoints;
        house.0 += out.settled;
        house.1 += out.forged;
        house.2 += out.crashes;
    }
    // The runs must actually exercise each path, or "nothing broke" means little.
    assert!(
        totals.0 > 100 && totals.1 > 100 && totals.2 > 50 && totals.3 > 100 && totals.4 > 100,
        "{totals:?}"
    );
    assert!(
        house.0 > 1_500 && house.1 > 1_500 && house.2 > 800,
        "{house:?}"
    );
}

#[test]
fn a_seed_replays_exactly() {
    assert_eq!(run(42, 200), run(42, 200));
}
