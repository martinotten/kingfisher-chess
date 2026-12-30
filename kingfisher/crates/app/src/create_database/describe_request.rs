//! Values of a create database request.

use std::path::PathBuf;

/// A new database file to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateDatabaseRequest {
    /// File that receives the database; it must not exist yet.
    pub target: PathBuf,
    /// Display title stored in the database.
    pub title: String,
    /// Description stored in the database.
    pub description: String,
}

/// A database that was created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedDatabase {
    /// Path of the new database file.
    pub path: PathBuf,
    /// Title stored in the file.
    pub title: String,
    /// Description stored in the file.
    pub description: String,
}
