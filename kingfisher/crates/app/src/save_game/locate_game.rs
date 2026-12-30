//! Finding a game again after other games in the file changed.

use std::ops::Range;

use kingfisher_domain::parse_pgn::split_games;

use crate::open_game::{FilePlace, GameKey};

/// Where the remembered game is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Located {
    /// Found at this range and current zero-based index.
    Range {
        /// Current game index.
        index: usize,
        /// Byte range in the decoded file text.
        range: Range<usize>,
    },
    /// The file has no games and the remembered place is the new empty game.
    Empty,
    /// No game has the remembered content key.
    Missing,
    /// Several equally near games have the remembered key.
    Ambiguous,
}

/// Locates `place` by its content key and nearest current index.
pub(super) fn locate_game(text: &str, place: &FilePlace) -> Located {
    let ranges = split_games(text);
    if ranges.is_empty() {
        return if place.index == 0 && place.key.matches("") {
            Located::Empty
        } else {
            Located::Missing
        };
    }
    let mut best: Option<(usize, usize)> = None;
    let mut ties = 0usize;
    for (index, range) in ranges.iter().enumerate() {
        let slice = text.get(range.clone()).unwrap_or("");
        if !place.key.matches(slice) {
            continue;
        }
        let distance = index.abs_diff(place.index);
        match best {
            Some((best_distance, _)) if distance > best_distance => {}
            Some((best_distance, _)) if distance == best_distance => ties += 1,
            _ => {
                best = Some((distance, index));
                ties = 1;
            }
        }
    }
    match (best, ties) {
        (Some((_, index)), 1) => {
            let Some(range) = ranges.get(index).cloned() else {
                return Located::Missing;
            };
            Located::Range { index, range }
        }
        (Some(_), _) => Located::Ambiguous,
        (None, _) => Located::Missing,
    }
}

/// The number of games currently in `text`.
pub(super) fn game_count(text: &str) -> usize {
    split_games(text).len()
}

/// The key of a replacement written with the file's line endings.
pub(super) fn replacement_key(normalized_pgn: &str) -> GameKey {
    GameKey::of_text(normalized_pgn)
}
