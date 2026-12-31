//! Errors of writing a game into a database.

/// The game was not written; the database is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InsertGameError {
    /// The database file is missing.
    #[error("database not found")]
    NotFound,
    /// The game to replace is no longer in the database.
    #[error("the game is no longer in the database")]
    GameMissing,
    /// The file is no database this version can change.
    #[error("the file is not a database that can be changed")]
    NotUsable,
    /// An import or another program uses the database.
    #[error("database is in use")]
    InUse,
    /// The file or its folder cannot be written.
    #[error("database is read-only")]
    ReadOnly,
    /// There is no room for the game.
    #[error("disk is full")]
    DiskFull,
    /// The writing ended before it was finished.
    #[error("writing the game was interrupted")]
    Interrupted,
    /// The database engine reported something else.
    #[error("writing the game failed: {0}")]
    Failed(String),
}
