//! Streams Lichess puzzle CSV files into new DuckDB puzzle databases.
//!
//! Parsing runs in parallel on up to eight threads while one writer appends
//! batches to a temporary database. The finished file is published without
//! ever overwriting an existing target, so a cancelled or failed import leaves
//! no partial database.

mod create_target;
mod csv_stream;
mod parse_batch;
mod run_import;
mod schema;
mod writer;

#[cfg(test)]
mod tests;

pub use run_import::DuckDbPuzzleImporter;
