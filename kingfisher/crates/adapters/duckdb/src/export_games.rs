//! Exports database games as a PGN file through an atomic writer.

mod run_export;
mod write_atomically;

#[cfg(test)]
mod tests;

pub use run_export::DuckDbExporter;
