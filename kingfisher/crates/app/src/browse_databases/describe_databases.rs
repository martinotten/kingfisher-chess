//! Values shown by the database catalogue.

use std::path::{Path, PathBuf};

use super::error::ManageDatabasesError;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const INVALID_CHARS: [char; 9] = ['<', '>', ':', '"', '|', '?', '*', '/', '\\'];
const MAX_NAME_BYTES: usize = 248;

/// A validated database name without the `.duckdb` extension.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DatabaseName(String);

impl DatabaseName {
    /// Validates a database name, accepting an optional `.duckdb` suffix.
    pub fn new(name: &str) -> Result<Self, ManageDatabasesError> {
        let trimmed = name.trim();
        let stem = trimmed
            .strip_suffix(".duckdb")
            .or_else(|| trimmed.strip_suffix(".DUCKDB"))
            .unwrap_or(trimmed)
            .trim();
        if stem.is_empty() || stem.len() > MAX_NAME_BYTES {
            return Err(ManageDatabasesError::InvalidName);
        }
        if stem.ends_with('.')
            || stem
                .chars()
                .any(|character| character.is_control() || INVALID_CHARS.contains(&character))
        {
            return Err(ManageDatabasesError::InvalidName);
        }
        let first = stem.split('.').next().unwrap_or_default().to_uppercase();
        if RESERVED.contains(&first.as_str()) {
            return Err(ManageDatabasesError::InvalidName);
        }
        Ok(Self(stem.to_owned()))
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

    /// Whether this entry is usable and has no reported problem.
    pub fn is_usable(&self) -> bool {
        self.problem.is_none()
    }
}

/// A rename request between two database files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseRename {
    /// Existing database file.
    pub from: PathBuf,
    /// New database file.
    pub to: PathBuf,
}
