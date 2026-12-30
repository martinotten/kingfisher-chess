//! Streams Lichess puzzle CSV files into new DuckDB puzzle databases.
//!
//! Parsing runs in parallel on up to eight threads while one writer appends
//! batches to a temporary database. The finished file is published without
//! ever overwriting an existing target, so a cancelled or failed import leaves
//! no partial database.

mod create_target;
mod describe_schema;
mod parse_batch;
mod read_csv;
mod run_import;
mod write_puzzles;

#[cfg(test)]
mod tests;

pub use run_import::DuckDbPuzzleImporter;
