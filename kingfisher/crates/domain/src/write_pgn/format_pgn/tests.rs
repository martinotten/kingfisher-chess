use crate::game_tree::{GameTree, NodeId, StartPosition, Step, Tag};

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

fn play(tree: &mut GameTree, parent: NodeId, uci: &[u8]) -> NodeId {
    let position = tree.node(parent).unwrap().position().clone();
    let mv = shakmaty::uci::UciMove::from_ascii(uci)
        .unwrap()
        .to_move(&position)
        .unwrap();
    tree.add_step(parent, Step::Move(mv)).unwrap()
}

#[test]
fn format_pgn_writes_unread_and_variations_with_options() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    let e4 = play(&mut tree, root, b"e2e4");
    let d4 = play(&mut tree, root, b"d2d4");
    let _e5 = play(&mut tree, e4, b"e7e5");
    let _d5 = play(&mut tree, d4, b"d7d5");
    tree.node_mut(_e5).unwrap().unread = "Ke7".into();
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
    truth(text.contains("Ke7"));
}

#[test]
fn format_pgn_writes_leading_escape_and_empty_tree() {
    let mut tree = GameTree::new(StartPosition::standard());
    let root = tree.root();
    tree.node_mut(root).unwrap().unread = "% escape\n".into();
    let _e4 = play(&mut tree, root, b"e2e4");
    let text = format_pgn(&tree, PgnOptions::default());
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
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 7";
    let mut tree = GameTree::new(StartPosition::from_fen(fen).unwrap());
    let root = tree.root();
    tree.add_step(root, Step::Null).unwrap();
    let text = format_pgn(&tree, PgnOptions::default());
    truth(text.contains("7... --"));
}

#[test]
fn a_move_of_black_has_its_number_after_every_interruption() {
    let written =
        |source: &str, options| format_pgn(&crate::parse_pgn::parse_game(source).tree, options);
    for text in [
        "1. e4 e5 2. Nf3 Nc6 *",
        "1. e4 {best} 1... e5 2. Nf3 *",
        "1. d4 (1. e4 e5) 1... d5 (1... Nf6 2. c4) 2. c4 e6 *",
        "1. e4 $1 e5 *",
        "1. e4 {[%clk 0:01:00]} 1... e5 {[%clk 0:01:00]} 2. Nf3 *",
    ] {
        same(written(text, PgnOptions::default()), text);
    }
    let bare = PgnOptions {
        comments: false,
        variations: false,
        ..PgnOptions::default()
    };
    same(
        written("1. e4 {best} (1. d4) 1... e5 *", bare),
        "1. e4 e5 *",
    );
}
