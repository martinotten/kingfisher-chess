//! Deep and large trees must work without recursion or whole-tree scans.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use kingfisher_domain::edit_tree::{Edit, Editor};
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, StartPosition, Step};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::{Position, uci::UciMove};

fn cycle_pgn(plies: usize) -> String {
    let moves = ["Nf3", "Nf6", "Ng1", "Ng8"];
    let mut pgn = String::new();
    for ply in 0..plies {
        if ply % 4 == 0 {
            pgn.push_str(&(ply / 4 + 1).to_string());
            pgn.push_str(". ");
        }
        pgn.push_str(moves[ply % 4]);
        pgn.push(' ');
    }
    pgn.push('*');
    pgn
}

#[test]
fn fifty_thousand_ply_line_parses_writes_and_reparses() {
    let pgn = cycle_pgn(50_000);
    let parsed = parse_game(&pgn);
    assert!(parsed.notes.is_empty());
    assert_eq!(parsed.tree.main_line().count(), 50_001);
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    let reparsed = parse_game(&written);
    assert!(reparsed.notes.is_empty());
    assert_eq!(reparsed.tree, parsed.tree);
}

#[test]
fn one_hundred_thousand_nodes_parse_and_edit_quickly() {
    let pgn = cycle_pgn(100_000);
    let parsed = parse_game(&pgn);
    assert!(parsed.notes.is_empty());
    let last = parsed.tree.main_line().last().unwrap();
    assert_eq!(parsed.tree.depth(last), Some(100_000));
    let mut editor = Editor::new(parsed.tree);
    editor.select(last);
    let applied = editor
        .apply(Edit::SetComment {
            node: last,
            text: "deep".into(),
        })
        .unwrap();
    assert!(applied.changed);
    editor
        .apply(Edit::ToggleGlyph {
            node: last,
            glyph: Glyph(1),
        })
        .unwrap();
    assert!(editor.undo());
    assert!(editor.undo());
    assert_eq!(
        editor.tree().node(last).unwrap().comments(),
        [] as [String; 0]
    );
    let _ = pgn;
}

#[test]
fn deeply_nested_variations_parse_and_write_without_overflow() {
    let depth = 50_000;
    let mut pgn = String::with_capacity(depth * 10);
    pgn.push_str("1. e4 ");
    for _ in 0..depth {
        pgn.push_str("(1. e4 ");
    }
    pgn.push('*');
    for _ in 0..depth {
        pgn.push(')');
    }
    let parsed = parse_game(&pgn);
    assert!(parsed.notes.is_empty());
    let root = parsed.tree.root();
    assert_eq!(parsed.tree.children(root).unwrap().len(), depth + 1);
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    assert!(written.contains("(1. e4)"));
}

#[test]
fn deeply_nested_alternative_tree_does_not_overflow_on_write() {
    let depth = 50_000;
    let mut tree = GameTree::new(StartPosition::standard());
    let mut parent = tree.root();
    for _ in 0..depth {
        let position = tree.node(parent).unwrap().position().clone();
        let move_text = if position.turn() == shakmaty::Color::White {
            "g1f3"
        } else {
            "g8f6"
        };
        let mv = UciMove::from_ascii(move_text.as_bytes())
            .unwrap()
            .to_move(&position)
            .unwrap();
        tree.add_step(parent, Step::Move(mv)).unwrap();
        parent = tree.add_step(parent, Step::Null).unwrap();
    }
    assert_eq!(tree.descendants(tree.root()).unwrap().count(), depth * 2);
    let written = write_pgn(&tree, PgnOptions::default());
    assert!(written.contains("("));
    assert_eq!(tree.depth(parent), Some(depth));
}

#[test]
fn removing_and_restoring_a_large_branch_keeps_ids() {
    let pgn = cycle_pgn(1000);
    let mut tree = parse_game(&pgn).tree;
    let root = tree.root();
    let main = tree.children(root).unwrap()[0];
    let branch = tree.remove(main).unwrap();
    assert_eq!(branch.len(), 1000);
    let restored = tree.restore(branch).unwrap();
    assert_eq!(restored, main);
    assert_eq!(tree.depth(tree.main_line().last().unwrap()), Some(1000));
    let _ = NodeId::root();
}

#[test]
fn deleting_a_forty_thousand_ply_branch_can_be_undone() {
    let tree = parse_game(&cycle_pgn(40_000)).tree;
    let mut editor = Editor::new(tree);
    let root = editor.tree().root();
    let branch_root = editor.tree().children(root).unwrap()[0];
    editor.apply(Edit::Delete(branch_root)).unwrap();
    assert!(editor.tree().node(branch_root).is_none());
    assert!(editor.undo());
    assert!(editor.tree().node(branch_root).is_some());
    assert_eq!(editor.tree().main_line().count(), 40_001);
    let _ = PgnOptions::default();
}
