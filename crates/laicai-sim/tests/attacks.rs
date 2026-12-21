//! The board must read "held" on every line.

use laicai_sim::attacks::BOARD;

#[test]
fn every_attack_on_the_board_is_stopped() {
    let through: Vec<String> = BOARD
        .iter()
        .filter_map(|attack| {
            (attack.mount)()
                .err()
                .map(|how| format!("{}: {} ({how})", attack.class, attack.attempt))
        })
        .collect();
    assert_eq!(through, Vec::<String>::new());
}
