use crate::game_tree::{GameTree, Glyph, NodeId, Outcome, StartPosition, Step};
use crate::parse_pgn::parse_game;
use crate::parse_pgn::read_movetext::tokenize;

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
fn standalone_glyphs_and_unknown_dollar_tokens() {
    let pgn = "1. e4 ! $14 $abc *";
    let parsed = parse_game(pgn);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(
        parsed.tree.node(e4).unwrap().glyphs().to_vec(),
        vec![Glyph(1), Glyph(14)],
    );
    same(parsed.tree.node(e4).unwrap().unread(), "");
    same(parsed.tree.node(e4).unwrap().comments(), ["$abc"]);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, pgn.find("$abc").unwrap());
    same(parsed.tree.outcome(), Outcome::Unknown);
}

#[test]
fn move_numbers_glyphs_and_stray_closers_are_ignored() {
    let parsed = parse_game("1. e4 ) ...!? 1... e5 *");
    truth(parsed.notes.is_empty());
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    let e5 = parsed.tree.children(e4).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().step().is_some(), true);
    same(parsed.tree.node(e5).unwrap().step().is_some(), true);
    let parsed = parse_game("1. e4 ( ) *");
    truth(parsed.notes.is_empty());
}

#[test]
fn comment_blocks_join_adjacent_lines_and_split_on_blank_lines() {
    let parsed = parse_game("1. e4 ; first\n; second\n\n; third\n e5 *");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(
        parsed.tree.node(e4).unwrap().comments().to_vec(),
        vec!["first\nsecond".to_string(), "third".to_string()],
    );
    let parsed = parse_game("1. e4 ; a\n1... e5 *");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().comments(), ["a"]);
}

#[test]
fn empty_variation_comments_attach_to_preceding_move() {
    let parsed = parse_game("1. e4 ( {remark} ) e5 *");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().comments(), ["remark"]);
    let parsed = parse_game("1. e4 ( {unclosed}");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().comments(), ["unclosed"]);
}

#[test]
fn illegal_move_in_nested_variation_keeps_rest_as_unread() {
    let pgn = "1. e4 (1. d4 d5 2. c4 e6 Ke2 (3. Nf3)) *";
    let parsed = parse_game(pgn);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, pgn.find("Ke2").unwrap());
    let root = parsed.tree.root();
    let d4 = parsed.tree.children(root).unwrap()[1];
    let d5 = parsed.tree.children(d4).unwrap()[0];
    let c4 = parsed.tree.children(d5).unwrap()[0];
    let e6 = parsed.tree.children(c4).unwrap()[0];
    same(parsed.tree.node(e6).unwrap().unread(), "Ke2 (3. Nf3)");
    same(parsed.tree.children(e6).unwrap().len(), 0);
}

#[test]
fn illegal_move_in_unclosed_variation_and_result_before_close() {
    let parsed = parse_game("1. e4 (1. d4 Qz9 *");
    let root = parsed.tree.root();
    let e4 = parsed.tree.children(root).unwrap()[0];
    let d4 = parsed.tree.children(root).unwrap()[1];
    same(parsed.tree.children(e4).unwrap().len(), 0);
    same(parsed.tree.node(d4).unwrap().unread(), "Qz9");
    let parsed = parse_game("1. e4 (1. d4 Qz9 1-0)");
    same(parsed.tree.outcome(), Outcome::WhiteWins);
    let root = parsed.tree.root();
    let d4 = parsed.tree.children(root).unwrap()[1];
    same(parsed.tree.node(d4).unwrap().unread(), "Qz9");
    let parsed = parse_game("1. e4 Qz9");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().unread(), "Qz9");
    same(parsed.notes.len(), 1);
}

#[test]
fn empty_stack_guards_return_without_panicking() {
    let mut parser =
        MovetextParser::new("x", 0, Vec::new(), GameTree::new(StartPosition::standard()));
    parser.stack.clear();
    let token = Token {
        start: 0,
        end: 1,
        kind: TokenKind::Word("x"),
        unterminated: false,
    };
    parser.visit_word(token, "x");
    truth(!parser.play_step(Step::Null));
    parser.add_comment("c".into());
    parser.add_glyph(Glyph(1));
    parser.add_unread("u");
    parser.open_variation();
    parser.close_variation();
    parser.visit_word(token, "");
    let token = Token {
        start: 0,
        end: 0,
        kind: TokenKind::Word(""),
        unterminated: false,
    };
    parser.visit(token);
    same(parser.notes.len(), 0);
    same(parser.tree.tags().len(), 0);
}

#[test]
fn variation_comments_attach_to_moves_and_pending_to_first_move() {
    let parsed = parse_game("1. e4 ({start} 1. d4 {after} 1... d5) 1... e5 *");
    let root = parsed.tree.root();
    let d4 = parsed.tree.children(root).unwrap()[1];
    let d5 = parsed.tree.children(d4).unwrap()[0];
    same(parsed.tree.node(d4).unwrap().starting_comments(), ["start"]);
    same(parsed.tree.node(d4).unwrap().comments(), ["after"]);
    same(
        parsed.tree.node(d5).unwrap().starting_comments(),
        [] as [String; 0],
    );
    let parsed = parse_game("{root} 1. e4 *");
    same(
        parsed.tree.node(parsed.tree.root()).unwrap().comments(),
        ["root"],
    );
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().comments(), [] as [String; 0]);
}

#[test]
fn missing_current_node_returns_from_move_and_comment_paths() {
    let mut parser = MovetextParser::new(
        "e4",
        0,
        Vec::new(),
        GameTree::new(StartPosition::standard()),
    );
    parser.stack.push(LineContext {
        current: NodeId(99),
        has_move: false,
        is_main: true,
        preceding: NodeId::root(),
        pending: Vec::new(),
    });
    let token = Token {
        start: 0,
        end: 2,
        kind: TokenKind::Word("e4"),
        unterminated: false,
    };
    parser.visit_word(token, "e4");
    parser.add_comment("x".into());
    parser.add_glyph(Glyph(1));
    parser.add_unread("u");
    same(parser.notes.len(), 0);
    same(
        parser
            .tree
            .node(parser.tree.root())
            .unwrap()
            .comments()
            .len(),
        0,
    );
}

#[test]
fn attach_pending_ignores_missing_preceding_node() {
    let mut parser =
        MovetextParser::new("", 0, Vec::new(), GameTree::new(StartPosition::standard()));
    parser.stack.push(LineContext {
        current: NodeId::root(),
        has_move: false,
        is_main: false,
        preceding: NodeId(99),
        pending: vec!["orphan".into()],
    });
    parser.finish_empty_variations();
    same(parser.tree.children(NodeId::root()).unwrap().len(), 0);
}

#[test]
fn append_unread_ignores_missing_node() {
    let mut tree = GameTree::new(StartPosition::standard());
    append_unread(&mut tree, NodeId(99), "x");
    same(tree.children(tree.root()).unwrap().len(), 0);
}

#[test]
fn stray_closer_on_illegal_main_line_stays_in_unread() {
    let parsed = parse_game("1. e4 Xx5 ) *");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().unread(), "Xx5 )");
    same(parsed.tree.outcome(), Outcome::Unknown);
}

#[test]
fn unclosed_variation_illegal_keeps_pending_comments() {
    let parsed = parse_game("1. e4 ( {remark} Qz9 *");
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().comments(), ["remark"]);
    same(parsed.tree.outcome(), Outcome::Unknown);
}

fn result_before(text: &str) -> Option<Outcome> {
    let tokens = tokenize(text, 0, true);
    let parser = MovetextParser::new(text, 0, tokens, GameTree::new(StartPosition::standard()));
    let (_, result) = parser.find_result_before(text.len());
    result.map(|(outcome, _)| outcome)
}

#[test]
fn find_result_ignores_results_inside_nested_variations() {
    same(result_before("1. e4 0-1"), Some(Outcome::BlackWins));
    same(result_before("1. e4 (1... 1-0)"), None);
    same(
        result_before("1. e4 (1... 1-0) 0-1"),
        Some(Outcome::BlackWins),
    );
    same(
        result_before("1. e4 0-1 (1... 1-0)"),
        Some(Outcome::BlackWins),
    );
}
