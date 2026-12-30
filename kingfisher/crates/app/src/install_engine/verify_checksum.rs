//! SHA-256 checksums and the hashing archive sink.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use sha2::{Digest, Sha256};

use super::error::EngineError;
use super::port::ArchiveSink;

/// A SHA-256 checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checksum([u8; 32]);

impl Checksum {
    /// Parses 64 hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() != 64 {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (slot, pair) in bytes.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            let [high, low] = *pair;
            *slot = (hex_value(high)? << 4) | hex_value(low)?;
        }
        Some(Self(bytes))
    }

    pub(crate) fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Returns the checksum as 64 lower-case hexadecimal digits.
    pub fn to_hex(&self) -> String {
        let mut text = String::with_capacity(64);
        for byte in self.0 {
            text.push_str(&format!("{byte:02x}"));
        }
        text
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

impl fmt::Display for Checksum {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

/// Hashes every chunk on its way to the wrapped sink.
pub(crate) struct HashingSink {
    inner: Arc<dyn ArchiveSink>,
    state: Mutex<HashState>,
}

struct HashState {
    hasher: Sha256,
    bytes: u64,
}

impl HashingSink {
    pub(crate) fn new(inner: Arc<dyn ArchiveSink>) -> Self {
        Self {
            inner,
            state: Mutex::new(HashState {
                hasher: Sha256::new(),
                bytes: 0,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(crate) fn finish(&self) -> (Checksum, u64) {
        let mut state = self.lock();
        let hasher = std::mem::replace(&mut state.hasher, Sha256::new());
        let digest = hasher.finalize();
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&digest);
        (Checksum::from_bytes(bytes), state.bytes)
    }
}

impl ArchiveSink for HashingSink {
    fn write(&self, chunk: &[u8]) -> Result<(), EngineError> {
        self.inner.write(chunk)?;
        let mut state = self.lock();
        state.hasher.update(chunk);
        state.bytes = state.bytes.saturating_add(chunk.len() as u64);
        Ok(())
    }
}
