use shakmaty::{CastlingMode, Chess, FromSetup, Role, Setup, Square};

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

fn san_to_move(pos: &Chess, candidate: &str) -> Option<shakmaty::Move> {
    match try_san(pos, candidate) {
        SanAttempt::Move(mv) => Some(mv),
        SanAttempt::Illegal | SanAttempt::NotSan => None,
    }
}

fn start() -> Chess {
    Chess::new()
}

fn position(fen: &str) -> Chess {
    let parsed = shakmaty::fen::Fen::from_ascii(fen.as_bytes()).unwrap();
    let mode = CastlingMode::detect(parsed.as_setup());
    parsed.into_position::<Chess>(mode).unwrap()
}

#[test]
fn strip_move_number_handles_all_forms() {
    same(strip_move_number("1.e4"), "e4");
    same(strip_move_number("12...Nf3"), "Nf3");
    same(strip_move_number("3..."), "");
    same(strip_move_number("...e5"), "e5");
    same(strip_move_number("…Nf3"), "Nf3");
    same(strip_move_number("..."), "");
    same(strip_move_number("e4"), "e4");
    same(strip_move_number("0-0"), "0-0");
    same(strip_move_number("123"), "123");
    same(strip_move_number("½-½"), "½-½");
}

#[test]
fn strip_glyphs_recognises_every_suffix() {
    same(strip_glyphs("e4"), ("e4", vec![]));
    same(strip_glyphs("e4!"), ("e4", vec![Glyph(1)]));
    same(strip_glyphs("e4?"), ("e4", vec![Glyph(2)]));
    same(strip_glyphs("e4!!"), ("e4", vec![Glyph(3)]));
    same(strip_glyphs("e4??"), ("e4", vec![Glyph(4)]));
    same(strip_glyphs("e4!?"), ("e4", vec![Glyph(5)]));
    same(strip_glyphs("e4?!"), ("e4", vec![Glyph(6)]));
    same(strip_glyphs("e4!?!"), ("e4", vec![Glyph(1), Glyph(6)]));
    same(strip_glyphs("!!"), ("", vec![Glyph(3)]));
    same(strip_glyphs("!?"), ("", vec![Glyph(5)]));
}

#[test]
fn parse_glyph_maps_all_symbols_and_rejects_unknown() {
    let pairs = [
        ("!", 1),
        ("?", 2),
        ("!!", 3),
        ("??", 4),
        ("!?", 5),
        ("?!", 6),
        ("□", 7),
        ("⊗", 9),
        ("=", 10),
        ("∞", 13),
        ("⩲", 14),
        ("⩱", 15),
        ("±", 16),
        ("∓", 17),
        ("+-", 18),
        ("-+", 19),
        ("⨀", 22),
        ("↑↑", 32),
        ("↑", 36),
        ("→", 40),
        ("=∞", 44),
        ("⇆", 132),
        ("⊕", 138),
        ("∆", 140),
        ("N", 146),
        ("+/-", 16),
        ("+/=", 14),
        ("=/+", 15),
        ("-/+", 17),
    ];
    for (symbol, number) in pairs {
        same(parse_glyph(symbol), Some(Glyph(number)));
    }
    same(parse_glyph("x"), None);
    same(parse_glyph(""), None);
    same(parse_glyph("D"), None);
}

#[test]
fn parse_dollar_glyph_checks_syntax_and_range() {
    same(parse_dollar_glyph("$0"), Some(Glyph(0)));
    same(parse_dollar_glyph("$14"), Some(Glyph(14)));
    same(parse_dollar_glyph("$255"), Some(Glyph(255)));
    same(parse_dollar_glyph("$"), None);
    same(parse_dollar_glyph("$x"), None);
    same(parse_dollar_glyph("$1a"), None);
    same(parse_dollar_glyph("$256"), None);
    same(parse_dollar_glyph("$999999"), None);
    same(parse_dollar_glyph("14"), None);
}

#[test]
fn markers_and_null_tokens() {
    for marker in ["e.p.", "ep", "e.p"] {
        truth(is_ep_marker(marker));
    }
    truth(!is_ep_marker("epx"));
    let pos = start();
    for token in ["--", "Z0", "z0", "null", "NULL", "pass", "Pass"] {
        same(parse_step(&pos, token), Some(Step::Null));
    }
    same(
        parse_step(&pos, "e4"),
        Some(Step::Move(parse_move(&pos, "e4").unwrap())),
    );
    same(parse_step(&pos, "zzz"), None);
}

#[test]
fn san_candidates_cover_castling_promotion_and_pawn_capture() {
    same(san_candidates("e4"), vec!["e4"]);
    same(san_candidates("0-0"), vec!["0-0", "O-O"]);
    same(san_candidates("e8Q"), vec!["e8Q", "e8=Q"]);
    let odd = san_candidates("0-8Q");
    truth(odd.contains(&"0-8Q".to_string()));
    truth(odd.contains(&"0-8=Q".to_string()));
    truth(odd.contains(&"O-8=Q".to_string()));
    same(san_candidates("ed5"), vec!["ed5", "exd5"]);
    same(san_candidates("ee5"), vec!["ee5"]);
    same(san_candidates("e5"), vec!["e5"]);
    same(san_candidates("1d5"), vec!["1d5"]);
    same(san_candidates("ed"), vec!["ed"]);
    same(san_candidates("exd5"), vec!["exd5"]);
}

#[test]
fn san_to_move_rejects_null_and_illegal() {
    let pos = start();
    same(san_to_move(&pos, "--"), None);
    same(san_to_move(&pos, "e5"), None);
    same(san_to_move(&pos, "Zz"), None);
    truth(san_to_move(&pos, "e4").is_some());
    truth(san_to_move(&pos, "0-0").is_none());
}

#[test]
fn lan_parser_handles_uci_long_algebraic_and_roles() {
    let pos = start();
    truth(lan_to_move(&pos, "e2e4").is_some());
    truth(lan_to_move(&pos, "e2-e4").is_some());
    truth(lan_to_move(&pos, "Ng1-f3").is_some());
    truth(lan_to_move(&pos, "Ng1f3+").is_some());
    truth(lan_to_move(&pos, "Nb1c3").is_some());
    same(lan_to_move(&pos, "Qg1f3"), None);
    same(lan_to_move(&pos, "e2e9"), None);
    same(lan_to_move(&pos, "e2e4x"), None);
    same(lan_to_move(&pos, "e2e4qq"), None);
    same(lan_to_move(&pos, "e2e4b"), None);
    same(lan_to_move(&pos, ""), None);
    same(lan_to_move(&pos, "a1a1"), None);
    same(lan_to_move(&pos, "Ke2e4"), None);
    same(lan_to_move(&pos, "Qe2e4"), None);
    let promo = position("8/P7/8/8/8/8/8/K6k w - - 0 1");
    truth(lan_to_move(&promo, "a7a8q").is_some());
    truth(lan_to_move(&promo, "a7-a8q").is_some());
    truth(lan_to_move(&promo, "Pa7a8q").is_none());
}

#[test]
fn piece_prefix_and_promotion_normalisation() {
    same(split_piece_prefix(""), (None, ""));
    same(split_piece_prefix("Ke1e2"), (Some(Role::King), "e1e2"));
    same(split_piece_prefix("Qd1d4"), (Some(Role::Queen), "d1d4"));
    same(split_piece_prefix("Ra1a2"), (Some(Role::Rook), "a1a2"));
    same(split_piece_prefix("Bf1b5"), (Some(Role::Bishop), "f1b5"));
    same(split_piece_prefix("Ng1f3"), (Some(Role::Knight), "g1f3"));
    same(split_piece_prefix("Nf3"), (Some(Role::Knight), "f3"));
    same(split_piece_prefix("Xa1b2"), (None, "Xa1b2"));
    truth(looks_like_square("a1"));
    truth(looks_like_square("h8"));
    truth(!looks_like_square("i1"));
    truth(!looks_like_square("a9"));
    same(normalize_promotion_case("e7e8q"), Some("e7e8q".into()));
    same(normalize_promotion_case("e7e8Q"), Some("e7e8q".into()));
    same(normalize_promotion_case("e7e8"), Some("e7e8".into()));
    same(normalize_promotion_case("e7e8x"), None);
    same(normalize_promotion_case("e7e"), None);
    same(normalize_promotion_case("e7e8qq"), None);
}

#[test]
fn promotion_without_equals_parses_on_board() {
    let pos = position("8/P7/8/8/8/8/8/K6k w - - 0 1");
    truth(parse_step(&pos, "a8Q").is_some());
    truth(parse_step(&pos, "a8=Q").is_some());
    let bad = position("8/P7/8/8/8/8/8/K6k w - - 0 1");
    same(parse_step(&bad, "a8X"), None);
}

#[test]
fn invalid_setup_position_is_rejected_by_builder() {
    let setup = Setup::empty();
    truth(Chess::from_setup(setup, CastlingMode::Standard).is_err());
    let _ = Square::A1;
}

#[test]
fn pawn_capture_tolerance_checks_every_condition() {
    same(add_pawn_capture("ed5"), Some("exd5".to_string()));
    same(add_pawn_capture("ed8Q"), Some("exd8Q".to_string()));
    same(add_pawn_capture("e"), None);
    same(add_pawn_capture("ed"), None);
    same(add_pawn_capture("i5"), None);
    same(add_pawn_capture("e55"), None);
    same(add_pawn_capture("ee5"), None);
    same(add_pawn_capture("exd5"), None);
}

#[test]
fn promotion_letters_and_ranks_are_normalised() {
    for letter in ['Q', 'R', 'B', 'N'] {
        let word = format!("e8{letter}");
        let candidates = san_candidates(&word);
        same(candidates.len(), 2);
        same(candidates[1].as_str(), format!("e8={letter}").as_str());
    }
    same(san_candidates("e8q"), vec!["e8q"]);
    same(san_candidates("e1Q"), vec!["e1Q", "e1=Q"]);
    same(san_candidates("Qe8"), vec!["Qe8"]);
    same(san_candidates("Nf8=Q"), vec!["Nf8=Q"]);
    same(san_candidates("Q"), vec!["Q"]);
}

#[test]
fn compact_lan_accepts_expected_lengths_and_separators() {
    same(compact_lan("e2e4"), Some("e2e4".to_string()));
    same(compact_lan("e2-e4"), Some("e2e4".to_string()));
    same(compact_lan("e2xe4"), Some("e2e4".to_string()));
    same(compact_lan("a7-a8q"), Some("a7a8q".to_string()));
    same(compact_lan("a7a8q"), Some("a7a8q".to_string()));
    same(compact_lan("e2e4qq"), Some("e2e4qq".to_string()));
    same(compact_lan("abc"), None);
    same(compact_lan("abcdefg"), None);
}

#[test]
fn looks_like_move_classifies_castling_and_words() {
    for word in [
        "O-O", "O-O-O", "0-0", "0-0-0", "O-O+", "O-O-O#", "0-0+", "0-0-0#", "e4", "Nf3", "Xx5",
        "Qz9", "e8=Q", "d9",
    ] {
        truth(looks_like_move(word));
    }
    for word in ["", "D", "Book", "max", "=", "=/", "+/-", "$300"] {
        truth(!looks_like_move(word));
    }
}
