//! Finding a game again after other games in the file changed.

use std::ops::Range;

use super::{FilePlace, GameKey};
use kingfisher_domain::parse_pgn::split_games;

/// Where the remembered game is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Located {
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
pub(crate) fn locate_game(text: &str, place: &FilePlace) -> Located {
    let ranges = split_games(text);
    if ranges.is_empty() {
        return if place.index == 0 && place.key.matches("") {
            Located::Empty
        } else {
            Located::Missing
        };
    }
    let mut best: Option<(usize, usize, Range<usize>)> = None;
    let mut tied = false;
    for (index, range) in ranges.iter().enumerate() {
        let slice = text.get(range.clone()).unwrap_or("");
        if !place.key.matches(slice) {
            continue;
        }
        let distance = index.abs_diff(place.index);
        match best {
            Some((best_distance, _, _)) if distance > best_distance => {}
            Some((best_distance, _, _)) if distance == best_distance => tied = true,
            _ => {
                best = Some((distance, index, range.clone()));
                tied = false;
            }
        }
    }
    match (best, tied) {
        (Some((_, index, range)), false) => Located::Range { index, range },
        (Some(_), true) => Located::Ambiguous,
        (None, _) => Located::Missing,
    }
}

/// The key of a game replacement written in its final text.
pub(crate) fn replacement_key(normalized_pgn: &str) -> GameKey {
    GameKey::of_text(normalized_pgn)
}
