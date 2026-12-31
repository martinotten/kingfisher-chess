//! Property tests for parse/write, splitting, edits and arbitrary input.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use kingfisher_domain::edit_tree::{Edit, Editor, Shape, ShapeBrush};
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, Outcome, StartPosition, Step};
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_game, parse_pgn, split_games};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use proptest::prelude::*;
use shakmaty::{Move, Position, Square};

const CORPUS: &str = include_str!("fixtures/corpus.jsonl");

fn arbitrary_text() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 0..24).prop_map(|chars| chars.into_iter().collect())
}

fn start_for(index: u8) -> StartPosition {
    match index % 7 {
        0 => StartPosition::standard(),
        1 => StartPosition::from_fen("r3k2r/pppp1ppp/8/8/8/8/PPPP1PPP/R3K2R w KQkq - 0 1").unwrap(),
        2 => StartPosition::from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 3",
        )
        .unwrap(),
        3 => StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
            .unwrap(),
        4 => StartPosition::from_fen("8/PP6/7k/8/8/8/6pp/4K3 w - - 0 1").unwrap(),
        5 => StartPosition::from_fen_with_mode(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            shakmaty::CastlingMode::Chess960,
        )
        .unwrap(),
        _ => StartPosition::from_fen_with_mode(
            "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            shakmaty::CastlingMode::Chess960,
        )
        .unwrap(),
    }
}

#[derive(Clone, Debug)]
enum TreeOp {
    Select([u8; 4]),
    Play(u16),
    Null,
    Comment(String),
    Glyph(u8),
    Tag(u8, String),
    Start(u8),
}

fn tree_op() -> impl Strategy<Value = TreeOp> {
    prop_oneof![
        prop::array::uniform4(any::<u8>()).prop_map(TreeOp::Select),
        any::<u16>().prop_map(TreeOp::Play),
        Just(TreeOp::Null),
        arbitrary_text().prop_map(TreeOp::Comment),
        any::<u8>().prop_map(TreeOp::Glyph),
        (any::<u8>(), arbitrary_text()).prop_map(|(kind, value)| TreeOp::Tag(kind, value)),
        any::<u8>().prop_map(TreeOp::Start),
    ]
}

fn select_path(editor: &mut Editor, bytes: [u8; 4]) {
    let mut id = editor.tree().root();
    for byte in bytes {
        let Some(children) = editor.tree().children(id) else {
            break;
        };
        if children.is_empty() {
            break;
        }
        id = children[usize::from(byte) % children.len()];
    }
    editor.select(id);
}

fn play_index(editor: &mut Editor, index: u16) {
    let selected = editor.selected();
    let Some(node) = editor.tree().node(selected) else {
        return;
    };
    let moves: Vec<Move> = node.position().legal_moves().iter().copied().collect();
    if moves.is_empty() {
        return;
    }
    let mv = moves[usize::from(index) % moves.len()];
    let _applied = editor.apply(Edit::Play {
        step: Step::Move(mv),
        place: kingfisher_domain::edit_tree::PlayPlace::Variation,
    });
}

fn tag_name(kind: u8) -> &'static str {
    ["Event", "White", "Custom", "X1", "Black"][usize::from(kind) % 5]
}

fn apply_tree_op(editor: &mut Editor, op: TreeOp) {
    match op {
        TreeOp::Select(bytes) => select_path(editor, bytes),
        TreeOp::Play(index) => play_index(editor, index),
        TreeOp::Null => {
            let selected = editor.selected();
            let checked = editor
                .tree()
                .node(selected)
                .is_some_and(|node| node.position().is_check());
            if !checked {
                let _applied = editor.apply(Edit::Play {
                    step: Step::Null,
                    place: kingfisher_domain::edit_tree::PlayPlace::Variation,
                });
            }
        }
        TreeOp::Comment(text) => {
            let node = editor.selected();
            editor.apply(Edit::SetComment { node, text }).unwrap();
        }
        TreeOp::Glyph(number) => {
            let node = editor.selected();
            editor
                .apply(Edit::ToggleGlyph {
                    node,
                    glyph: Glyph(number),
                })
                .unwrap();
        }
        TreeOp::Tag(kind, value) => {
            editor
                .apply(Edit::SetTag {
                    name: tag_name(kind).to_string(),
                    value,
                })
                .unwrap();
        }
        TreeOp::Start(index) => {
            editor.apply(Edit::ReplaceStart(start_for(index))).unwrap();
        }
    }
}

fn build_tree(ops: &[TreeOp]) -> GameTree {
    let mut editor = Editor::new(GameTree::new(StartPosition::standard()));
    for op in ops {
        apply_tree_op(&mut editor, op.clone());
    }
    editor.tree().clone()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn parse_of_write_is_the_same_tree(ops in prop::collection::vec(tree_op(), 0..32)) {
        let tree = build_tree(&ops);
        let written = write_pgn(&tree, PgnOptions::default());
        let parsed = parse_game(&written);
        prop_assert!(parsed.notes.is_empty(), "notes {:?} for {:?}", parsed.notes, written);
        prop_assert_eq!(parsed.tree, tree, "round trip failed for {}", written);
    }

    #[test]
    fn split_games_is_total_and_lossless(text in any::<String>()) {
        let ranges = split_games(&text);
        let mut rebuilt = String::new();
        let mut cursor = 0;
        for range in &ranges {
            prop_assert!(range.start >= cursor);
            prop_assert!(range.end >= range.start);
            prop_assert!(range.end <= text.len());
            prop_assert!(text.is_char_boundary(range.start));
            prop_assert!(text.is_char_boundary(range.end));
            rebuilt.push_str(&text[cursor..range.start]);
            rebuilt.push_str(&text[range.start..range.end]);
            cursor = range.end;
            let _ = parse_game(&text[range.clone()]);
        }
        rebuilt.push_str(&text[cursor..]);
        prop_assert_eq!(&rebuilt, &text);
        let _ = parse_pgn(&text);
    }

    #[test]
    fn parse_never_panics_on_arbitrary_text(text in any::<String>()) {
        let _ = parse_game(&text);
        let _ = parse_pgn(&text);
    }

    #[test]
    fn edit_undo_redo_restores_tree_and_revision(cmds in prop::collection::vec(cmd_strategy(), 0..18)) {
        let mut editor = Editor::new(GameTree::new(StartPosition::standard()));
        let mut snapshots = vec![(editor.tree().clone(), editor.revision())];
        for cmd in &cmds {
            if let Some(applied) = apply_edit_command(&mut editor, cmd)
                && applied.changed
            {
                snapshots.push((editor.tree().clone(), editor.revision()));
            }
        }
        let final_tree = editor.tree().clone();
        let final_rev = editor.revision();
        check_undo_and_redo(&mut editor, &snapshots, &final_tree, final_rev);
    }

    #[test]
    fn parse_never_panics_on_mutated_corpus(
        line_index in 0..250usize,
        mutations in prop::collection::vec((any::<u16>(), any::<char>()), 0..8),
    ) {
        let lines: Vec<&str> = CORPUS.lines().collect();
        let pgn = lines[line_index];
        let mut chars: Vec<char> = pgn.chars().collect();
        for (position, ch) in mutations {
            if chars.is_empty() { break; }
            let index = usize::from(position) % chars.len();
            chars[index] = ch;
        }
        let mutated: String = chars.into_iter().collect();
        let _ = parse_game(&mutated);
        let _ = parse_pgn(&mutated);
    }
}

fn truth(value: bool) {
    assert!(value);
}

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn check_undo_steps(
    editor: &mut Editor,
    snapshots: &[(GameTree, kingfisher_domain::edit_tree::Revision)],
) {
    for expected in snapshots[..snapshots.len() - 1].iter().rev() {
        truth(editor.undo());
        same(editor.tree(), &expected.0);
        same(editor.revision(), expected.1);
    }
    truth(!editor.undo());
}

fn check_redo_steps(
    editor: &mut Editor,
    snapshots: &[(GameTree, kingfisher_domain::edit_tree::Revision)],
    final_rev: kingfisher_domain::edit_tree::Revision,
) {
    truth(editor.redo());
    for expected in snapshots.iter().skip(1) {
        same(editor.tree(), &expected.0);
        same(editor.revision(), expected.1);
        if expected.1 != final_rev {
            truth(editor.redo());
        }
    }
    truth(!editor.redo());
}

fn check_undo_and_redo(
    editor: &mut Editor,
    snapshots: &[(GameTree, kingfisher_domain::edit_tree::Revision)],
    final_tree: &GameTree,
    final_rev: kingfisher_domain::edit_tree::Revision,
) {
    truth(!snapshots.is_empty());
    if snapshots.len() == 1 {
        truth(!editor.undo());
        truth(!editor.redo());
        return;
    }
    check_undo_steps(editor, snapshots);
    check_redo_steps(editor, snapshots, final_rev);
    same(editor.tree(), final_tree);
    same(editor.revision(), final_rev);
}

#[derive(Clone, Debug)]
struct Cmd {
    kind: u8,
    a: u8,
    b: u8,
    text: String,
}

fn cmd_strategy() -> impl Strategy<Value = Cmd> {
    (any::<u8>(), any::<u8>(), any::<u8>(), arbitrary_text()).prop_map(|(kind, a, b, text)| Cmd {
        kind,
        a,
        b,
        text,
    })
}

fn node_list(tree: &GameTree) -> Vec<NodeId> {
    let mut list = vec![tree.root()];
    list.extend(tree.descendants(tree.root()).unwrap());
    list
}

fn pick_node(tree: &GameTree, selector: u8) -> NodeId {
    let nodes = node_list(tree);
    nodes[usize::from(selector) % nodes.len()]
}

fn pick_square(selector: u8) -> Square {
    let squares = [
        Square::A1,
        Square::B2,
        Square::C3,
        Square::D4,
        Square::E4,
        Square::F5,
        Square::G6,
        Square::H8,
        Square::E1,
        Square::E8,
        Square::A8,
        Square::H1,
    ];
    squares[usize::from(selector) % squares.len()]
}

fn pick_shapes(a: u8, b: u8) -> Vec<Shape> {
    let from = pick_square(a);
    let to = b.is_multiple_of(2).then(|| pick_square(b));
    let brush = [
        ShapeBrush::Green,
        ShapeBrush::Red,
        ShapeBrush::Yellow,
        ShapeBrush::Blue,
    ][usize::from(b) % 4];
    vec![Shape { from, to, brush }]
}

fn apply_edit_command(
    editor: &mut Editor,
    cmd: &Cmd,
) -> Option<kingfisher_domain::edit_tree::Applied> {
    let kind = cmd.kind % 14;
    let result = match kind {
        0..=6 => apply_editor_kind(editor, kind, cmd),
        7..=13 => apply_editor_other(editor, kind, cmd),
        _ => return None,
    };
    result.ok()
}

fn apply_editor_kind(
    editor: &mut Editor,
    kind: u8,
    cmd: &Cmd,
) -> Result<kingfisher_domain::edit_tree::Applied, kingfisher_domain::edit_tree::EditError> {
    match kind {
        0 => {
            let path = [cmd.a, cmd.b, cmd.a, cmd.b];
            select_path(editor, path);
            Err(kingfisher_domain::edit_tree::EditError::InvalidChildren)
        }
        1 => play_new_unused_move(editor, cmd.b),
        2 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.select(node);
            Err(kingfisher_domain::edit_tree::EditError::InvalidChildren)
        }
        3 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::SetComment {
                node,
                text: cmd.text.clone(),
            })
        }
        4 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::ToggleGlyph {
                node,
                glyph: Glyph(cmd.b),
            })
        }
        5 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::SetShapes {
                node,
                shapes: pick_shapes(cmd.a, cmd.b),
            })
        }
        _ => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::Promote(node))
        }
    }
}

fn play_new_unused_move(
    editor: &mut Editor,
    selector: u8,
) -> Result<kingfisher_domain::edit_tree::Applied, kingfisher_domain::edit_tree::EditError> {
    let selected = editor.selected();
    let node = editor.tree().node(selected).unwrap();
    let existing: Vec<Step> = node
        .children()
        .iter()
        .filter_map(|id| editor.tree().node(*id).and_then(|n| n.step()))
        .collect();
    let moves: Vec<Move> = node
        .position()
        .legal_moves()
        .iter()
        .copied()
        .filter(|mv| !existing.contains(&Step::Move(*mv)))
        .collect();
    if moves.is_empty() {
        return Err(kingfisher_domain::edit_tree::EditError::InvalidChildren);
    }
    let mv = moves[usize::from(selector) % moves.len()];
    editor.apply(Edit::Play {
        step: Step::Move(mv),
        place: kingfisher_domain::edit_tree::PlayPlace::Variation,
    })
}

fn apply_editor_other(
    editor: &mut Editor,
    kind: u8,
    cmd: &Cmd,
) -> Result<kingfisher_domain::edit_tree::Applied, kingfisher_domain::edit_tree::EditError> {
    match kind {
        7 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::MakeMain(node))
        }
        8 => {
            let node = pick_node(editor.tree(), cmd.a);
            editor.apply(Edit::Delete(node))
        }
        9 => editor.apply(Edit::SetTag {
            name: tag_name(cmd.a).to_string(),
            value: cmd.text.clone(),
        }),
        10 => editor.apply(Edit::RemoveTag {
            name: tag_name(cmd.a).to_string(),
        }),
        11 => {
            let outcome = [
                Outcome::WhiteWins,
                Outcome::BlackWins,
                Outcome::Draw,
                Outcome::Unknown,
            ][usize::from(cmd.a) % 4];
            editor.apply(Edit::SetOutcome(outcome))
        }
        12 => editor.apply(Edit::ReplaceStart(start_for(cmd.a))),
        _ => editor.apply(Edit::Play {
            step: Step::Null,
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        }),
    }
}

fn safe_comment_chars() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec!['a', 'b', '1', ' ', '[', ']', '%']),
        0..12,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn unread_pgn() -> impl Strategy<Value = String> {
    (
        any::<bool>(),
        prop::sample::select(vec!["Xx5", "Qz9", "Ke3"]),
        prop::sample::select(vec!["2. Nf3", "2. c4", "2. d4"]),
    )
        .prop_map(|(variation_first, illegal, rest)| {
            if variation_first {
                format!("1. e4 (1. d4 {illegal} {rest}) 1... e5 *")
            } else {
                format!("1. e4 (1. d4 d5) {illegal} {rest} *")
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn all_start_positions_round_trip(index in 0..7u8) {
        let tree = GameTree::new(start_for(index));
        let written = write_pgn(&tree, PgnOptions::default());
        let parsed = parse_game(&written);
        prop_assert!(parsed.notes.is_empty());
        prop_assert_eq!(parsed.tree, tree);
    }

    #[test]
    fn unread_text_with_variations_round_trips(pgn in unread_pgn()) {
        let parsed = parse_game(&pgn);
        prop_assert!(!parsed.notes.is_empty(), "expected an illegal move note for {pgn}");
        let written = write_pgn(&parsed.tree, PgnOptions::default());
        let reopened = parse_game(&written);
        prop_assert_eq!(reopened.tree, parsed.tree, "reopening {}", written);
    }

    #[test]
    fn edit_after_unread_moves_text_and_undoes(
        selector in any::<u16>(),
        attach: bool,
        variation: bool,
    ) {
        let variation = if variation { "(1. d4 d5) " } else { "" };
        let pgn = format!("1. e4 {variation}Xx5 2. d4 *");
        let parsed = parse_game(&pgn);
        let mut editor = Editor::new(parsed.tree);
        let target = node_list(editor.tree())
            .into_iter()
            .find(|id| !editor.tree().node(*id).unwrap().unread().is_empty())
            .unwrap();
        editor.select(target);
        let before = editor.tree().clone();
        if attach {
            let mut source = editor.tree().clone();
            let position = source.node(target).unwrap().position().clone();
            let mv = shakmaty::uci::UciMove::from_ascii(b"a7a6")
                .unwrap()
                .to_move(&position)
                .unwrap();
            let a6 = source.add_step(target, Step::Move(mv)).unwrap();
            let branch = source.remove(a6).unwrap();
            let _applied = editor
                .apply(Edit::Attach {
                    parent: target,
                    slot: 0,
                    branch,
                })
                .unwrap();
        } else {
            let position = editor.tree().node(target).unwrap().position().clone();
            let moves: Vec<Move> = position.legal_moves().iter().copied().collect();
            let mv = moves[usize::from(selector) % moves.len()];
            let _applied = editor.apply(Edit::Play { step: Step::Move(mv), place: kingfisher_domain::edit_tree::PlayPlace::Variation }).unwrap();
        }
        let node = editor.tree().node(target).unwrap();
        prop_assert!(node.unread().is_empty());
        prop_assert!(!node.comments().is_empty());
        let written = write_pgn(editor.tree(), PgnOptions::default());
        let reopened = parse_game(&written);
        prop_assert!(reopened.notes.is_empty());
        prop_assert_eq!(&reopened.tree, editor.tree());
        prop_assert!(editor.undo());
        prop_assert_eq!(editor.tree(), &before);
    }

    #[test]
    fn trailing_comments_after_results_round_trip(
        comment in safe_comment_chars(),
        semicolon: bool,
        result in prop::sample::select(vec!["1-0", "0-1", "1/2-1/2", "*", "1/2", "1-0."]),
    ) {
        let trailing = if semicolon {
            format!("; {comment}")
        } else {
            format!("{{{comment}}}")
        };
        let text = format!(
            "[White \"A\"]\n\n1. e4 {result} {trailing}\n\n[White \"B\"]\n\n1. d4 *"
        );
        let ranges = split_games(&text);
        prop_assert_eq!(ranges.len(), 2);
        prop_assert!(text[ranges[0].clone()].contains(&trailing));
        let games = parse_pgn(&text);
        prop_assert_eq!(games.len(), 2);
        prop_assert!(games[0].notes.is_empty());
        let e4 = games[0].tree.children(games[0].tree.root()).unwrap()[0];
        prop_assert_eq!(games[0].tree.node(e4).unwrap().comments(), &[comment]);
        prop_assert_eq!(games[1].tree.tags()[0].value.as_str(), "B");
        let written = write_pgn(&games[0].tree, PgnOptions::default());
        let reopened = parse_game(&written);
        prop_assert!(reopened.notes.is_empty());
        prop_assert_eq!(&reopened.tree, &games[0].tree);
    }

    #[test]
    fn unterminated_comments_stop_before_next_tag_line(comment in safe_comment_chars()) {
        let text = format!(
            "[Event \"A\"]\n\n1. e4 {{{comment}\n\n[Event \"B\"]\n\n1. d4 *"
        );
        let ranges = split_games(&text);
        prop_assert_eq!(ranges.len(), 2);
        prop_assert!(!text[ranges[0].clone()].contains("[Event \"B\"]"));
        prop_assert!(text[ranges[1].clone()].starts_with("[Event \"B\"]"));
        let games = parse_pgn(&text);
        prop_assert_eq!(games.len(), 2);
        prop_assert!(games[0].notes.iter().any(|note| note.kind == ParseNoteKind::UnterminatedComment));
        prop_assert!(games[1].notes.is_empty());
        let e4 = games[0].tree.children(games[0].tree.root()).unwrap()[0];
        prop_assert_eq!(games[0].tree.node(e4).unwrap().comments(), &[comment]);
        let written = write_pgn(&games[0].tree, PgnOptions::default());
        prop_assert_eq!(&parse_game(&written).tree, &games[0].tree);
    }
}
