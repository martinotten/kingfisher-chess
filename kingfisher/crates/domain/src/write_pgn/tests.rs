use super::*;
use crate::game_tree::{GameTree, StartPosition};

#[test]
fn writes_empty_tree() {
    let tree = GameTree::new(StartPosition::standard());
    assert_eq!(write_pgn(&tree, PgnOptions::default()), "*");
}
