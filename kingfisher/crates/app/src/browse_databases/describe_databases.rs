//! Values shown by the database catalogue.

use std::path::{Path, PathBuf};

use super::error::ManageDatabasesError;

use crate::name_file;

/// A validated database name without the `.duckdb` extension.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DatabaseName(String);

impl DatabaseName {
    /// Validates a database name, accepting an optional `.duckdb` suffix.
    pub fn new(name: &str) -> Result<Self, ManageDatabasesError> {
        name_file::validate_stem(name, ".duckdb")
            .map(Self)
            .map_err(|_| ManageDatabasesError::InvalidName)
    }

    /// The validated name without extension.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The file name with the database extension.
    pub fn file_name(&self) -> String {
        format!("{}.duckdb", self.0)
    }

    /// A path inside `folder` using this name.
    pub fn path_in(&self, folder: &Path) -> PathBuf {
        folder.join(self.file_name())
    }
}

/// One database file found on disk, before its contents are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseFile {
    /// Database file path.
    pub path: PathBuf,
    /// File size in bytes.
    pub bytes: u64,
}

/// Metadata read from one database file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseInfo {
    /// Display title stored in the file.
    pub title: String,
    /// Description stored in the file.
    pub description: String,
    /// Number of stored games.
    pub games: u64,
    /// Number of distinct player names.
    pub players: u64,
    /// Earliest known year, when dates exist.
    pub first_year: Option<u16>,
    /// Latest known year, when dates exist.
    pub last_year: Option<u16>,
}

/// One row of the database list, possibly still being inspected.
#[derive(Clone, Debug, PartialEq)]
pub struct DatabaseEntry {
    /// Database file path.
    pub path: PathBuf,
    /// File size in bytes.
    pub bytes: u64,
    /// Read metadata once inspection finished successfully.
    pub info: Option<DatabaseInfo>,
    /// Problem keeping this file from being used.
    pub problem: Option<ManageDatabasesError>,
    /// Whether an inspection job is currently running for this row.
    pub inspecting: bool,
}

impl DatabaseEntry {
    /// Creates a row from a freshly listed file.
    pub fn new(file: DatabaseFile) -> Self {
        Self {
            path: file.path,
            bytes: file.bytes,
            info: None,
            problem: None,
            inspecting: false,
        }
    }

    /// The stored title, or the file name while there is none.
    pub fn title(&self) -> String {
        let title = self.info.as_ref().map(|info| info.title.trim());
        match title.filter(|title| !title.is_empty()) {
            Some(title) => title.to_owned(),
            None => {
                let name = self.path.file_stem().unwrap_or_default();
                name.to_string_lossy().into_owned()
            }
        }
    }

    /// Whether this entry is usable and has no reported problem.
    pub fn is_usable(&self) -> bool {
        self.problem.is_none()
    }
}

/// What a person can call a database: its file, its title and what it is for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatabaseLabels {
    /// File name without the `.duckdb` extension.
    pub name: String,
    /// Display title; the file name is shown while it is empty.
    pub title: String,
    /// What the database is for.
    pub description: String,
}

/// New names for an existing database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRename {
    /// Existing database file.
    pub from: PathBuf,
    /// New database file; the same as `from` when only the labels change.
    pub to: PathBuf,
    /// New display title.
    pub title: String,
    /// New description.
    pub description: String,
}
