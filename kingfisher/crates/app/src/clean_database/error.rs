//! Errors of deleting games and cleaning up.

/// Games could not be deleted or space could not be freed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CleanDatabaseError {
    /// The database file is missing.
    #[error("database not found")]
    NotFound,
    /// The file is no database this version can change.
    #[error("the file is not a database that can be changed")]
    NotUsable,
    /// A search, import or export, or another program uses the database.
    #[error("database is in use")]
    InUse,
    /// The file or its folder cannot be written.
    #[error("database is read-only")]
    ReadOnly,
    /// There is no room for the smaller copy.
    #[error("disk is full")]
    DiskFull,
    /// The work was cancelled; the database is complete.
    #[error("cleaning up was cancelled")]
    Cancelled,
    /// The database engine or the file system reported something else.
    #[error("cleaning up failed: {0}")]
    Failed(String),
}
