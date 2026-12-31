//! Streams PGN files into a database in cancellable transaction batches.
//!
//! Parsing runs in parallel on up to eight threads; one writer appends each
//! batch with the DuckDB appender inside its own transaction. A cancellation
//! discards the unfinished batch and keeps every finished batch.
//!
//! Games are recognised by a 64-bit content fingerprint covering the outcome,
//! every tag in order, the main-line moves and the stored movetext. A game
//! whose fingerprint is already in the database is skipped. That makes an
//! import repeatable; two really identical games inside one source are stored
//! only once, because they share the same fingerprint.

mod build_index;
mod open_source;
mod parse_batch;
mod read_games;
mod run_import;
mod write_batch;

#[cfg(test)]
mod tests;

pub use build_index::complete_position_index;
pub use run_import::DuckDbImporter;
