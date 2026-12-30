//! Compares the parser and edits with the 14 PGN fixtures.
//!
//! Three cases intentionally differ from the old snapshots and are listed in
//! [`INTENDED_CHANGES`]; every other fixture matches in full.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

mod support;

use std::str::FromStr;

use kingfisher_domain::edit_tree::{Edit, Editor, Shape, ShapeBrush};
use kingfisher_domain::game_tree::{GameTree, NodeId, Outcome, StartPosition, Step};
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_game};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use serde_json::{Value, json};
use shakmaty::Square;
use support::{glyph_number, header_snapshot, tree_snapshot};

const CASES: &str = include_str!("fixtures/cases.json");

const INTENDED_CHANGES: [(&str, &str); 3] = [
    (
        "malformed-invalid-fen",
        "intended change: an invalid FEN keeps the whole movetext in root unread with a ParseNote instead of aborting the tree",
    ),
    (
        "malformed-illegal-moves",
        "intended change: an illegal move ends its line and leaves the rest in unread instead of skipping the token",
    ),
    (
        "edits-set-fen",
        "intended change: replacing the start updates SetUp/FEN tags so writing preserves the new start position",
    ),
];

fn node_at(tree: &GameTree, path: &[usize]) -> NodeId {
    let mut id = tree.root();
    for &index in path {
        id = tree.children(id).unwrap()[index];
    }
    id
}

fn path_of(tree: &GameTree, id: NodeId) -> Vec<usize> {
    let path = tree.path_to(id).unwrap();
    let mut out = Vec::new();
    for pair in path.windows(2) {
        let parent = pair[0];
        let child = pair[1];
        let index = tree
            .children(parent)
            .unwrap()
            .iter()
            .position(|c| *c == child)
            .unwrap();
        out.push(index);
    }
    out
}

fn path_value(value: &Value) -> Vec<usize> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| usize::try_from(item.as_u64().unwrap()).unwrap())
        .collect()
}

fn parse_move_at(tree: &GameTree, parent: NodeId, san: &str) -> shakmaty::Move {
    let position = tree.node(parent).unwrap().position();
    let cleaned = san.replace('0', "O");
    let san_plus = shakmaty::san::SanPlus::from_str(&cleaned).unwrap();
    if let Ok(mv) = san_plus.san.to_move(position) {
        return mv;
    }
    let uci = shakmaty::uci::UciMove::from_str(&cleaned).unwrap();
    uci.to_move(position).unwrap()
}

fn brush_from_label(label: &str) -> Option<ShapeBrush> {
    match label {
        "red" => Some(ShapeBrush::Red),
        "green" => Some(ShapeBrush::Green),
        "yellow" => Some(ShapeBrush::Yellow),
        "blue" => Some(ShapeBrush::Blue),
        _ => None,
    }
}

fn shape_from_json(value: &Value) -> Shape {
    let from = Square::from_ascii(value["orig"].as_str().unwrap().as_bytes()).unwrap();
    let to = value["dest"]
        .as_str()
        .map(|text| Square::from_ascii(text.as_bytes()).unwrap());
    let brush = value["brush"]
        .as_str()
        .and_then(brush_from_label)
        .or_else(|| {
            ShapeBrush::from_code(
                value["brush"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .next()
                    .unwrap_or('R'),
            )
        })
        .unwrap_or(ShapeBrush::Red);
    Shape { from, to, brush }
}

fn op_go(editor: &mut Editor, op: &Value) {
    let node = node_at(editor.tree(), &path_value(&op["path"]));
    editor.select(node);
}

fn op_move(editor: &mut Editor, op: &Value) {
    let parent = node_at(editor.tree(), &path_value(&op["path"]));
    assert!(editor.select(parent));
    let mv = parse_move_at(editor.tree(), parent, op["san"].as_str().unwrap());
    editor
        .apply(Edit::Play {
            step: Step::Move(mv),
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        })
        .unwrap();
}

fn op_annotate(editor: &mut Editor, op: &Value) {
    let node = node_at(editor.tree(), &path_value(&op["path"]));
    let number = glyph_number(op["annotation"].as_str().unwrap()).unwrap();
    editor
        .apply(Edit::ToggleGlyph {
            node,
            glyph: kingfisher_domain::game_tree::Glyph(number),
        })
        .unwrap();
}

fn op_comment(editor: &mut Editor, op: &Value) {
    let node = node_at(editor.tree(), &path_value(&op["path"]));
    editor
        .apply(Edit::SetComment {
            node,
            text: op["comment"].as_str().unwrap().to_string(),
        })
        .unwrap();
}

fn op_shapes(editor: &mut Editor, op: &Value, clear: bool) {
    let node = node_at(editor.tree(), &path_value(&op["path"]));
    let shapes = if clear {
        Vec::new()
    } else {
        op["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .map(shape_from_json)
            .collect()
    };
    editor.apply(Edit::SetShapes { node, shapes }).unwrap();
}

fn op_result(editor: &mut Editor, op: &Value) {
    let outcome = Outcome::from_token(op["result"].as_str().unwrap()).unwrap();
    editor.apply(Edit::SetOutcome(outcome)).unwrap();
}

fn op_promote(editor: &mut Editor, op: &Value) {
    let mut path = path_value(&op["path"]);
    let last = path.iter().rposition(|index| *index != 0).unwrap();
    let node = node_at(editor.tree(), &path);
    editor.apply(Edit::Promote(node)).unwrap();
    path[last] = 0;
    let selected = node_at(editor.tree(), &path);
    editor.select(selected);
}

fn op_delete(editor: &mut Editor, op: &Value) {
    let node = node_at(editor.tree(), &path_value(&op["path"]));
    editor.apply(Edit::Delete(node)).unwrap();
}

fn apply_operation(editor: &mut Editor, op: &Value) {
    match op["op"].as_str().unwrap() {
        "goToMove" => op_go(editor, op),
        "makeMove" => op_move(editor, op),
        "setAnnotation" => op_annotate(editor, op),
        "setComment" => op_comment(editor, op),
        "replaceShapes" => op_shapes(editor, op, false),
        "clearShapes" => op_shapes(editor, op, true),
        "setResult" => op_result(editor, op),
        "promoteVariation" => op_promote(editor, op),
        "deleteMove" => op_delete(editor, op),
        "setFen" => {
            let start = StartPosition::from_fen(op["fen"].as_str().unwrap()).unwrap();
            editor.apply(Edit::ReplaceStart(start)).unwrap();
        }
        other => panic!("unknown edit operation {other}"),
    }
}

fn replay_edits(fixture: &Value) -> Editor {
    let pgn = fixture["input"]["pgn"].as_str().unwrap();
    let mut editor = Editor::new(parse_game(pgn).tree);
    if let Some(operations) = fixture
        .get("edits")
        .and_then(|e| e["operations"].as_array())
    {
        for op in operations {
            apply_operation(&mut editor, op);
        }
    }
    editor
}

fn check_invalid_fen(
    pgn: &str,
    parsed: &kingfisher_domain::parse_pgn::ParsedGame,
    expected: &Value,
) {
    let offset = pgn.find("not-a-fen").unwrap();
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.notes[0].kind, ParseNoteKind::InvalidFen);
    assert_eq!(parsed.notes[0].offset, offset);
    let root = parsed.tree.root();
    assert!(parsed.tree.children(root).unwrap().is_empty());
    assert_eq!(parsed.tree.node(root).unwrap().unread(), "1. e4 *");
    assert_eq!(
        tree_snapshot(&parsed.tree, root)["fen"],
        json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
    );
    assert_eq!(
        tree_snapshot(&parsed.tree, root)["children"],
        expected["tree"]["children"]
    );
    assert_eq!(header_snapshot(&parsed.tree), expected["headers"]);
}

fn check_illegal_moves(
    pgn: &str,
    parsed: &kingfisher_domain::parse_pgn::ParsedGame,
    expected: &Value,
) {
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.notes[0].kind, ParseNoteKind::IllegalMove);
    assert_eq!(parsed.notes[0].offset, pgn.find("Ke3").unwrap());
    let baseline = parse_game("1. e4 e5 *").tree;
    assert_eq!(
        tree_snapshot(&parsed.tree, parsed.tree.root()),
        tree_snapshot(&baseline, baseline.root())
    );
    assert_eq!(header_snapshot(&parsed.tree), expected["headers"]);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    let e5 = parsed.tree.children(e4).unwrap()[0];
    assert!(parsed.tree.children(e5).unwrap().is_empty());
    assert_eq!(parsed.tree.node(e5).unwrap().unread(), "Ke3 Nc6 3. Nf3");
    assert_eq!(
        expected["tree"]["children"][0]["children"][0]["children"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn check_parsed_fixture(fixture: &Value, parse: &kingfisher_domain::parse_pgn::ParsedGame) {
    let id = fixture["id"].as_str().unwrap();
    let pgn = fixture["input"]["pgn"].as_str().unwrap();
    let expected = &fixture["expected"];
    match id {
        "malformed-invalid-fen" => check_invalid_fen(pgn, parse, expected),
        "malformed-illegal-moves" => check_illegal_moves(pgn, parse, expected),
        _ => {
            assert!(parse.notes.is_empty(), "{id}: {:?}", parse.notes);
            assert_eq!(
                tree_snapshot(&parse.tree, parse.tree.root()),
                expected["tree"],
                "{id}"
            );
            assert_eq!(header_snapshot(&parse.tree), expected["headers"], "{id}");
        }
    }
    let written = write_pgn(&parse.tree, PgnOptions::default());
    let reopened = parse_game(&written);
    assert_eq!(reopened.tree, parse.tree, "{id}: save and reopen");
}

fn check_edited_fixture(fixture: &Value) -> bool {
    let Some(edits) = fixture.get("edits") else {
        return false;
    };
    if edits.is_null() {
        return false;
    }
    let id = fixture["id"].as_str().unwrap();
    let editor = replay_edits(fixture);
    let expected = &edits["expected"];
    assert_eq!(
        tree_snapshot(editor.tree(), editor.tree().root()),
        expected["tree"],
        "{id}"
    );
    assert_eq!(
        &json!(path_of(editor.tree(), editor.selected())),
        &expected["position"],
        "{id}"
    );
    if id == "edits-set-fen" {
        let actual = header_snapshot(editor.tree());
        let mut expected_headers = expected["headers"].clone();
        expected_headers["fen"] = actual["fen"].clone();
        assert_eq!(actual, expected_headers, "{id}");
        assert_eq!(actual["fen"], json!("8/8/8/8/8/8/4K3/7k w - - 0 1"));
        assert!(editor.tree().tags().iter().any(|tag| tag.name == "FEN"));
    } else {
        assert_eq!(header_snapshot(editor.tree()), expected["headers"], "{id}");
    }
    let written = write_pgn(editor.tree(), PgnOptions::default());
    assert_eq!(
        parse_game(&written).tree,
        *editor.tree(),
        "{id}: edited save"
    );
    true
}

#[test]
fn fixtures_match_the_new_parser_with_listed_intended_changes() {
    let root: Value = serde_json::from_str(CASES).unwrap();
    let fixtures = root["fixtures"].as_array().unwrap();
    assert_eq!(fixtures.len(), 14);
    let mut edited = 0;
    for fixture in fixtures {
        let pgn = fixture["input"]["pgn"].as_str().unwrap();
        let parse = parse_game(pgn);
        check_parsed_fixture(fixture, &parse);
        if check_edited_fixture(fixture) {
            edited += 1;
        }
    }
    assert_eq!(edited, 6);
    let listed: Vec<&str> = INTENDED_CHANGES.iter().map(|(id, _)| *id).collect();
    assert!(listed.contains(&"malformed-invalid-fen"));
    assert!(listed.contains(&"edits-set-fen"));
    let _ = GameTree::new(StartPosition::standard());
}
