//! Behaviour tests for the editor, undo/redo, selection and all edit commands.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use std::collections::HashSet;

use kingfisher_domain::edit_tree::{Edit, EditError, Editor, Shape, ShapeBrush};
use kingfisher_domain::game_tree::{
    GameTree, Glyph, NodeId, Outcome, StartPosition, Step, TreeError,
};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::Square;

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn truth(value: bool) {
    assert!(value);
}

fn tree_of(pgn: &str) -> GameTree {
    parse_game(pgn).tree
}

fn detached_id() -> NodeId {
    let mut tree = tree_of("1. e4 e5 *");
    let id = node_named(&tree, "e5");
    let _removed = tree.remove(id);
    id
}

fn node_named(tree: &GameTree, san: &str) -> NodeId {
    for id in tree.descendants(tree.root()).unwrap() {
        let node = tree.node(id).unwrap();
        if let Some(Step::Move(mv)) = node.step() {
            let parent = tree.node(node.parent().unwrap()).unwrap();
            if shakmaty::san::SanPlus::from_move(parent.position().clone(), mv).to_string() == san {
                return id;
            }
        }
    }
    panic!("missing node {san}");
}

fn square(name: &str) -> Square {
    Square::from_ascii(name.as_bytes()).unwrap()
}

#[test]
fn editor_selection_and_revision_basics() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    same(editor.selected(), editor.tree().root());
    let initial = editor.revision();
    let before = editor.tree().clone();
    let unknown = detached_id();
    truth(!editor.select(unknown));
    truth(editor.select(editor.tree().root()));
    same(editor.revision(), initial);
    same(editor.tree(), &before);
    same(initial.to_string(), initial.get().to_string());
    let tree = editor.into_tree();
    same(tree, before);
}

#[test]
fn play_creates_selects_and_undo_keeps_same_ids() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let initial_rev = editor.revision();
    let root = editor.tree().root();
    let applied = editor
        .apply(Edit::Play {
            step: Step::Null,
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        })
        .unwrap();
    truth(applied.changed);
    let null = applied.created.unwrap();
    same(editor.selected(), null);
    let revision_one = editor.revision();
    truth(revision_one > initial_rev);
    let tree_after = editor.tree().clone();
    truth(editor.undo());
    same(editor.tree().node(null), None);
    same(editor.selected(), root);
    same(editor.revision().get(), 0);
    truth(editor.redo());
    same(editor.tree(), &tree_after);
    same(editor.selected(), null);
    same(editor.revision(), revision_one);
    editor.select(root);
    let again = editor
        .apply(Edit::Play {
            step: Step::Null,
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        })
        .unwrap();
    truth(!again.changed);
    same(again.created, None);
    same(editor.selected(), null);
}

#[test]
fn failed_edits_leave_tree_selection_and_revision_unchanged() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let before_tree = editor.tree().clone();
    let before_rev = editor.revision();
    let unknown = detached_id();
    for edit in [
        Edit::Delete(unknown),
        Edit::SetComment {
            node: unknown,
            text: "x".into(),
        },
        Edit::Promote(editor.tree().root()),
        Edit::Delete(editor.tree().root()),
        Edit::SetTag {
            name: "Bad Name".into(),
            value: "x".into(),
        },
        Edit::SetTag {
            name: "Result".into(),
            value: "2-0".into(),
        },
        Edit::MakeMain(unknown),
        Edit::SetShapes {
            node: unknown,
            shapes: vec![],
        },
    ] {
        truth(editor.apply(edit).is_err());
        same(editor.tree(), &before_tree);
        same(editor.selected(), e4);
        same(editor.revision(), before_rev);
    }
}

#[test]
fn edit_errors_display() {
    let unknown = detached_id();
    same(
        EditError::UnknownNode(unknown).to_string(),
        format!("unknown node {unknown}"),
    );
    same(
        EditError::RootNotRemovable.to_string(),
        "the root cannot be removed",
    );
    same(
        EditError::InvalidChildren.to_string(),
        "invalid child order",
    );
    same(
        EditError::InvalidTagName("x".into()).to_string(),
        "invalid tag name: x",
    );
    same(
        EditError::InvalidTagValue("x".into()).to_string(),
        "invalid tag value: x",
    );
    let converted: EditError = TreeError::RootNotRemovable.into();
    truth(converted.to_string().contains("root"));
}

#[test]
fn apply_all_is_atomic_and_one_undo_step() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let before = editor.tree().clone();
    let before_rev = editor.revision();
    let unknown = detached_id();
    let edits = vec![
        Edit::SetComment {
            node: e4,
            text: "note".into(),
        },
        Edit::Delete(unknown),
    ];
    same(
        editor.apply_all(edits),
        Err(EditError::UnknownNode(unknown)),
    );
    same(editor.tree(), &before);
    same(editor.revision(), before_rev);
    same(editor.selected(), e4);
    let edits = vec![
        Edit::SetComment {
            node: e4,
            text: "note".into(),
        },
        Edit::ToggleGlyph {
            node: e4,
            glyph: Glyph(1),
        },
    ];
    let applied = editor.apply_all(edits).unwrap();
    truth(applied.changed);
    let after_rev = editor.revision();
    truth(after_rev > before_rev);
    truth(editor.undo());
    same(editor.tree(), &before);
    same(editor.revision(), before_rev);
    truth(editor.redo());
    same(editor.revision(), after_rev);
    same(editor.tree().node(e4).unwrap().comments(), ["note"]);
    same(editor.tree().node(e4).unwrap().glyphs(), [Glyph(1)]);
    truth(!editor.apply_all(Vec::new()).unwrap().changed);
    truth(editor.select(e4));
}

#[test]
fn apply_all_rolls_back_a_failed_second_stage() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let before = editor.tree().clone();
    let before_rev = editor.revision();
    let start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    let unknown = detached_id();
    let edits = vec![
        Edit::ReplaceStart(start),
        Edit::SetComment {
            node: unknown,
            text: "x".into(),
        },
    ];
    truth(editor.apply_all(edits).is_err());
    same(editor.tree(), &before);
    same(editor.selected(), e4);
    same(editor.revision(), before_rev);
}

#[test]
fn comment_merging_happens_only_when_requested() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let initial = editor.revision();
    let e4 = node_named(editor.tree(), "e4");
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "a".into(),
        })
        .unwrap();
    let rev_a = editor.revision();
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "ab".into(),
        })
        .unwrap();
    let rev_b = editor.revision();
    truth(rev_b > rev_a);
    truth(editor.undo());
    same(editor.revision(), initial);
    truth(editor.tree().node(e4).unwrap().comments().is_empty());
    truth(!editor.undo());
    truth(editor.redo());
    same(editor.tree().node(e4).unwrap().comments(), ["ab"]);
    same(editor.revision(), rev_b);
}

#[test]
fn normal_comment_edits_and_selection_break_merging() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: "a".into(),
        })
        .unwrap();
    let rev_a = editor.revision();
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "ab".into(),
        })
        .unwrap();
    truth(editor.undo());
    same(editor.revision(), rev_a);
    same(editor.tree().node(e4).unwrap().comments(), ["a"]);
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "ab".into(),
        })
        .unwrap();
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "abc".into(),
        })
        .unwrap();
    editor.select(editor.tree().root());
    editor
        .apply_merged(Edit::SetComment {
            node: e4,
            text: "abcd".into(),
        })
        .unwrap();
    truth(editor.undo());
    same(editor.tree().node(e4).unwrap().comments(), ["abc"]);
    truth(editor.undo());
    same(editor.revision(), rev_a);
}

#[test]
fn comment_edits_preserve_markup() {
    let mut editor = Editor::new(tree_of("1. e4 {[%eval 0.5] [%clk 0:01:00] old} *"));
    let e4 = node_named(editor.tree(), "e4");
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: "new".into(),
        })
        .unwrap();
    same(
        editor.tree().node(e4).unwrap().comments(),
        ["[%eval 0.5] [%clk 0:01:00] new"],
    );
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: String::new(),
        })
        .unwrap();
    same(
        editor.tree().node(e4).unwrap().comments(),
        ["[%eval 0.5] [%clk 0:01:00]"],
    );
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: "[%clk 0:02:00] rewritten".into(),
        })
        .unwrap();
    same(
        editor.tree().node(e4).unwrap().comments(),
        ["[%clk 0:02:00] rewritten"],
    );
    truth(
        !editor
            .apply(Edit::SetComment {
                node: e4,
                text: "[%clk 0:02:00] rewritten".into(),
            })
            .unwrap()
            .changed,
    );
    let mut plain = Editor::new(tree_of("1. e4 {old} *"));
    let plain_e4 = node_named(plain.tree(), "e4");
    plain
        .apply(Edit::SetComment {
            node: plain_e4,
            text: String::new(),
        })
        .unwrap();
    truth(plain.tree().node(plain_e4).unwrap().comments().is_empty());
}

#[test]
fn glyph_toggle_follows_annotation_groups_and_sorts() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    let toggle = |editor: &mut Editor, n: u8| {
        editor
            .apply(Edit::ToggleGlyph {
                node: e4,
                glyph: Glyph(n),
            })
            .unwrap();
    };
    toggle(&mut editor, 1);
    same(editor.tree().node(e4).unwrap().glyphs(), [Glyph(1)]);
    toggle(&mut editor, 6);
    same(editor.tree().node(e4).unwrap().glyphs(), [Glyph(6)]);
    toggle(&mut editor, 3);
    toggle(&mut editor, 3);
    truth(editor.tree().node(e4).unwrap().glyphs().is_empty());
    toggle(&mut editor, 99);
    toggle(&mut editor, 16);
    same(
        editor.tree().node(e4).unwrap().glyphs(),
        [Glyph(16), Glyph(99)],
    );
    toggle(&mut editor, 18);
    same(
        editor.tree().node(e4).unwrap().glyphs(),
        [Glyph(18), Glyph(99)],
    );
    toggle(&mut editor, 10);
    same(
        editor.tree().node(e4).unwrap().glyphs(),
        [Glyph(10), Glyph(99)],
    );
}

#[test]
fn shapes_replace_and_round_trip() {
    let tree = tree_of("1. e4 {plan [%csl Ra1] [%cal Gb1c3] [%clk 0:01:00]} *");
    let e4 = node_named(&tree, "e4");
    let mut editor = Editor::new(tree);
    let shapes = sample_shapes();
    editor
        .apply(Edit::SetShapes {
            node: e4,
            shapes: shapes.clone(),
        })
        .unwrap();
    let comments = editor.tree().node(e4).unwrap().comments();
    truth(comments.iter().any(|c| c.contains("[%csl Ra1]")));
    truth(comments.iter().any(|c| c.contains("[%cal Bh1h8]")));
    truth(!comments.iter().any(|c| c.contains("Gb1c3")));
    let rev = editor.revision();
    let unchanged = editor.apply(Edit::SetShapes { node: e4, shapes }).unwrap();
    truth(!unchanged.changed);
    same(editor.revision(), rev);
    let written = write_pgn(editor.tree(), PgnOptions::default());
    same(&parse_game(&written).tree, editor.tree());
}

#[test]
fn shapes_clear_and_brush_codes() {
    let tree = tree_of("1. e4 {plan [%csl Ra1] [%cal Gb1c3] [%clk 0:01:00]} *");
    let e4 = node_named(&tree, "e4");
    let mut editor = Editor::new(tree);
    let shapes = sample_shapes();
    editor.apply(Edit::SetShapes { node: e4, shapes }).unwrap();
    editor
        .apply(Edit::SetShapes {
            node: e4,
            shapes: Vec::new(),
        })
        .unwrap();
    let comments = editor.tree().node(e4).unwrap().comments();
    truth(
        !comments
            .iter()
            .any(|c| c.contains("[%csl") || c.contains("[%cal")),
    );
    truth(comments.iter().any(|c| c.contains("plan")));
    same(ShapeBrush::Green.code(), 'G');
    same(ShapeBrush::Red.code(), 'R');
    same(ShapeBrush::Yellow.code(), 'Y');
    same(ShapeBrush::Blue.code(), 'B');
    same(ShapeBrush::from_code('R'), Some(ShapeBrush::Red));
    same(ShapeBrush::from_code('G'), Some(ShapeBrush::Green));
    same(ShapeBrush::from_code('x'), None);
}

fn sample_shapes() -> Vec<Shape> {
    vec![
        Shape {
            from: square("a1"),
            to: None,
            brush: ShapeBrush::Red,
        },
        Shape {
            from: square("h1"),
            to: Some(square("h8")),
            brush: ShapeBrush::Blue,
        },
    ]
}

#[test]
fn promote_and_make_main_move_branches_and_comments() {
    let tree = tree_of("1. e4 ({alt} 1. d4 1... d5 ({reply} 1... Nf6)) e5 *");
    let mut editor = Editor::new(tree);
    let d4 = node_named(editor.tree(), "d4");
    let nf6 = node_named(editor.tree(), "Nf6");
    same(editor.tree().node(d4).unwrap().starting_comments(), ["alt"]);
    same(
        editor.tree().node(nf6).unwrap().starting_comments(),
        ["reply"],
    );
    editor.apply(Edit::MakeMain(nf6)).unwrap();
    same(editor.tree().children(editor.tree().root()).unwrap()[0], d4);
    same(
        editor.tree().node(d4).unwrap().starting_comments(),
        [] as [String; 0],
    );
    same(editor.tree().node(d4).unwrap().comments(), ["alt"]);
    same(editor.tree().children(d4).unwrap()[0], nf6);
    same(editor.tree().node(nf6).unwrap().comments(), ["reply"]);
    truth(editor.undo());
    same(editor.tree().node(d4).unwrap().starting_comments(), ["alt"]);
    same(
        editor.tree().node(nf6).unwrap().starting_comments(),
        ["reply"],
    );
    editor.apply(Edit::Promote(d4)).unwrap();
    same(editor.tree().children(editor.tree().root()).unwrap()[0], d4);
    same(editor.tree().node(d4).unwrap().comments(), ["alt"]);
    let before = editor.tree().clone();
    truth(!editor.apply(Edit::Promote(d4)).unwrap().changed);
    same(editor.tree(), &before);
}

#[test]
fn tag_edits_insert_update_and_remove() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    set_tag(&mut editor, "Event", "Cup");
    let rev = editor.revision();
    editor
        .apply(Edit::SetTag {
            name: "Event".into(),
            value: "Cup".into(),
        })
        .unwrap();
    same(editor.revision(), rev);
    truth(
        !editor
            .apply(Edit::SetTag {
                name: "Event".into(),
                value: "Cup".into(),
            })
            .unwrap()
            .changed,
    );
    set_tag(&mut editor, "Event", "Final");
    set_tag(&mut editor, "Custom", "x");
    set_tag(&mut editor, "Custom", "");
    truth(!editor.tree().tags().iter().any(|tag| tag.name == "Custom"));
    set_tag(&mut editor, "Custom-Tag_1", "ok");
    set_tag(&mut editor, "A+B#C=D:E_", "ok");
    for bad in ["", "1A", "A B", "A!", "A\"B"] {
        assert!(
            editor
                .apply(Edit::SetTag {
                    name: bad.into(),
                    value: "x".into()
                })
                .is_err()
        );
    }
    let rev = editor.revision();
    assert!(
        !editor
            .apply(Edit::RemoveTag {
                name: "Missing".into()
            })
            .unwrap()
            .changed
    );
    same(editor.revision(), rev);
}

#[test]
fn outcome_edits_keep_the_result_tag_in_sync() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    set_tag(&mut editor, "Result", "1-0");
    same(editor.tree().outcome(), Outcome::WhiteWins);
    editor.apply(Edit::SetOutcome(Outcome::Draw)).unwrap();
    same(editor.tree().outcome(), Outcome::Draw);
    same(result_values(editor.tree()), vec!["1/2-1/2"]);
    editor
        .apply(Edit::RemoveTag {
            name: "Result".into(),
        })
        .unwrap();
    same(editor.tree().outcome(), Outcome::Draw);
    truth(!editor.tree().tags().iter().any(|tag| tag.name == "Result"));
    editor.apply(Edit::SetOutcome(Outcome::BlackWins)).unwrap();
    same(result_values(editor.tree()), vec!["0-1"]);
    let pgn = write_pgn(editor.tree(), PgnOptions::default());
    same(&parse_game(&pgn).tree, editor.tree());
}

fn set_tag(editor: &mut Editor, name: &str, value: &str) {
    editor
        .apply(Edit::SetTag {
            name: name.into(),
            value: value.into(),
        })
        .unwrap();
}

fn result_values(tree: &GameTree) -> Vec<&str> {
    tree.tags()
        .iter()
        .filter(|tag| tag.name == "Result")
        .map(|tag| tag.value.as_str())
        .collect()
}

#[test]
fn replace_start_clears_and_undo_restores_ids_and_tags() {
    let mut editor = Editor::new(tree_of("1. e4 e5 *"));
    let e5 = node_named(editor.tree(), "e5");
    editor.select(e5);
    let before = editor.tree().clone();
    let before_rev = editor.revision();
    let start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    editor.apply(Edit::ReplaceStart(start)).unwrap();
    same(editor.selected(), editor.tree().root());
    truth(
        editor
            .tree()
            .children(editor.tree().root())
            .unwrap()
            .is_empty(),
    );
    truth(editor.tree().tags().iter().any(|tag| tag.name == "FEN"));
    let rev = editor.revision();
    truth(editor.undo());
    same(editor.tree(), &before);
    same(editor.selected(), e5);
    same(editor.tree().node(e5).is_some(), true);
    same(editor.revision(), before_rev);
    truth(editor.redo());
    same(editor.revision(), rev);
    truth(editor.tree().tags().iter().any(|tag| tag.name == "FEN"));
}

#[test]
fn replace_start_with_standard_removes_setup_tags_and_round_trips() {
    let tree = tree_of(
        "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/4K3/7k w - - 0 1\"]\n\n1. Ke2 *",
    );
    let mut editor = Editor::new(tree);
    editor
        .apply(Edit::ReplaceStart(StartPosition::standard()))
        .unwrap();
    truth(
        !editor
            .tree()
            .tags()
            .iter()
            .any(|tag| matches!(tag.name.as_str(), "FEN" | "SetUp" | "Variant")),
    );
    let written = write_pgn(editor.tree(), PgnOptions::default());
    truth(!written.contains("[FEN"));
    same(&parse_game(&written).tree, editor.tree());
}

#[test]
fn replace_start_omits_variant_when_fen_detects_chess960() {
    let tree = tree_of("1. e4 *");
    let mut editor = Editor::new(tree);
    let start = StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
        .unwrap();
    editor.apply(Edit::ReplaceStart(start)).unwrap();
    let tags = editor.tree().tags();
    assert!(
        !tags
            .iter()
            .any(|tag| tag.name == "Variant" && tag.value == "Chess960")
    );
    assert!(tags.iter().any(|tag| tag.name == "FEN"));
    let written = write_pgn(editor.tree(), PgnOptions::default());
    assert_eq!(parse_game(&written).tree, *editor.tree());
}

#[test]
fn attach_accepts_an_end_slot() {
    let mut tree = tree_of("1. e4 (1. d4) *");
    let root = tree.root();
    let d4 = node_named(&tree, "d4");
    let branch = tree.remove(d4).unwrap();
    let mut editor = Editor::new(tree);
    editor
        .apply(Edit::Attach {
            parent: root,
            slot: 1,
            branch,
        })
        .unwrap();
    same(editor.tree().node(d4).unwrap().parent(), Some(root));
}

#[test]
fn attach_restores_a_removed_branch_and_rejects_bad_positions() {
    let mut tree = tree_of("1. e4 e5 *");
    let e4 = node_named(&tree, "e4");
    let e5 = node_named(&tree, "e5");
    let branch = tree.remove(e5).unwrap();
    let mut editor = Editor::new(tree);
    editor
        .apply(Edit::Attach {
            parent: e4,
            slot: 0,
            branch,
        })
        .unwrap();
    same(editor.tree().node(e5).unwrap().parent(), Some(e4));
    truth(editor.undo());
    truth(editor.tree().node(e5).is_none());
    truth(editor.redo());
    same(editor.tree().node(e5).unwrap().parent(), Some(e4));
    let mut other = tree_of("1. d4 d5 *");
    let d5 = node_named(&other, "d5");
    let foreign = other.remove(d5).unwrap();
    let mut plain = Editor::new(tree_of("1. e4 *"));
    let plain_e4 = node_named(plain.tree(), "e4");
    let before = plain.tree().clone();
    let before_rev = plain.revision();
    let result = plain.apply(Edit::Attach {
        parent: plain_e4,
        slot: 0,
        branch: foreign,
    });
    truth(matches!(
        result,
        Err(EditError::Tree(TreeError::IncompatiblePosition))
    ));
    same(plain.tree(), &before);
    same(plain.revision(), before_rev);
}

#[test]
fn selection_moves_to_parent_on_delete_and_undo_restores_it() {
    let mut editor = Editor::new(tree_of("1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *"));
    let c5 = node_named(editor.tree(), "c5");
    let nested_nf3 = editor.tree().children(c5).unwrap()[0];
    editor.select(nested_nf3);
    editor.apply(Edit::Delete(nested_nf3)).unwrap();
    same(editor.selected(), c5);
    truth(editor.tree().node(nested_nf3).is_none());
    truth(editor.undo());
    same(editor.selected(), nested_nf3);
    truth(editor.tree().node(nested_nf3).is_some());
    truth(editor.redo());
    same(editor.selected(), c5);
    truth(editor.tree().node(nested_nf3).is_none());
}

#[test]
fn new_edit_after_undo_gets_a_never_used_revision_and_clears_redo() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    let mut seen = HashSet::new();
    seen.insert(editor.revision());
    for n in 1..=3u8 {
        editor
            .apply(Edit::ToggleGlyph {
                node: e4,
                glyph: Glyph(n),
            })
            .unwrap();
        truth(seen.insert(editor.revision()));
    }
    let max_seen = *seen.iter().max().unwrap();
    truth(editor.undo());
    truth(editor.undo());
    let restored = editor.revision();
    editor
        .apply(Edit::ToggleGlyph {
            node: e4,
            glyph: Glyph(9),
        })
        .unwrap();
    let fresh = editor.revision();
    truth(fresh > max_seen);
    truth(!seen.contains(&fresh));
    truth(!editor.redo());
    truth(editor.undo());
    same(editor.revision(), restored);
}

#[test]
fn delete_while_selecting_other_subtree_keeps_selection() {
    let mut editor = Editor::new(tree_of("1. e4 (1. d4 d5) 1... e5 *"));
    let e4 = node_named(editor.tree(), "e4");
    let d4 = node_named(editor.tree(), "d4");
    editor.select(e4);
    editor.apply(Edit::Delete(d4)).unwrap();
    same(editor.selected(), e4);
}

#[test]
fn undo_history_drops_oldest_beyond_step_limit() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    for index in 0..520u32 {
        editor
            .apply(Edit::SetTag {
                name: "Custom".into(),
                value: index.to_string(),
            })
            .unwrap();
    }
    let mut undos = 0u32;
    while editor.undo() {
        undos += 1;
    }
    same(undos, 500);
    let value = editor
        .tree()
        .tags()
        .iter()
        .find(|t| t.name == "Custom")
        .unwrap()
        .value
        .clone();
    same(value, "19");
}

#[test]
fn undo_history_keeps_newest_entry_past_byte_limit() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let e4 = node_named(editor.tree(), "e4");
    let huge_len = 65 * 1024 * 1024;
    let huge = "x".repeat(huge_len);
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: huge,
        })
        .unwrap();
    editor
        .apply(Edit::SetComment {
            node: e4,
            text: "small".into(),
        })
        .unwrap();
    truth(editor.undo());
    same(
        editor.tree().node(e4).unwrap().comments()[0].len(),
        huge_len,
    );
    truth(!editor.undo());
    same(
        editor.tree().node(e4).unwrap().comments()[0].len(),
        huge_len,
    );
}

#[test]
fn apply_all_can_replace_start_and_play_in_one_step() {
    let mut editor = Editor::new(tree_of("1. e4 *"));
    let before = editor.tree().clone();
    let before_rev = editor.revision();
    let start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    let mv = shakmaty::uci::UciMove::from_ascii(b"e2f2")
        .unwrap()
        .to_move(start.position())
        .unwrap();
    let applied = editor
        .apply_all(vec![
            Edit::ReplaceStart(start),
            Edit::Play {
                step: Step::Move(mv),
                place: kingfisher_domain::edit_tree::PlayPlace::Variation,
            },
            Edit::SetComment {
                node: NodeId::root(),
                text: "new root".into(),
            },
        ])
        .unwrap();
    truth(applied.changed);
    same(
        editor.tree().children(editor.tree().root()).unwrap().len(),
        1,
    );
    same(
        editor.tree().node(editor.tree().root()).unwrap().comments(),
        ["new root"],
    );
    truth(editor.undo());
    same(editor.tree(), &before);
    same(editor.revision(), before_rev);
    truth(editor.redo());
    same(
        editor.tree().children(editor.tree().root()).unwrap().len(),
        1,
    );
}

#[test]
fn editing_after_unread_moves_text_into_a_comment_and_undo_restores_it() {
    let tree = tree_of("1. e4 Xx5 2. d4 *");
    let e4 = node_named(&tree, "e4");
    same(tree.node(e4).unwrap().unread(), "Xx5 2. d4");
    let before = tree.clone();
    let mut editor = Editor::new(tree);
    editor.select(e4);
    let position = editor.tree().node(e4).unwrap().position().clone();
    let mv = shakmaty::uci::UciMove::from_ascii(b"a7a6")
        .unwrap()
        .to_move(&position)
        .unwrap();
    let applied = editor
        .apply(Edit::Play {
            step: Step::Move(mv),
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        })
        .unwrap();
    truth(applied.changed);
    let a6 = applied.created.unwrap();
    same(editor.tree().children(e4).unwrap(), [a6]);
    same(editor.tree().node(e4).unwrap().unread(), "");
    same(editor.tree().node(e4).unwrap().comments(), ["Xx5 2. d4"]);
    let written = write_pgn(editor.tree(), PgnOptions::default());
    let reparsed = parse_game(&written);
    truth(reparsed.notes.is_empty());
    same(&reparsed.tree, editor.tree());
    truth(editor.undo());
    same(editor.tree(), &before);
    truth(editor.redo());
    same(editor.tree().node(e4).unwrap().comments(), ["Xx5 2. d4"]);
}

#[test]
fn attaching_after_unread_moves_text_into_a_comment_and_undo_restores_it() {
    let mut source = tree_of("1. e4 a6 *");
    let a6 = node_named(&source, "a6");
    let branch = source.remove(a6).unwrap();
    let mut editor = Editor::new(tree_of("1. e4 Xx5 2. d4 *"));
    let e4 = node_named(editor.tree(), "e4");
    let before = editor.tree().clone();
    editor
        .apply(Edit::Attach {
            parent: e4,
            slot: 0,
            branch,
        })
        .unwrap();
    same(editor.tree().node(e4).unwrap().unread(), "");
    same(editor.tree().node(e4).unwrap().comments(), ["Xx5 2. d4"]);
    same(editor.tree().children(e4).unwrap().len(), 1);
    truth(editor.undo());
    same(editor.tree(), &before);
    truth(editor.redo());
    same(editor.tree().node(e4).unwrap().comments(), ["Xx5 2. d4"]);
}

#[test]
fn game_tree_enforces_the_unread_child_invariant_directly() {
    let mut tree = tree_of("1. e4 Xx5 2. d4 *");
    let e4 = node_named(&tree, "e4");
    let position = tree.node(e4).unwrap().position().clone();
    let mv = shakmaty::uci::UciMove::from_ascii(b"a7a6")
        .unwrap()
        .to_move(&position)
        .unwrap();
    tree.add_step(e4, Step::Move(mv)).unwrap();
    same(tree.node(e4).unwrap().unread(), "");
    same(tree.node(e4).unwrap().comments(), ["Xx5 2. d4"]);
    let written = write_pgn(&tree, PgnOptions::default());
    let reparsed = parse_game(&written);
    truth(reparsed.notes.is_empty());
    same(reparsed.tree, tree);
    let mut attached = tree_of("1. e4 Xx5 2. d4 *");
    let attached_e4 = node_named(&attached, "e4");
    let mut source = tree_of("1. e4 a6 *");
    let a6 = node_named(&source, "a6");
    let branch = source.remove(a6).unwrap();
    attached.attach(attached_e4, 0, branch).unwrap();
    same(attached.node(attached_e4).unwrap().unread(), "");
    same(
        attached.node(attached_e4).unwrap().comments(),
        ["Xx5 2. d4"],
    );
}

#[test]
fn start_tags_are_refused_and_point_to_replace_start() {
    for name in ["FEN", "SetUp", "Variant"] {
        let mut editor = Editor::new(tree_of("1. e4 *"));
        let before = editor.tree().clone();
        let rev = editor.revision();
        same(
            editor.apply(Edit::SetTag {
                name: name.into(),
                value: "x".into(),
            }),
            Err(EditError::StartTag),
        );
        same(
            editor.apply(Edit::RemoveTag { name: name.into() }),
            Err(EditError::StartTag),
        );
        same(editor.tree(), &before);
        same(editor.revision(), rev);
    }
    truth(EditError::StartTag.to_string().contains("ReplaceStart"));
}

#[test]
fn forced_chess960_start_with_ordinary_fen_writes_variant() {
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
    let start = StartPosition::from_fen_with_mode(fen, shakmaty::CastlingMode::Chess960).unwrap();
    let tree = GameTree::new(start.clone());
    let text = write_pgn(&tree, PgnOptions::default());
    truth(text.contains("[Variant \"Chess960\"]"));
    let parsed = parse_game(&text);
    truth(parsed.notes.is_empty());
    same(
        parsed.tree.start().castling_mode(),
        shakmaty::CastlingMode::Chess960,
    );
    same(parsed.tree, tree);
    let mut editor = Editor::new(tree_of("1. e4 *"));
    editor.apply(Edit::ReplaceStart(start)).unwrap();
    truth(
        editor
            .tree()
            .tags()
            .iter()
            .any(|tag| tag.name == "Variant" && tag.value == "Chess960"),
    );
    let written = write_pgn(editor.tree(), PgnOptions::default());
    truth(written.contains("[Variant \"Chess960\"]"));
    same(&parse_game(&written).tree, editor.tree());
}

#[test]
fn escape_only_unread_stays_on_the_node_when_playing_a_move() {
    let tree = tree_of("1. e4\n% escaped\n");
    let e4 = node_named(&tree, "e4");
    same(tree.node(e4).unwrap().unread(), "% escaped\n");
    let before = tree.clone();
    let mut editor = Editor::new(tree);
    editor.select(e4);
    let position = editor.tree().node(e4).unwrap().position().clone();
    let mv = shakmaty::uci::UciMove::from_ascii(b"e7e5")
        .unwrap()
        .to_move(&position)
        .unwrap();
    editor
        .apply(Edit::Play {
            step: Step::Move(mv),
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        })
        .unwrap();
    same(editor.tree().node(e4).unwrap().unread(), "% escaped\n");
    same(
        editor.tree().node(e4).unwrap().comments(),
        [] as [String; 0],
    );
    same(editor.tree().children(e4).unwrap().len(), 1);
    let written = write_pgn(editor.tree(), PgnOptions::default());
    let reopened = parse_game(&written);
    truth(reopened.notes.is_empty());
    same(&reopened.tree, editor.tree());
    truth(editor.undo());
    same(editor.tree(), &before);
}

#[test]
fn play_placed_is_one_undo_step_for_main_line_and_overwrite() {
    use kingfisher_domain::edit_tree::PlayPlace;
    use shakmaty::san::San;

    let move_named = |tree: &GameTree, name: &str| {
        let parent = node_named(tree, name);
        let node = tree.node(parent).unwrap();
        let position = node.position().clone();
        San::from_ascii(b"c5").unwrap().to_move(&position).unwrap()
    };

    let mut main = Editor::new(tree_of("1. e4 e5 *"));
    let e4 = node_named(main.tree(), "e4");
    main.select(e4);
    let mut tree = main.tree().clone();
    let c5 = move_named(&tree, "e4");
    let before = main.tree().clone();
    let applied = main
        .apply(Edit::Play {
            step: Step::Move(c5),
            place: PlayPlace::MainLine,
        })
        .unwrap();
    assert!(applied.changed);
    assert_eq!(main.tree().children(e4).unwrap()[0], main.selected());
    assert!(main.undo());
    assert_eq!(main.tree(), &before);

    let mut overwrite = Editor::new(tree_of("1. e4 e5 2. Nf3 *"));
    let e4 = node_named(overwrite.tree(), "e4");
    overwrite.select(e4);
    tree = overwrite.tree().clone();
    let c5 = move_named(&tree, "e4");
    let before = overwrite.tree().clone();
    let applied = overwrite
        .apply(Edit::Play {
            step: Step::Move(c5),
            place: PlayPlace::Overwrite,
        })
        .unwrap();
    assert!(applied.changed);
    assert_eq!(overwrite.tree().children(e4).unwrap().len(), 1);
    assert_eq!(
        overwrite.tree().node(overwrite.selected()).unwrap().step(),
        Some(Step::Move(c5))
    );
    assert!(overwrite.undo());
    assert_eq!(overwrite.tree(), &before);
}

#[test]
fn play_placed_overwrite_can_promote_an_existing_variation_atomically() {
    use kingfisher_domain::edit_tree::PlayPlace;
    use shakmaty::san::San;

    let mut editor = Editor::new(tree_of("1. e4 e5 (1... c5) *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let position = editor.tree().node(e4).unwrap().position().clone();
    let c5 = San::from_ascii(b"c5").unwrap().to_move(&position).unwrap();
    let before = editor.tree().clone();
    editor
        .apply(Edit::Play {
            step: Step::Move(c5),
            place: PlayPlace::Overwrite,
        })
        .unwrap();
    let children = editor.tree().children(e4).unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(
        editor.tree().node(children[0]).unwrap().step(),
        Some(Step::Move(c5))
    );
    assert!(editor.undo());
    assert_eq!(editor.tree(), &before);
}

#[test]
fn play_placed_illegal_overwrite_leaves_tree_and_selection_unchanged() {
    use kingfisher_domain::edit_tree::PlayPlace;
    use shakmaty::san::San;

    let mut editor = Editor::new(tree_of("1. e4 e5 2. Nf3 *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let start = tree_of("");
    let root_position = start.node(start.root()).unwrap().position();
    let illegal = San::from_ascii(b"e4")
        .unwrap()
        .to_move(root_position)
        .unwrap();
    let before = editor.tree().clone();
    let revision = editor.revision();
    assert!(
        editor
            .apply(Edit::Play {
                step: Step::Move(illegal),
                place: PlayPlace::Overwrite,
            })
            .is_err()
    );
    assert_eq!(editor.tree(), &before);
    assert_eq!(editor.selected(), e4);
    assert_eq!(editor.revision(), revision);
}

#[test]
fn overwrite_promotes_an_existing_variation_that_is_not_first_in_the_remaining_list() {
    use kingfisher_domain::edit_tree::PlayPlace;
    use shakmaty::san::San;

    let mut editor = Editor::new(tree_of("1. e4 e5 (1... d6) (1... c5) *"));
    let e4 = node_named(editor.tree(), "e4");
    editor.select(e4);
    let position = editor.tree().node(e4).unwrap().position().clone();
    let c5 = San::from_ascii(b"c5").unwrap().to_move(&position).unwrap();
    let before = editor.tree().clone();
    editor
        .apply(Edit::Play {
            step: Step::Move(c5),
            place: PlayPlace::Overwrite,
        })
        .unwrap();
    let children = editor.tree().children(e4).unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(
        editor.tree().node(children[0]).unwrap().step(),
        Some(Step::Move(c5))
    );
    assert_eq!(
        editor.tree().node(children[1]).unwrap().step(),
        Some(Step::Move(
            San::from_ascii(b"d6").unwrap().to_move(&position).unwrap()
        ))
    );
    assert!(editor.undo());
    assert_eq!(editor.tree(), &before);
}
