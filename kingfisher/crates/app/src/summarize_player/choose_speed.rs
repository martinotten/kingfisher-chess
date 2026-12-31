//! The chosen player, their games and which of them count.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::count_games::PlayerSummary;
use super::port::{PlayerGame, SummarizePlayerError};
use super::read_speed::Speed;

/// The profile of one player while it is read and afterwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerState {
    database: PathBuf,
    name: String,
    games: Option<Result<Vec<PlayerGame>, SummarizePlayerError>>,
    speed: Option<Speed>,
    summary: PlayerSummary,
}

impl PlayerState {
    /// The profile of `name`, whose games are yet to be read.
    pub fn new(database: PathBuf, name: String) -> Self {
        Self {
            database,
            name,
            games: None,
            speed: None,
            summary: PlayerSummary::default(),
        }
    }

    /// The database with the games.
    pub fn database(&self) -> &Path {
        &self.database
    }

    /// The player's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the games are still being read.
    pub fn is_reading(&self) -> bool {
        self.games.is_none()
    }

    /// Why the games could not be read.
    pub fn error(&self) -> Option<&SummarizePlayerError> {
        self.games.as_ref()?.as_ref().err()
    }

    /// Takes the games that were read.
    pub fn finish(&mut self, games: Result<Vec<PlayerGame>, SummarizePlayerError>) {
        self.games = Some(games);
        self.count_again();
    }

    /// The speeds the player's games have, fastest first.
    pub fn speeds(&self) -> Vec<Speed> {
        let speeds: BTreeSet<_> = self.known_games().filter_map(|game| game.speed).collect();
        speeds.into_iter().collect()
    }

    /// The speed whose games count, or nothing when all do.
    pub fn speed(&self) -> Option<Speed> {
        self.speed
    }

    /// Counts only the games of `speed`, or all of them.
    pub fn choose_speed(&mut self, speed: Option<Speed>) {
        self.speed = speed;
        self.count_again();
    }

    /// The counted games.
    pub fn summary(&self) -> &PlayerSummary {
        &self.summary
    }

    fn known_games(&self) -> impl Iterator<Item = &PlayerGame> {
        self.games.iter().flatten().flatten()
    }

    fn count_again(&mut self) {
        let speed = self.speed;
        let counted = self
            .known_games()
            .filter(|game| speed.is_none() || game.speed == speed);
        self.summary = PlayerSummary::count(counted);
    }
}
