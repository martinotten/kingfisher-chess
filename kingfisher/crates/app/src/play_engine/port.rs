//! The port for reading opening book files.

use std::path::Path;

use super::error::BookError;

/// Reads opening book files. Implementations block and belong in a job.
pub trait OpeningBookFiles: Send + Sync {
    /// Reads a PGN or EPD file as UTF-8 text.
    fn read_text(&self, path: &Path) -> Result<String, BookError>;

    /// Returns the file size in bytes of a Polyglot book.
    fn polyglot_len(&self, path: &Path) -> Result<u64, BookError>;

    /// Reads exactly `length` bytes at `offset` from a Polyglot book.
    fn read_polyglot_chunk(
        &self,
        path: &Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError>;
}
