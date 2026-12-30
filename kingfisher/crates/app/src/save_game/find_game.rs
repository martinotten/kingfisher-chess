//! Counting games in a file and finding the one a person agreed to replace.

use std::ops::Range;

use kingfisher_domain::game_tree::GameTree;
use kingfisher_domain::parse_pgn::{parse_game, split_games};

/// The number of games currently in `text`.
pub(super) fn game_count(text: &str) -> usize {
    split_games(text).len()
}

/// The game another program rewrote, now that its old text is gone.
///
/// The only game of a file is always meant. Among several games it is the one at the remembered
/// `index`, and only when it still names the same players and event; anything else could destroy a
/// game nobody was asked about.
pub(super) fn rewritten_game(text: &str, index: usize, pgn: &str) -> Option<(usize, Range<usize>)> {
    let ranges = split_games(text);
    if let [only] = ranges.as_slice() {
        return Some((0, only.clone()));
    }
    let range = ranges.get(index)?.clone();
    let current = parse_game(text.get(range.clone())?).tree;
    names_same_game(&current, &parse_game(pgn).tree).then_some((index, range))
}

fn names_same_game(current: &GameTree, ours: &GameTree) -> bool {
    let has_players = ["White", "Black"]
        .iter()
        .any(|name| !matches!(tag(ours, name), "" | "?"));
    has_players
        && ["White", "Black", "Event", "Site", "Date", "Round"]
            .iter()
            .all(|name| tag(current, name) == tag(ours, name))
}

fn tag<'a>(tree: &'a GameTree, name: &str) -> &'a str {
    tree.tags()
        .iter()
        .find(|tag| tag.name == name)
        .map_or("", |tag| tag.value.as_str())
}
