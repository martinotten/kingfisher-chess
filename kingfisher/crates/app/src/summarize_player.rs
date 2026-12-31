//! What the games of a database say about one player.

mod choose_speed;
mod count_games;
mod port;
mod read_speed;

#[cfg(test)]
mod tests;

pub use choose_speed::PlayerState;
pub use count_games::{OpeningTally, PlayerSummary, RatingPoint, Tally};
pub use port::{PlayerGame, SummarizePlayerError, SummarizePlayerPort};
pub use read_speed::Speed;
