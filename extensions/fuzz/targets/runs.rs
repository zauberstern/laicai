//! `scripts/fuzz.sh` runs this. The input is a tape: every choice of one
//! simulated run, `laicai_sim::run_tape`.
#![no_main]

use laicai_sim::run_tape;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|tape: &[u8]| {
    assert_eq!(run_tape(tape).violations, []);
});
