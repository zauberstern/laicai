//! `scripts/fuzz.sh` runs this. The first byte chooses the reader.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../../crates/laicai-sim/tests/strangers/readers.rs"]
mod readers;

fuzz_target!(|bytes: &[u8]| {
    if let Some((&which, bytes)) = bytes.split_first() {
        let (_, read) = readers::READERS[usize::from(which) % readers::READERS.len()];
        read(bytes);
    }
});
