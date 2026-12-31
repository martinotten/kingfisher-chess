//! Ports and the running-game contract of the play engine flow.

use std::path::Path;

use super::error::BookError;

/// Reads opening book files requested by a play session.
pub trait OpeningBookFiles: Send + Sync {
    /// Reads a PGN or EPD book as text.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the file cannot be read.
    fn read_text(&self, path: &Path) -> Result<String, BookError>;

    /// Returns the length of a Polyglot book in bytes.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the file cannot be read.
    fn polyglot_len(&self, path: &Path) -> Result<u64, BookError>;

    /// Reads a slice of a Polyglot book.
    ///
    /// # Errors
    ///
    /// Returns a typed book error when the slice cannot be read.
    fn read_polyglot_chunk(
        &self,
        path: &Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError>;
}
