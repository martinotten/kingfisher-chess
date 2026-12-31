//! Behaviour tests for splitting, parsing, writing and tag handling.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use kingfisher_domain::game_tree::{GameTree, INITIAL_FEN, Outcome, StartPosition, Step, Tag};
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_game, parse_pgn, split_games};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::Position;

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn truth(value: bool) {
    assert!(value);
}

fn only_tree(pgn: &str) -> GameTree {
    let parsed = parse_game(pgn);
    truth(parsed.notes.is_empty());
    parsed.tree
}

fn sains(tree: &GameTree) -> Vec<String> {
    let mut out = Vec::new();
    for id in tree.main_line() {
        let node = tree.node(id).unwrap();
        if let Some(Step::Move(mv)) = node.step() {
            let parent = tree.node(node.parent().unwrap()).unwrap();
            out.push(shakmaty::san::SanPlus::from_move(parent.position().clone(), mv).to_string());
        } else if node.step() == Some(Step::Null) {
            out.push("--".to_string());
        }
    }
    out
}

fn reconstruct(text: &str, ranges: &[std::ops::Range<usize>]) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    for range in ranges {
        out.push_str(&text[cursor..range.start]);
        out.push_str(&text[range.start..range.end]);
        cursor = range.end;
    }
    out.push_str(&text[cursor..]);
    out
}

#[test]
fn split_games_handles_real_world_layouts_losslessly() {
    let text = "\u{feff}% escape line\r\n[Event \"A\"]\r\n[Result \"*\"]\r\n\r\n1. e4 {blank\r\n\r\nline [not a tag]} e5 ; comment [ also not a tag\r\n1... e5 *\r\n[Event \"B\"]\n\n1. d4 * 1. c4 *\n[Event \"C\"]\n[Result \"1-0\"]";
    let ranges = split_games(text);
    same(reconstruct(text, &ranges), text);
    let games: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
    same(games.len(), 4);
    truth(games[0].contains("[Event \"A\"]"));
    truth(games[0].ends_with("1... e5 *"));
    truth(games[1].starts_with("[Event \"B\"]"));
    truth(games[1].ends_with("1. d4 *"));
    same(games[2], "1. c4 *");
    truth(games[3].starts_with("[Event \"C\"]"));
    truth(games[3].ends_with("[Result \"1-0\"]"));
    let parsed = parse_pgn(text);
    same(parsed.len(), 4);
    same(parse_game(games[1]).tree.main_line().count(), 2);
}

#[test]
fn split_games_separates_header_only_games_and_tagless_games() {
    let text = "[Event \"A\"]\n\n[Event \"B\"]\n\n[Event \"C\"]\n\n1. e4 *\n\n1. d4 *";
    let ranges = split_games(text);
    same(reconstruct(text, &ranges), text);
    let games: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
    same(games.len(), 4);
    same(games[0], "[Event \"A\"]");
    same(games[1], "[Event \"B\"]");
    same(games[2], "[Event \"C\"]\n\n1. e4 *");
    same(games[3], "1. d4 *");
}

#[test]
fn parses_common_move_spellings_and_glyphs() {
    let tree = only_tree("1.e4!? $14 e5?! 2. Ng1-f3 Nc6 3. Bb5 a6 4. 0-0 *");
    same(sains(&tree), ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "O-O"]);
    let e4 = tree.children(tree.root()).unwrap()[0];
    same(tree.node(e4).unwrap().glyphs()[0].0, 5);
    same(tree.node(e4).unwrap().glyphs()[1].0, 14);
    let e5 = tree.children(e4).unwrap()[0];
    same(tree.node(e5).unwrap().glyphs()[0].0, 6);
}

#[test]
fn parses_uci_long_algebraic_and_disambiguation() {
    let tree = only_tree("1. e2e4 e7-e5 2. Ng1-f3 Nb8c6 3. Bf1-b5 Ng8-f6 4. 0-0 *");
    same(
        sains(&tree),
        ["e4", "e5", "Nf3", "Nc6", "Bb5", "Nf6", "O-O"],
    );
    let tree = only_tree("1. Nbc3 Nf6 2. Ngf3 *");
    same(sains(&tree), ["Nc3", "Nf6", "Nf3"]);
}

#[test]
fn parses_promotions_ep_and_castling_zeros() {
    let tree =
        only_tree("[FEN \"8/PP6/7k/8/8/8/6pp/4K3 w - - 0 1\"]\n\n1. a8Q g1=N 2. b8=Q h1=R *");
    same(sains(&tree), ["a8=Q", "g1=N", "b8=Q", "h1=R"]);
    let tree = only_tree("1. e4 e6 2. e5 d5 3. exd6 e.p. *");
    same(sains(&tree), ["e4", "e6", "e5", "d5", "exd6"]);
    let tree = only_tree("[FEN \"r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1\"]\n\n1. 0-0 0-0-0 *");
    same(sains(&tree), ["O-O", "O-O-O"]);
}

#[test]
fn parses_null_moves_and_their_notations() {
    for spelling in ["--", "Z0", "null", "pass"] {
        let tree = only_tree(&format!("1. e4 {spelling} 2. d4 *"));
        same(sains(&tree), ["e4", "--", "d4"]);
        let main: Vec<_> = tree.main_line().collect();
        let null = tree.node(main[2]).unwrap();
        same(null.step(), Some(Step::Null));
        truth(null.position().maybe_ep_square().is_none());
        same(null.position().turn(), shakmaty::Color::White);
    }
    let written = write_pgn(&only_tree("1. e4 -- *"), PgnOptions::default());
    truth(written.contains("--"));
    same(parse_game(&written).tree, only_tree("1. e4 -- *"));
}

#[test]
fn null_move_in_check_is_unread_with_a_note() {
    let pgn = "[FEN \"4k3/8/8/8/8/8/4r3/4K3 w - - 0 1\"]\n\n1. -- e5 *";
    let parsed = parse_game(pgn);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, pgn.find("--").unwrap());
    let root = parsed.tree.root();
    same(parsed.tree.node(root).unwrap().unread(), "-- e5");
    truth(parsed.tree.children(root).unwrap().is_empty());
}

#[test]
fn parses_all_result_tokens_and_move_numbers() {
    for (token, outcome) in [
        ("1-0", Outcome::WhiteWins),
        ("0-1", Outcome::BlackWins),
        ("1/2-1/2", Outcome::Draw),
        ("½-½", Outcome::Draw),
        ("*", Outcome::Unknown),
    ] {
        let tree = only_tree(&format!("1. e4 1... e5 {token}"));
        same(tree.outcome(), outcome);
        same(sains(&tree), ["e4", "e5"]);
    }
    let tree = only_tree("1.e4 1...e5 2.Nf3 2... Nc6 *");
    same(sains(&tree), ["e4", "e5", "Nf3", "Nc6"]);
    let tree = only_tree("1. e4 ... 1...e5 *");
    same(sains(&tree), ["e4", "e5"]);
}

#[test]
fn parse_game_strips_a_byte_order_mark() {
    let tree = only_tree("\u{feff}[Event \"Bom\"]\n\n1. e4 *");
    same(tree.tags()[0].value.as_str(), "Bom");
    same(sains(&tree), ["e4"]);
}

#[test]
fn tags_keep_order_duplicates_escapes_and_unicode() {
    let pgn = "[Event \"Cup \\\"A\\\"\"]\n[Event \"Second\"]\n[Custom \"C:\\\\path\"]\n[Unicode \"Über – ♞\"]\n[Broken \"unterminated\n\n1. e4 *";
    let tree = only_tree(pgn);
    let tags: Vec<(&str, &str)> = tree
        .tags()
        .iter()
        .map(|tag| (tag.name.as_str(), tag.value.as_str()))
        .collect();
    same(
        tags,
        [
            ("Event", "Cup \"A\""),
            ("Event", "Second"),
            ("Custom", "C:\\path"),
            ("Unicode", "Über – ♞"),
            ("Broken", "unterminated"),
        ],
    );
    let written = write_pgn(&tree, PgnOptions::default());
    same(only_tree(&written).tags(), tree.tags());
}

#[test]
fn unterminated_tag_value_does_not_swallow_moves_or_games() {
    let pgn = "[Event \"No closing quote\n\n1. e4 *";
    let tree = only_tree(pgn);
    same(tree.tags(), &[Tag::new("Event", "No closing quote")]);
    same(sains(&tree), ["e4"]);
}

#[test]
fn chess960_variant_and_fen_starts_round_trip() {
    let fen = "bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1";
    let pgn = format!(
        "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"{fen}\"]\n\n1. Ng3 Ng6 2. O-O O-O *"
    );
    let tree = only_tree(&pgn);
    same(
        tree.start().castling_mode(),
        shakmaty::CastlingMode::Chess960,
    );
    same(sains(&tree), ["Ng3", "Ng6", "O-O", "O-O"]);
    same(only_tree(&write_pgn(&tree, PgnOptions::default())), tree);
    let forced =
        StartPosition::from_fen_with_mode(INITIAL_FEN, shakmaty::CastlingMode::Chess960).unwrap();
    let built = GameTree::new(forced);
    let text = write_pgn(&built, PgnOptions::default());
    truth(text.contains("[Variant \"Chess960\"]"));
    truth(text.contains("[SetUp \"1\"]"));
    truth(text.contains(&format!("[FEN \"{INITIAL_FEN}\"]")));
    same(only_tree(&text).start(), built.start());
}

#[test]
fn nonstandard_start_writes_setup_and_fen_tags() {
    let start = StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap();
    let mut tree = GameTree::new(start);
    let root = tree.root();
    let mv = shakmaty::uci::UciMove::from_ascii(b"e2e3")
        .unwrap()
        .to_move(tree.start().position())
        .unwrap();
    tree.add_step(root, Step::Move(mv)).unwrap();
    let text = write_pgn(&tree, PgnOptions::default());
    truth(text.starts_with("[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/4K3/7k w - - 0 1\"]\n\n"));
    same(only_tree(&text), tree);
}

#[test]
fn invalid_fen_and_unsupported_variant_keep_movetext_as_unread() {
    let bad_fen = "[Event \"Bad\"]\n[FEN \"not-a-fen\"]\n\n1. e4 *";
    let parsed = parse_game(bad_fen);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, bad_fen.find("not-a-fen").unwrap());
    let root = parsed.tree.root();
    same(parsed.tree.node(root).unwrap().unread(), "1. e4 *");
    truth(parsed.tree.children(root).unwrap().is_empty());
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    same(parse_game(&written).tree, parsed.tree);
    let crazy = "[Event \"C\"]\n[Variant \"Crazyhouse\"]\n\n1. e4 *";
    let parsed = parse_game(crazy);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, crazy.find("Crazyhouse").unwrap());
    same(
        parsed.tree.node(parsed.tree.root()).unwrap().unread(),
        "1. e4 *",
    );
    same(
        parse_game(&write_pgn(&parsed.tree, PgnOptions::default())).tree,
        parsed.tree,
    );
}

#[test]
fn illegal_move_ends_only_its_variation_line() {
    let pgn = "1. e4 e5 (1... c5 2. Qh5 Ke7 3. Nf3) 2. Nf3 *";
    let parsed = parse_game(pgn);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, pgn.find("Ke7").unwrap());
    let tree = parsed.tree;
    same(sains(&tree), ["e4", "e5", "Nf3"]);
    let e4 = tree.children(tree.root()).unwrap()[0];
    let c5 = tree.children(e4).unwrap()[1];
    let qh5 = tree.children(c5).unwrap()[0];
    same(tree.node(qh5).unwrap().unread(), "Ke7 3. Nf3");
    same(
        parse_game(&write_pgn(&tree, PgnOptions::default())).tree,
        tree,
    );
}

#[test]
fn percent_escape_lines_are_kept_as_unread() {
    let pgn = "1. e4\n% escaped text\n1... e5 *";
    let tree = only_tree(pgn);
    same(sains(&tree), ["e4", "e5"]);
    let e4 = tree.children(tree.root()).unwrap()[0];
    same(tree.node(e4).unwrap().unread(), "% escaped text\n");
    let written = write_pgn(&tree, PgnOptions::default());
    same(only_tree(&written), tree);
}

#[test]
fn write_options_switch_comments_glyphs_variations_and_markup() {
    let tree = only_tree("1. e4 {[%eval 0.3] best} $1 e5 (1... c5 2. Nf3) 2. Nf3 *");
    let full = write_pgn(&tree, PgnOptions::default());
    truth(full.contains("{best}") || full.contains("{[%eval 0.3] best}"));
    truth(full.contains("$1"));
    truth(full.contains("(1... c5 2. Nf3)"));
    let plain = write_pgn(
        &tree,
        PgnOptions {
            comments: false,
            glyphs: false,
            variations: false,
            extra_markups: false,
        },
    );
    truth(!plain.contains("best") && !plain.contains("$1") && !plain.contains("(1..."));
    let markup_only = write_pgn(
        &tree,
        PgnOptions {
            comments: false,
            glyphs: true,
            variations: true,
            extra_markups: true,
        },
    );
    truth(markup_only.contains("[%eval 0.3]") && !markup_only.contains("best"));
    let text_only = write_pgn(
        &tree,
        PgnOptions {
            comments: true,
            glyphs: false,
            variations: false,
            extra_markups: false,
        },
    );
    truth(text_only.contains("{best}") && !text_only.contains("[%eval"));
    truth(text_only.contains("Nf3"));
}

#[test]
fn comment_with_closing_brace_uses_semicolon_lines_losslessly() {
    let mut editor = kingfisher_domain::edit_tree::Editor::new(only_tree("1. e4 *"));
    let e4 = editor.tree().children(editor.tree().root()).unwrap()[0];
    let comment = "first } line\r\nsecond ; line\n third";
    editor
        .apply(kingfisher_domain::edit_tree::Edit::SetComment {
            node: e4,
            text: comment.into(),
        })
        .unwrap();
    let tree = editor.tree().clone();
    let written = write_pgn(&tree, PgnOptions::default());
    truth(written.contains(';'));
    let reparsed = parse_game(&written);
    truth(reparsed.notes.is_empty());
    same(&reparsed.tree, &tree);
    same(reparsed.tree.node(e4).unwrap().comments(), [comment]);
}

#[test]
fn two_semicolon_comments_stay_separate() {
    let tree = only_tree("1. e4 ; a}\n\n; b}\n e5 *");
    let e4 = tree.children(tree.root()).unwrap()[0];
    same(tree.node(e4).unwrap().comments(), ["a}", "b}"]);
    let written = write_pgn(&tree, PgnOptions::default());
    let reparsed = parse_game(&written);
    truth(reparsed.notes.is_empty());
    same(reparsed.tree, tree);
}

#[test]
fn movetext_wraps_at_eighty_columns_without_breaking_comments() {
    let long_line = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 11. Nbd2 Bb7 12. Bc2 Re8 13. Nf1 Bf8 14. Ng3 g6 15. a4 c5 *";
    let tree = only_tree(long_line);
    let written = write_pgn(&tree, PgnOptions::default());
    for line in written.lines() {
        truth(line.chars().count() <= 80);
    }
    let commented = only_tree(
        "1. e4 {a very long comment that must stay on one line because comments are never split by the writer at all} e5 *",
    );
    let written = write_pgn(&commented, PgnOptions::default());
    let line = written
        .lines()
        .find(|line| line.contains("very long comment"))
        .unwrap();
    truth(line.contains("at all}"));
    same(only_tree(&written), commented);
}

#[test]
fn unread_text_is_written_after_variations_and_round_trips() {
    let pgn = "1. e4 (1. d4 d5) Xx5 2. Nf3 *";
    let parsed = parse_game(pgn);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().unread(), "Xx5 2. Nf3");
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    let variation = written.find("(1. d4 d5)").unwrap();
    let unread = written.find("Xx5").unwrap();
    truth(variation < unread);
    let reparsed = parse_game(&written);
    same(reparsed.tree, parsed.tree);
}

#[test]
fn harmless_unknown_tokens_become_comments_and_continue() {
    let pgn = "1. e4 $300 N +/- =/+ +/= -/+ D e5 *";
    let parsed = parse_game(pgn);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    let e5 = parsed.tree.children(e4).unwrap()[0];
    same(parsed.tree.node(e5).unwrap().step().is_some(), true);
    same(parsed.tree.node(e4).unwrap().unread(), "");
    same(
        parsed.tree.node(e4).unwrap().comments().to_vec(),
        vec!["$300".to_string(), "D".to_string()],
    );
    let glyphs: Vec<u8> = parsed
        .tree
        .node(e4)
        .unwrap()
        .glyphs()
        .iter()
        .map(|glyph| glyph.0)
        .collect();
    same(glyphs, vec![146, 16, 15, 14, 17]);
    same(parsed.notes.len(), 2);
    same(parsed.notes[0].offset, pgn.find("$300").unwrap());
    same(parsed.notes[1].offset, pgn.find("D e5").unwrap());
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    same(only_tree(&written), parsed.tree);
}

#[test]
fn move_shaped_illegal_text_still_ends_its_line() {
    for word in ["Xx5", "Qz9", "Ke3"] {
        let pgn = format!("1. e4 {word} 2. Nf3 *");
        let parsed = parse_game(&pgn);
        let root = parsed.tree.root();
        let e4 = parsed.tree.children(root).unwrap()[0];
        same(
            parsed.tree.node(e4).unwrap().unread(),
            format!("{word} 2. Nf3"),
        );
        truth(parsed.tree.children(e4).unwrap().is_empty());
        same(parsed.notes.len(), 1);
        same(parsed.notes[0].offset, pgn.find(word).unwrap());
    }
}

#[test]
fn accepts_shorthand_results_and_trailing_dots() {
    for (token, outcome) in [
        ("1/2", Outcome::Draw),
        ("1-0.", Outcome::WhiteWins),
        ("0-1.", Outcome::BlackWins),
        ("1/2-1/2.", Outcome::Draw),
        ("*.", Outcome::Unknown),
    ] {
        let pgn = format!("1. e4 {token}");
        let parsed = parse_game(&pgn);
        truth(parsed.notes.is_empty());
        same(parsed.tree.outcome(), outcome);
        same(sains(&parsed.tree), ["e4"]);
    }
    let text = "1. e4 1-0.\n\n[Event \"B\"]\n\n1. d4 *";
    let games = parse_pgn(text);
    same(games.len(), 2);
    same(games[0].tree.outcome(), Outcome::WhiteWins);
    same(games[1].tree.tags()[0].value.as_str(), "B");
}

#[test]
fn trailing_comments_after_result_stay_with_the_previous_game() {
    let text = "[White \"A\"]\n\n1. e4 1-0 {resigned}\n\n[White \"B\"]\n\n1. d4 0-1";
    let ranges = split_games(text);
    same(ranges.len(), 2);
    truth(text[ranges[0].clone()].contains("{resigned}"));
    truth(!text[ranges[0].clone()].contains("[White \"B\"]"));
    let games = parse_pgn(text);
    same(games.len(), 2);
    let a_e4 = games[0].tree.children(games[0].tree.root()).unwrap()[0];
    same(games[0].tree.node(a_e4).unwrap().comments(), ["resigned"]);
    same(games[1].tree.tags()[0].value.as_str(), "B");
    same(sains(&games[1].tree), ["d4"]);
    for game in &games {
        let written = write_pgn(&game.tree, PgnOptions::default());
        same(&only_tree(&written), &game.tree);
    }
    let plain = parse_game("1. e4 1-0 {resigned} ; note");
    let e4 = plain.tree.children(plain.tree.root()).unwrap()[0];
    same(
        plain.tree.node(e4).unwrap().comments().to_vec(),
        vec!["resigned".to_string(), "note".to_string()],
    );
}

#[test]
fn unterminated_comment_stops_before_next_games_tag_line() {
    let text = "[Event \"A\"]\n\n1. e4 {unterminated\n\n[Event \"B\"]\n\n1. d4 *";
    let ranges = split_games(text);
    same(ranges.len(), 2);
    truth(!text[ranges[0].clone()].contains("[Event \"B\"]"));
    truth(text[ranges[1].clone()].starts_with("[Event \"B\"]"));
    let games = parse_pgn(text);
    same(games.len(), 2);
    same(games[0].notes.len(), 1);
    same(games[0].notes[0].kind, ParseNoteKind::UnterminatedComment);
    same(games[0].notes[0].offset, text.find('{').unwrap());
    let e4 = games[0].tree.children(games[0].tree.root()).unwrap()[0];
    same(games[0].tree.node(e4).unwrap().comments(), ["unterminated"]);
    truth(games[1].notes.is_empty());
    same(sains(&games[1].tree), ["d4"]);
    let written = write_pgn(&games[0].tree, PgnOptions::default());
    same(&only_tree(&written), &games[0].tree);
}

#[test]
fn trailing_comment_after_result_survives_an_illegal_line() {
    let pgn = "1. e4 Xx5 1-0 {resigned}";
    let parsed = parse_game(pgn);
    same(parsed.notes.len(), 1);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(parsed.tree.node(e4).unwrap().unread(), "Xx5");
    same(parsed.tree.node(e4).unwrap().comments(), ["resigned"]);
    same(parsed.tree.outcome(), Outcome::WhiteWins);
    let written = write_pgn(&parsed.tree, PgnOptions::default());
    same(&parse_game(&written).tree, &parsed.tree);
}

#[test]
fn pawn_capture_without_x_and_annotation_words_still_parse() {
    let tree = only_tree("1. e4 e6 2. e5 d5 3. ed6 *");
    same(sains(&tree), ["e4", "e6", "e5", "d5", "exd6"]);
    let pgn = "1. e4 Book max D e5 *";
    let parsed = parse_game(pgn);
    let e4 = parsed.tree.children(parsed.tree.root()).unwrap()[0];
    same(sains(&parsed.tree), ["e4", "e5"]);
    same(
        parsed.tree.node(e4).unwrap().comments().to_vec(),
        vec!["Book".to_string(), "max".to_string(), "D".to_string()],
    );
    same(parsed.notes.len(), 3);
}

#[test]
fn byte_order_mark_offsets_and_leading_escapes_are_preserved() {
    let pgn = "\u{feff}1. e4 Xx5 *";
    let parsed = parse_game(pgn);
    same(parsed.notes.len(), 1);
    same(parsed.notes[0].offset, pgn.find("Xx5").unwrap());
    let escape_pgn = "% escape\n1. e4 *";
    let escape_tree = only_tree(escape_pgn);
    same(
        escape_tree.node(escape_tree.root()).unwrap().unread(),
        "% escape\n",
    );
    let written = write_pgn(&escape_tree, PgnOptions::default());
    same(only_tree(&written), escape_tree);
}
