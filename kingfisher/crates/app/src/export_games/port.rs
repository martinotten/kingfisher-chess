//! The export port, its writer and its request values.

use std::path::Path;

use super::describe_request::ExportSelection;
use super::error::ExportGamesError;
use crate::run_jobs::Cancel;

/// Game source values passed to the export port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportQuery {
    /// Database that holds the games.
    pub database: std::path::PathBuf,
    /// Games to write.
    pub selection: ExportSelection,
}

/// A blocking source of PGN games.
pub struct ExportJob<'a> {
    /// Database and selection to read.
    pub query: &'a ExportQuery,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
    /// Receives each game's PGN text.
    pub write_game: &'a mut dyn FnMut(&str) -> Result<(), ExportGamesError>,
}

/// A writer that publishes a complete file or leaves the old target untouched.
pub trait PgnWriter: Send {
    /// Appends bytes to the temporary file.
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError>;

    /// Flushes, syncs and publishes the file. On error the target is unchanged
    /// and the temporary file is removed.
    fn commit(self: Box<Self>) -> Result<(), ExportGamesError>;

    /// Discards the temporary file and leaves the target untouched.
    fn abort(self: Box<Self>);
}

/// Blocking storage that reads games from a database.
pub trait ExportGamesPort: Send + Sync {
    /// Streams the selected games into the job's writer callback.
    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError>;
}

/// Blocking storage that writes the exported PGN file atomically.
pub trait ExportTargetPort: Send + Sync {
    /// Opens an atomic writer for `target`.
    fn open_writer(&self, target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError>;

    /// Removes a published file. One that cannot be removed stays.
    fn discard(&self, target: &Path);
}
