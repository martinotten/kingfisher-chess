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

/// A fixed stream of raw random words, used by tests to force a choice.
#[cfg(test)]
pub(super) struct FixedRandom {
    words: std::collections::VecDeque<u64>,
}

#[cfg(test)]
impl FixedRandom {
    pub(super) fn new(words: impl IntoIterator<Item = u64>) -> Self {
        Self {
            words: words.into_iter().collect(),
        }
    }
}

#[cfg(test)]
impl RngCore for FixedRandom {
    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    fn next_u64(&mut self) -> u64 {
        self.words.pop_front().unwrap_or(0)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            for (slot, byte) in chunk.iter_mut().zip(bytes) {
                *slot = byte;
            }
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}
