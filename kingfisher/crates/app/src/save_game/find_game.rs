//! Counting games in a file before appending another one.

use kingfisher_domain::parse_pgn::split_games;

/// The number of games currently in `text`.
pub(super) fn game_count(text: &str) -> usize {
    split_games(text).len()
}
