//! Randomness passed into a game so colour and book choices are deterministic.

use rand::{RngCore, SeedableRng, rngs::StdRng};

/// A source of random numbers owned by one game.
pub struct RandomSource {
    next: Box<dyn FnMut() -> u64 + Send>,
}

impl std::fmt::Debug for RandomSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RandomSource")
    }
}

impl RandomSource {
    /// Wraps any `rand` generator supplied by the caller.
    pub fn from_rng<R: RngCore + Send + 'static>(mut rng: R) -> Self {
        Self {
            next: Box::new(move || rng.next_u64()),
        }
    }

    /// Creates a reproducible generator for a fixed seed.
    pub fn seeded(seed: u64) -> Self {
        Self::from_rng(StdRng::seed_from_u64(seed))
    }

    pub(super) fn below(&mut self, bound: u64) -> u64 {
        if bound <= 1 {
            return 0;
        }
        (self.next)() % bound
    }
}
