use crate::game_tree::{GameTree, NodeId, StartPosition, Step, Tag};
use crate::parse_pgn::parse_game;

use super::*;

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn truth(value: bool) {
    assert!(value);
}

#[test]
fn formatter_handles_missing_root_and_missing_children() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let missing = NodeId(99);
    tree.nodes.get_mut(&root).unwrap().children.push(missing);
    let written = format_pgn(&tree, PgnOptions::default());
    truth(written.ends_with('*'));
    tree.nodes.remove(&root);
    let written = format_pgn(&tree, PgnOptions::default());
    truth(written.ends_with('*'));
}

#[test]
fn move_token_uses_start_position_for_missing_parent() {
    let tree = GameTree::new(StartPosition::standard());
    same(move_token(&tree, Step::Null, None, false), "1. --");
    same(move_token(&tree, Step::Null, None, true), "1. --");
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 7";
    let tree = GameTree::new(StartPosition::from_fen(fen).unwrap());
    same(move_token(&tree, Step::Null, None, true), "7... --");
    same(move_token(&tree, Step::Null, None, false), "--");
}

#[test]
fn write_unread_handles_percent_lines_and_inline_text() {
    let mut writer = TokenWriter::new();
    write_unread(&mut writer, "");
    same(writer.text(), "");
    write_unread(&mut writer, "abc");
    same(writer.text(), "abc");
    write_unread(&mut writer, "more");
    same(writer.into_string(), "abc more");
    let mut writer = TokenWriter::new();
    writer.token("x");
    write_unread(&mut writer, "% line\n");
    same(writer.into_string(), "x\n% line\n");
}

#[test]
fn format_pgn_writes_unread_and_variations_with_options() {
    let parsed = parse_game("1. e4 (1. d4 d5) e5 *");
    let tree = parsed.tree;
    let text = format_pgn(&tree, PgnOptions::default());
    truth(text.contains("(1. d4 d5)"));
    let no_var = format_pgn(
        &tree,
        PgnOptions {
            variations: false,
            ..PgnOptions::default()
        },
    );
    truth(!no_var.contains("(1. d4 d5)"));
    let with_unread = parse_game("1. e4 e5 (1... c5 2. Qh5 Ke7) *").tree;
    let text = format_pgn(&with_unread, PgnOptions::default());
    truth(text.contains("Ke7"));
}

#[test]
fn format_pgn_writes_leading_escape_and_empty_tree() {
    let parsed = parse_game("% escape\n1. e4 *");
    let text = format_pgn(&parsed.tree, PgnOptions::default());
    truth(text.starts_with("% escape\n"));
    let mut tree = GameTree::new(StartPosition::standard());
    tree.tags.push(Tag::new("Event", "x"));
    tree.outcome = crate::game_tree::Outcome::WhiteWins;
    let text = format_pgn(&tree, PgnOptions::default());
    truth(text.contains("[Event \"x\"]"));
    truth(text.ends_with("1-0"));
}

#[test]
fn format_pgn_handles_null_and_black_line_start() {
    let parsed = parse_game(
        "[FEN \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 7\"]\n\n7... -- *",
    );
    let tree = parsed.tree;
    let text = format_pgn(&tree, PgnOptions::default());
    truth(text.contains("7... --"));
}
