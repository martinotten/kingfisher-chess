use super::*;
use crate::game_tree::{GameTree, StartPosition};

#[test]
fn writes_empty_tree() {
    let tree = GameTree::new(StartPosition::standard());
    assert_eq!(write_pgn(&tree, PgnOptions::default()), "*");
}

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
fn comment_text_strips_markup_and_normalises_spaces() {
    same(comment_text("plain"), "plain");
    same(comment_text("[%a]"), "");
    same(comment_text("[%a]  text"), "text");
    same(comment_text("x [%a]  text"), "x text");
    same(comment_text("x [%a] [%b]"), "x");
    same(comment_text("x[%a]y"), "x y");
    same(comment_text("unclosed [%eval"), "unclosed [%eval");
    same(comment_text("line1\n\nline2"), "line1\n\nline2");
    same(comment_text("  spaced  "), "spaced");
    same(comment_text("a [%eval 1]\n  b [%clk 2]\n"), "a \n  b");
}

#[test]
fn extract_markups_collects_complete_tokens_only() {
    same(extract_markups("none"), Vec::<String>::new());
    same(extract_markups("[%eval 1]"), vec!["[%eval 1]".to_string()]);
    same(
        extract_markups("a [%eval 1] b [%clk 0:01] c"),
        vec!["[%eval 1]".to_string(), "[%clk 0:01]".to_string()],
    );
    same(extract_markups("[%eval 1"), Vec::<String>::new());
    same(extract_markups("tail [%unclosed"), Vec::<String>::new());
}

#[test]
fn format_comment_honours_all_four_switches() {
    let all = PgnOptions::default();
    same(
        format_comment("raw [%eval 1] text", all).as_deref(),
        Some("raw [%eval 1] text"),
    );
    let none = PgnOptions {
        comments: false,
        extra_markups: false,
        ..all
    };
    same(format_comment("raw", none), None);
    let text_only = PgnOptions {
        comments: true,
        extra_markups: false,
        ..all
    };
    same(
        format_comment("raw [%eval 1] text", text_only).as_deref(),
        Some("raw text"),
    );
    same(format_comment("[%eval 1]", text_only), None);
    same(format_comment("plain", text_only).as_deref(), Some("plain"));
    let markup_only = PgnOptions {
        comments: false,
        extra_markups: true,
        ..all
    };
    same(
        format_comment("[%eval 1] [%clk 0:01] text", markup_only).as_deref(),
        Some("[%eval 1] [%clk 0:01]"),
    );
    same(format_comment("plain", markup_only), None);
    same(
        format_comment("[%eval 1] [%clk 0:01]", all).as_deref(),
        Some("[%eval 1] [%clk 0:01]"),
    );
    truth(format_comment("", all).is_some());
}

#[test]
fn headers_are_written_like_the_top_of_a_game() {
    let game = "[White \"Anna \\\"A\\\"\"]\n[FEN \"8/4P1k1/8/8/8/8/8/K7 w - - 0 1\"]\n\n*";
    let tree = crate::parse_pgn::parse_game(game).tree;
    let header = format_tree_header(&tree);
    assert!(header.contains("[White \"Anna \\\"A\\\"\"]\n"), "{header}");
    assert!(header.contains("[SetUp \"1\"]\n"), "{header}");
    assert!(write_pgn(&tree, PgnOptions::default()).starts_with(&header));
    assert_eq!(
        format_tag_header(&[Tag::new("White", "Anna")]),
        "[White \"Anna\"]\n\n"
    );
}
