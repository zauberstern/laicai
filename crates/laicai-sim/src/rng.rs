//! The simulator's only source of chance: `SplitMix64` (Steele, Lea and
//! Flood, OOPSLA 2014), the same on every machine. Nothing in the simulator
//! may ask a clock, a scheduler or a hash map's order.

use std::sync::{Arc, Mutex, PoisonError};

/// A seeded generator.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
    tape: Option<Tape>,
}

/// Choices written down beforehand, one byte each, for whoever wants to steer
/// a run and not leave it to a seed. A clone reads on where the other stopped.
#[derive(Clone, Debug)]
pub struct Tape(Arc<Mutex<(Vec<u8>, usize)>>);

impl Tape {
    /// The choices in `bytes`, from the first.
    pub fn new(bytes: &[u8]) -> Tape {
        Tape(Arc::new(Mutex::new((bytes.to_vec(), 0))))
    }

    fn next(&self) -> Option<u8> {
        let mut tape = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (bytes, at) = &mut *tape;
        let byte = bytes.get(*at).copied()?;
        *at += 1;
        Some(byte)
    }

    /// Whether every choice on it has been made.
    pub fn is_spent(&self) -> bool {
        let tape = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        tape.1 >= tape.0.len()
    }
}

impl Rng {
    /// A generator for `seed`.
    pub const fn new(seed: u64) -> Rng {
        Rng {
            state: seed,
            tape: None,
        }
    }

    /// The same, with the top eight bits of each number off `tape` for as
    /// long as it lasts. They decide which of a few things happens; of a
    /// large number they are the size.
    pub fn taped(seed: u64, tape: &Tape) -> Rng {
        Rng {
            state: seed,
            tape: Some(tape.clone()),
        }
    }

    /// Whether somebody wrote the choices down.
    pub fn is_taped(&self) -> bool {
        self.tape.is_some()
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        match self.tape.as_ref().and_then(Tape::next) {
            Some(byte) => u64::from(byte) << 56 | z >> 8,
            None => z,
        }
    }

    /// Uniform in `0..n` (for `n > 0`), by Lemire's multiply-shift.
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next_u64()) * u128::from(n)) >> 64) as u64
    }

    /// True with probability `percent` / 100.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// One element of a non-empty slice.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[usize::try_from(self.below(items.len() as u64)).unwrap_or(0)]
    }
}
