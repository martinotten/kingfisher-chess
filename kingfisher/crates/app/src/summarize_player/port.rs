//! Where the games of a player come from.

use std::path::Path;

use kingfisher_domain::game_tree::Outcome;

use super::read_speed::Speed;
use crate::run_jobs::Cancel;

/// What the summary needs to know about one game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerGame {
    /// Whether the player had White.
    pub white: bool,
    /// How the game ended.
    pub outcome: Outcome,
    /// The player's rating at that time.
    pub rating: Option<u16>,
    /// The date as `year * 10000 + month * 100 + day`; unknown parts are zero.
    pub date: i32,
    /// The class of its time control.
    pub speed: Option<Speed>,
    /// The opening without its variation.
    pub opening: Option<&'static str>,
}

/// Why there is no summary.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SummarizePlayerError {
    /// Another player was chosen meanwhile.
    #[error("the summary was cancelled")]
    Cancelled,
    /// The database could not be read.
    #[error("the games could not be read: {0}")]
    Failed(String),
}

/// Reads the games of a player from a database.
pub trait SummarizePlayerPort: Send + Sync {
    /// All games of the player with exactly this name, oldest number first.
    ///
    /// # Errors
    ///
    /// Returns an error when the database cannot be read or `cancel` is set.
    fn list_games(
        &self,
        database: &Path,
        player: &str,
        cancel: &Cancel,
    ) -> Result<Vec<PlayerGame>, SummarizePlayerError>;
}
