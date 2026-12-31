use shakmaty::CastlingMode;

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
fn parse_tag_rejects_non_tags_and_malformed_lines() {
    same(parse_tag("x", 0).is_none(), true);
    same(parse_tag("[", 0).is_none(), true);
    same(parse_tag("[]", 0).is_none(), true);
    same(parse_tag("[ \"x\"]", 0).is_none(), true);
    same(parse_tag("[Event]", 0).is_none(), true);
    same(parse_tag("[Event x]", 0).is_none(), true);
    same(parse_tag("[Event \"x\"", 0).map(|t| t.end), Some(10));
    let parsed = parse_tag("[ Event \"x\"] trailing", 0).unwrap();
    same(parsed.tag, Tag::new("Event", "x"));
    same(parsed.value_start, 9);
    same(parsed.end, 12);
    let parsed = parse_tag("[Event\"x\"]", 0).unwrap();
    same(parsed.tag.value, "x");
    same(parse_tag("[Event \"x\"\nrest", 0).map(|t| t.end), Some(10));
    same(parse_tag("[Event \"x\"\rrest", 0).map(|t| t.end), Some(10));
    same(parse_tag("[Event \"x\"   ]", 0).map(|t| t.end), Some(14));
}

#[test]
fn read_tag_value_handles_escapes_and_termination() {
    same(read_tag_value("x\"]", 0), ("x".to_string(), 2));
    same(read_tag_value("a\\\"b\"", 0), ("a\"b".to_string(), 5));
    same(read_tag_value("a\\\\b\"", 0), ("a\\b".to_string(), 5));
    same(read_tag_value("a\\nb\"", 0), ("a\nb".to_string(), 5));
    same(read_tag_value("a\\rb\"", 0), ("a\rb".to_string(), 5));
    same(read_tag_value("a\\xb\"", 0), ("a\\xb".to_string(), 5));
    same(read_tag_value("a\\", 0), ("a\\".to_string(), 2));
    same(read_tag_value("a\nb", 0), ("a".to_string(), 1));
    same(read_tag_value("a\rb", 0), ("a".to_string(), 1));
    same(read_tag_value("", 0), (String::new(), 0));
}

#[test]
fn header_reads_escapes_spaces_duplicates_and_results() {
    let text = "% escape\n  [Event \"A\"]\r\n\t[Event \"B\"]\n[FEN \"bad\"]\n[FEN \"other\"]\n[Variant \"Chess960\"]\n[Variant \"Standard\"]\n[Result \"1-0\"]\n1. e4 *";
    let header = read_header(text);
    same(&header.tags[0], &Tag::new("Event", "A"));
    same(header.tags.len(), 8);
    same(&header.leading_escapes, "% escape\n");
    truth(header.failure.is_some());
    same(header.outcome, Outcome::WhiteWins);
    same(header.movetext_start, text.find("1. e4").unwrap());
    same(header.line_start, true);
}

#[test]
fn header_only_headings_after_nonblank_content_stops() {
    let text = "[A \"1\"]x [B \"2\"]";
    let header = read_header(text);
    same(header.tags.len(), 1);
    same(header.movetext_start, 7);
    same(header.line_start, false);
    let empty = read_header("");
    same(empty.tags.len(), 0);
    same(empty.start, StartPosition::standard());
    same(empty.outcome, Outcome::Unknown);
    let comment = read_header("%x");
    same(comment.leading_escapes, "%x");
}

#[test]
fn header_results_and_variants() {
    for (value, outcome) in [
        ("1-0", Outcome::WhiteWins),
        ("0-1", Outcome::BlackWins),
        ("1/2-1/2", Outcome::Draw),
        ("*", Outcome::Unknown),
    ] {
        let header = read_header(&format!("[Result \"{value}\"]\n"));
        same(header.outcome, outcome);
    }
    let header = read_header("[Result \"draw\"]\n");
    same(header.outcome, Outcome::Unknown);
    let header =
        read_header("[Variant \"Fischer Random\"]\n[FEN \"8/8/8/8/8/8/8/4K2k w - - 0 1\"]\n");
    truth(header.failure.is_none());
    same(header.start.castling_mode(), CastlingMode::Chess960);
}

#[test]
fn build_start_handles_errors_and_fallbacks() {
    same(build_start(None, None).map(|s| s.is_standard()), Ok(true));
    let diff = build_start(Some(&("bad".to_string(), 7)), None);
    truth(matches!(diff, Err(HeaderFailure::InvalidFen { offset: 7 })));
    let variant = ("Crazyhouse".to_string(), 3);
    let unsupported = build_start(None, Some(&variant));
    truth(matches!(
        unsupported,
        Err(HeaderFailure::UnsupportedVariant { offset: 3 })
    ));
    let chess = ("Chess960".to_string(), 0);
    let built = build_start(None, Some(&chess)).unwrap();
    same(built.castling_mode(), CastlingMode::Chess960);
    let bad_chess_fen = ("bad".to_string(), 4);
    let err = build_start(Some(&bad_chess_fen), Some(&chess));
    truth(matches!(err, Err(HeaderFailure::InvalidFen { offset: 4 })));
    let valid_fen = ("8/8/8/8/8/8/8/4K2k w - - 0 1".to_string(), 0);
    let mode = build_start(Some(&valid_fen), Some(&chess)).unwrap();
    same(mode.castling_mode(), CastlingMode::Chess960);
    let direct = build_start(Some(&valid_fen), None).unwrap();
    same(direct.castling_mode(), CastlingMode::Standard);
    same(
        fallback_start(Some(&chess)).castling_mode(),
        CastlingMode::Chess960,
    );
    same(
        fallback_start(Some(&variant)).castling_mode(),
        CastlingMode::Standard,
    );
    same(fallback_start(None).castling_mode(), CastlingMode::Standard);
}

#[test]
fn variant_names_are_recognised_case_insensitively() {
    for name in [
        "",
        "Standard",
        "chess",
        " Chess960 ",
        "FischerRandom",
        "fischer random",
        "FISCHER-RANDOM",
    ] {
        truth(is_supported_variant(name));
    }
    truth(!is_supported_variant("Crazyhouse"));
    truth(!is_supported_variant("Atomic"));
    for name in [
        "Chess960",
        "fischerandom",
        "fischer random",
        "FISCHER-RANDOM",
    ] {
        truth(is_chess960(name));
    }
    truth(!is_chess960("Standard"));
    truth(!is_chess960(""));
}

#[test]
fn small_text_helpers_handle_boundaries() {
    same(skip_spaces(" \t x", 0), 3);
    same(skip_spaces("\t x", 0), 2);
    same(skip_spaces("x", 0), 0);
    same(skip_spaces("", 0), 0);
    same(line_end_after("ab\ncd", 0), 3);
    same(line_end_after("abc", 0), 3);
    same(char_len("ä", 0), 2);
    same(char_len("", 0), 0);
    same(char_at("ä", 0), Some('ä'));
    same(char_at("", 0), None);
    same(slice("abc", 0, 2), "ab");
    same(slice("abc", 2, 1), "");
    same(update_blank(true, ' '), true);
    same(update_blank(false, ' '), false);
    same(update_blank(false, '\n'), true);
}

#[test]
fn read_tags_matches_parsed_game_tags_including_start_tags_and_bom() {
    for pgn in [
        "[Event \"A\"]\n[White \"B\"]\n\n1. e4 *",
        "[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/8/4K3 w - - 0 1\"]\n\n1. Kf2 *",
        "\u{feff}[Event \"BOM\"]\n\n1. d4 *",
        "1. e4 *",
    ] {
        let parsed = crate::parse_pgn::parse_game(pgn);
        let tags = crate::parse_pgn::read_tags(pgn);
        assert_eq!(tags, parsed.tree.tags(), "{pgn}");
    }
}
