use kingfisher_domain::edit_tree::{Edit, Editor, Shape, ShapeBrush};
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, Outcome, StartPosition, Step};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use proptest::prelude::*;
use shakmaty::{Chess, Move, Position, Square};

use super::{StoreError, StoredColumns, StoredRow, encode_parsed_tree, encode_tags, position_hash};

fn encode_pgn(pgn: &str) -> Result<super::StoredGame, StoreError> {
    let parsed = parse_game(pgn);
    encode_parsed_tree(&parsed.tree)
}

fn encode_tree(tree: &GameTree) -> Result<super::StoredGame, StoreError> {
    let written = write_pgn(tree, PgnOptions::default());
    encode_pgn(&written)
}

const CASES: &str = include_str!("../../../../domain/tests/fixtures/cases.json");
const CORPUS: &str = include_str!("../../../../domain/tests/fixtures/corpus.jsonl");

#[test]
fn every_fixture_and_corpus_game_round_trips_through_storage() {
    let root: serde_json::Value = serde_json::from_str(CASES).unwrap();
    let fixtures = root["fixtures"].as_array().unwrap();
    assert_eq!(fixtures.len(), 14);
    for fixture in fixtures {
        check_pgn_round_trip(fixture["input"]["pgn"].as_str().unwrap());
    }
    let mut lines = 0;
    for line in CORPUS.lines() {
        let entry: serde_json::Value = serde_json::from_str(line).unwrap();
        check_pgn_round_trip(entry[0].as_str().unwrap());
        lines += 1;
    }
    assert_eq!(lines, 250);
}

fn check_pgn_round_trip(pgn: &str) {
    let parsed = parse_game(pgn);
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    let written = stored.to_pgn().unwrap();
    let reopened = parse_game(&written);
    assert_eq!(reopened.tree, parsed.tree, "round trip changed {pgn}");
    assert_eq!(stored.to_tree().unwrap(), parsed.tree);
}

#[test]
fn move_bytes_follow_the_defined_order_and_decode_back() {
    let cases: [(&str, &[u8]); 7] = [
        ("1. e4 *", &[13]),
        ("1. d4 *", &[11]),
        (
            "[SetUp \"1\"]\n[FEN \"r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1\"]\n\n1. O-O-O *",
            &[10],
        ),
        (
            "[SetUp \"1\"]\n[FEN \"r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1\"]\n\n1. O-O *",
            &[13],
        ),
        (
            "[SetUp \"1\"]\n[FEN \"rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3\"]\n\n3. exd6 *",
            &[29],
        ),
        (
            "[SetUp \"1\"]\n[FEN \"8/P7/8/8/8/8/7k/4K3 w - - 0 1\"]\n\n1. a8=Q *",
            &[8],
        ),
        (
            "[SetUp \"1\"]\n[FEN \"8/P7/8/8/8/8/7k/4K3 w - - 0 1\"]\n\n1. a8=N *",
            &[5],
        ),
    ];
    for (pgn, expected) in cases {
        let parsed = parse_game(pgn);
        let stored = encode_parsed_tree(&parsed.tree).unwrap();
        assert_eq!(stored.moves, expected, "{pgn}");
        assert_eq!(stored.to_tree().unwrap(), parsed.tree, "{pgn}");
    }
    let chess960 = "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. O-O *";
    let parsed = parse_game(chess960);
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    assert_eq!(stored.moves, &[2]);
    assert_eq!(stored.to_tree().unwrap(), parsed.tree);
}

#[test]
fn a_plain_game_uses_one_move_byte_and_no_movetext() {
    let pgn = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n[WhiteElo \" 2100 \"]\n[BlackElo \"?\"]\n[Date \"2024.??.??\"]\n[TimeControl \"300+3\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0";
    let parsed = parse_game(pgn);
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    assert!(stored.movetext.is_none());
    check_plain_columns(&stored);
    check_plain_tags(&stored);
    check_plain_positions(&stored);
    assert_eq!(stored.to_tree().unwrap(), parsed.tree);
    let written = stored.to_pgn().unwrap();
    assert!(written.contains("[White \"A\"]"));
    assert!(written.contains("1. e4 e5 2. Nf3 Nc6 1-0"));
}

fn check_plain_columns(stored: &super::StoredGame) {
    assert_eq!(stored.moves.len(), 4);
    assert_eq!(stored.ply_count, 4);
    assert_eq!(stored.white.as_deref(), Some("A"));
    assert_eq!(stored.white_rating, Some(2100));
    assert_eq!(stored.black.as_deref(), Some("B"));
    assert_eq!(stored.black_rating, None);
    assert_eq!(stored.start_fen, None);
}

fn check_plain_tags(stored: &super::StoredGame) {
    assert_eq!(stored.event.as_deref(), Some("E"));
    assert_eq!(stored.time_control.as_deref(), Some("300+3"));
    assert_eq!(stored.date.as_deref(), Some("2024.??.??"));
    assert_eq!(stored.date_key, 20_240_000);
    assert_eq!(stored.outcome, Outcome::WhiteWins);
    assert_eq!(stored.result(), "1-0");
}

fn check_plain_positions(stored: &super::StoredGame) {
    let positions = stored.positions().unwrap();
    assert_eq!(positions.len(), 5);
    assert_eq!(position_hash(&Chess::default()), 0x1691_fc9c);
    assert_eq!(positions[0].hash, position_hash(&Chess::default()));
    assert_eq!(positions[0].next_move, stored.moves[0]);
    assert_eq!(positions[4].next_move, super::NO_MOVE_BYTE);
}

#[test]
fn a_game_starting_with_black_keeps_move_numbers_and_setup_position() {
    let pgn = "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/4K3/7k b - - 0 40\"]\n[Result \"*\"]\n\n40... Kg2 41. Ke3 *";
    let parsed = parse_game(pgn);
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    assert!(stored.start_fen.is_some());
    let written = stored.to_pgn().unwrap();
    assert!(written.contains("40... Kg2 41. Ke3 *"));
    assert_eq!(parse_game(&written).tree, parsed.tree);
}

#[test]
fn filter_columns_use_the_first_tag_and_parse_dates() {
    let pgn = "[Event \"Event\"]\n[Site \"Site\"]\n[Round \"3\"]\n[White \"First\"]\n[White \"Second\"]\n[WhiteTitle \"GM\"]\n[WhiteElo \"-5\"]\n[Black \"Other\"]\n[BlackTitle \"IM\"]\n[BlackElo \"2300\"]\n[Date \"2024.05\"]\n[TimeControl \"60+0\"]\n\n1. e4 *";
    let stored = encode_pgn(pgn).unwrap();
    check_white_columns(&stored);
    check_black_and_metadata(&stored, pgn);
}

fn check_white_columns(stored: &super::StoredGame) {
    assert_eq!(stored.white.as_deref(), Some("First"));
    let tags = stored.tags().unwrap();
    assert_eq!(tags.len(), 12);
    assert_eq!(tags[3].value, "First");
    assert_eq!(tags[4].value, "Second");
    assert_eq!(stored.white_title.as_deref(), Some("GM"));
    assert_eq!(stored.white_rating, None);
    assert_eq!(
        encode_pgn("[WhiteElo \"0\"]\n\n*").unwrap().white_rating,
        None
    );
}

fn check_black_and_metadata(stored: &super::StoredGame, pgn: &str) {
    assert_eq!(stored.black.as_deref(), Some("Other"));
    assert_eq!(stored.black_title.as_deref(), Some("IM"));
    assert_eq!(stored.black_rating, Some(2300));
    assert_eq!(stored.event.as_deref(), Some("Event"));
    assert_eq!(stored.site.as_deref(), Some("Site"));
    check_extra_columns(stored, pgn);
}

fn check_extra_columns(stored: &super::StoredGame, pgn: &str) {
    assert_eq!(stored.round.as_deref(), Some("3"));
    assert_eq!(stored.date.as_deref(), Some("2024.05"));
    assert_eq!(stored.date_key, 20_240_500);
    assert_eq!(stored.time_control.as_deref(), Some("60+0"));
    assert_eq!(stored.fingerprint, encode_pgn(pgn).unwrap().fingerprint);
}

#[test]
fn date_keys_cover_partial_and_invalid_dates() {
    let cases = [
        ("2024.05.06", 20_240_506),
        ("2024-05-06", 20_240_506),
        ("2024", 20_240_000),
        ("2024.??", 20_240_000),
        ("????.??.??", 0),
        ("", 0),
        ("2024.05.06.07", 20_240_506),
        ("999999999999.01.02", 102),
        ("4294967295.99999999.4294967295", 0),
        ("2024.05.32", 20_240_500),
        ("2024.13.01", 20_240_001),
        ("0000.05.06", 506),
        ("9999.12.31", 99_991_231),
    ];
    for (date, key) in cases {
        let stored = encode_pgn(&format!("[Date \"{date}\"]\n\n*")).unwrap();
        assert_eq!(stored.date_key, key, "date {date}");
    }
}

#[test]
fn non_plain_games_keep_comments_glyphs_variations_shapes_and_unread() {
    let pgns = [
        "1. e4 {a comment} e5 *",
        "1. e4 (1. d4 d5) e5 *",
        "1. e4 $1 $255 e5 *",
        "1. e4 {[%cal Ge2e4] [%csl Re4]} e5 *",
        "1. e4 Ke3 2. d4 *",
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/4K3/7k b - - 0 40\"]\n\n40... Kg2 *",
        "{root only} *",
        "*",
    ];
    for pgn in pgns {
        let parsed = parse_game(pgn);
        let stored = encode_parsed_tree(&parsed.tree).unwrap();
        if pgn.contains('{') || pgn.contains('(') || pgn.contains('$') || pgn.contains("Ke3") {
            assert!(stored.movetext.is_some(), "{pgn}");
        }
        assert_eq!(stored.to_tree().unwrap(), parsed.tree, "{pgn}");
    }
}

#[test]
fn null_moves_and_repeated_positions_are_stored() {
    let parsed = parse_game("1. e4 -- 2. d4 *");
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    assert_eq!(stored.moves.len(), 3);
    assert!(stored.moves.contains(&super::NO_MOVE_BYTE));
    assert_eq!(stored.to_tree().unwrap(), parsed.tree);

    let repeated = parse_game("1. Nf3 Nf6 2. Ng1 Ng8 *");
    let stored = encode_parsed_tree(&repeated.tree).unwrap();
    assert_eq!(stored.moves.len(), 4);
    assert_eq!(stored.positions().unwrap().len(), 4);
    assert_eq!(stored.to_tree().unwrap(), repeated.tree);
}

#[test]
fn chess960_and_setup_starts_keep_their_tags_and_position() {
    let pgns = [
        "[Variant \"Chess960\"]\n[SetUp \"1\"]\n[FEN \"bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1\"]\n\n1. e4 *",
        "[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 3\"]\n\n3... Nc6 *",
    ];
    for pgn in pgns {
        let parsed = parse_game(pgn);
        let stored = encode_parsed_tree(&parsed.tree).unwrap();
        assert!(stored.start_fen.is_some());
        assert_eq!(stored.to_tree().unwrap(), parsed.tree);
    }
}

#[test]
fn an_arbitrary_tree_is_normalised_before_storage() {
    let tree = GameTree::new(StartPosition::from_fen("8/8/8/8/8/8/4K3/7k w - - 0 1").unwrap());
    let stored = encode_tree(&tree).unwrap();
    let reopened = stored.to_tree().unwrap();
    let expected = parse_game(&write_pgn(&tree, PgnOptions::default())).tree;
    assert_eq!(reopened, expected);
    assert!(reopened.tags().iter().any(|tag| tag.name == "FEN"));
    let standard = GameTree::new(StartPosition::standard());
    assert_eq!(encode_tree(&standard).unwrap().to_tree().unwrap(), standard);
}

#[test]
fn fingerprints_cover_all_content() {
    let base = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 *";
    let tags = "[White \"A\"]\n[Event \"E\"]\n[Black \"B\"]\n\n1. e4 *";
    let outcome = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 1-0";
    let moves = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. d4 *";
    let comment = "[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 {x} *";
    let hashes: Vec<u64> = [base, tags, outcome, moves, comment]
        .into_iter()
        .map(|pgn| encode_pgn(pgn).unwrap().fingerprint)
        .collect();
    for pair in hashes.windows(2) {
        assert_ne!(pair[0], pair[1]);
    }
    let plain = encode_pgn(base).unwrap();
    let blank = encode_pgn("[Event \"E\"]\n[White \"A\"]\n[Black \"B\"]\n\n1.  e4   *").unwrap();
    assert_eq!(plain.fingerprint, blank.fingerprint);
    assert_eq!(
        encode_pgn("[Event \"E\"]\n\n*").unwrap().fingerprint,
        7_507_742_096_942_641_812
    );
    assert_eq!(
        encode_pgn("[White \"A\"]\n\n1. -- *").unwrap().fingerprint,
        625_666_616_871_846_528
    );
}

#[test]
fn the_plain_fast_path_matches_the_tree_encoding_on_corpus_and_mutations() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut fast_count = 0;
    let mut compared = 0;
    for text in fixture_pgns().into_iter().chain(corpus_pgns()) {
        check_fast_path(&text, &mut fast_count, &mut compared);
        for _ in 0..2 {
            let mutated = mutate_game(&text, &mut seed);
            check_fast_path(&mutated, &mut fast_count, &mut compared);
        }
    }
    assert!(compared > 700, "only {compared} games compared");
    assert!(fast_count > 0, "no corpus game took the fast path");
}

fn check_fast_path(text: &str, fast_count: &mut usize, compared: &mut usize) {
    *compared += 1;
    let Some(fast) = super::encode_plain_pgn(text).unwrap() else {
        return;
    };
    *fast_count += 1;
    let parsed = parse_game(text);
    assert!(parsed.notes.is_empty(), "fast path dropped notes: {text}");
    let full = super::encode_parsed_tree(&parsed.tree).unwrap();
    assert_eq!(fast, full, "fast path differs for:\n{text}");
}

const MUTATION_TOKENS: &[&str] = &[
    " ",
    "\n",
    "\r\n",
    "\t",
    "\u{a0}",
    "e.p.",
    "0-0",
    "O-O-O",
    "0-0-0",
    "1-0",
    "0-1",
    "1/2-1/2",
    "*",
    "e4",
    "exd5",
    "dxe8=Q",
    "e8Q",
    "N1f3",
    "Ngf3",
    "--",
    "Z0",
    "..",
    "...",
    "1.",
    "1.e4",
    "!",
    "?!",
    "+",
    "#",
    "=",
    "+-",
    "N",
    "$1",
    "{x}",
    "(e4)",
    ";c\n",
    "%esc\n",
    "[A \"b\"]",
    "\\",
    "\"",
    "'",
    "ä",
    "½-½",
    "/",
    "e2e4",
    "e7e8q",
    "ed",
    "Qh4xe1",
    "P",
    "Pe4",
    "e4+",
    "e4#",
    "e4++",
    "]",
    "[",
    "\u{feff}",
    "0",
    "\u{0b}",
    "\u{0c}",
    "\u{85}",
];

fn mutate_game(text: &str, seed: &mut u64) -> String {
    let mut mutated = text.to_owned();
    let edits = 1 + (next_random(seed) % 2) as usize;
    for _ in 0..edits {
        apply_mutation(&mut mutated, seed);
    }
    mutated
}

fn apply_mutation(mutated: &mut String, seed: &mut u64) {
    if mutated.is_empty() {
        return;
    }
    let mut start = (next_random(seed) as usize % mutated.len()).min(mutated.len());
    while !mutated.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + 1 + next_random(seed) as usize % 3).min(mutated.len());
    while !mutated.is_char_boundary(end) {
        end += 1;
    }
    let token = MUTATION_TOKENS[next_random(seed) as usize % MUTATION_TOKENS.len()];
    if next_random(seed).is_multiple_of(3) {
        mutated.replace_range(start..end, token);
    } else {
        mutated.insert_str(start, token);
    }
}

fn next_random(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn fixture_pgns() -> Vec<String> {
    let root: serde_json::Value = serde_json::from_str(CASES).unwrap();
    root["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fixture| fixture["input"]["pgn"].as_str().unwrap().to_owned())
        .collect()
}

fn corpus_pgns() -> Vec<String> {
    CORPUS
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| {
            value
                .as_array()
                .and_then(|parts| parts.first())
                .and_then(|pgn| pgn.as_str())
                .map(str::to_owned)
        })
        .collect()
}

#[test]
fn tags_blob_keeps_nul_emoji_newlines_and_duplicates() {
    let pgn = format!(
        "[Event \"A\\n\\\"B\\\"\\\\C\"]\n[White \"Zoe 😀\"]\n[White \"Zoe 😀\"]\n[X1 \"a{}b\"]\n\n1. e4 *",
        '\0'
    );
    let stored = encode_pgn(&pgn).unwrap();
    let decoded = stored.tags().unwrap();
    let original = parse_game(&pgn).tree.tags().to_vec();
    assert_eq!(decoded, original);
    assert!(decoded.iter().any(|tag| tag.value == "Zoe 😀"));
    let reopened = parse_game(&stored.to_pgn().unwrap());
    assert_eq!(reopened.tree, parse_game(&pgn).tree);
}

#[test]
fn tag_values_are_omitted_only_when_columns_give_the_exact_text() {
    let plain = encode_pgn("[White \"A\"]\n\n1. e4 *").unwrap();
    assert_eq!(plain.tag_values, vec![0]);
    let empty = encode_pgn("[White \"\"]\n\n1. e4 *").unwrap();
    assert_eq!(empty.tags().unwrap()[0].value, "");
    assert_eq!(empty.tag_values, vec![0]);
}

#[test]
fn non_exact_rating_and_date_tags_keep_their_written_text() {
    let weird_rating = encode_pgn("[WhiteElo \"2700?\"]\n\n1. e4 *").unwrap();
    assert_eq!(weird_rating.white_rating, None);
    assert_ne!(weird_rating.tag_values, vec![0]);
    assert_eq!(weird_rating.tags().unwrap()[0].value, "2700?");
    let dash = encode_pgn("[BlackElo \"-\"]\n\n1. e4 *").unwrap();
    assert_eq!(dash.tags().unwrap()[0].value, "-");
    let pgn = "[Event \"E\"]\n[Site \"S\"]\n[Date \"2024.??.??\"]\n[Round \"3\"]\n\
[White \"First\"]\n[White \"Second\"]\n[Black \"Other\"]\n[Result \"1/2\"]\n\
[WhiteElo \"02700\"]\n[BlackElo \"2300\"]\n[WhiteTitle \"\"]\n[TimeControl \"300+3\"]\n\
[X \"odd\"]\n\n1. e4 *";
    let stored = encode_pgn(pgn).unwrap();
    let decoded = stored.tags().unwrap();
    let original = parse_game(pgn).tree.tags().to_vec();
    assert_eq!(decoded, original);
    assert_eq!(stored.date.as_deref(), Some("2024.??.??"));
    assert_eq!(stored.white_rating, Some(2700));
    assert_eq!(stored.outcome, Outcome::Unknown);
}

#[test]
fn duplicate_and_unusual_tag_order_round_trip_through_row_blobs() {
    let pgn = "[X1 \"1\"]\n[White \"A\"]\n[Result \"1-0\"]\n[White \"A\"]\n[Event \"\"]\n[FEN \"8/8/8/8/8/8/4K3/7k w - - 0 1\"]\n[SetUp \"1\"]\n[Date \"2024.13.40\"]\n[X1 \"1\"]\n\n1. Kd3 *";
    let parsed = parse_game(pgn);
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    let row = StoredRow {
        columns: stored.columns_value(),
        moves: stored.moves.clone(),
        tag_names: stored.tag_names.clone(),
        tag_values: stored.tag_values.clone(),
        movetext: stored.movetext.clone(),
    };
    assert_eq!(row.tags().unwrap(), parsed.tree.tags());
    assert_eq!(row.to_pgn().unwrap(), stored.to_pgn().unwrap());
    assert_eq!(parse_game(&row.to_pgn().unwrap()).tree, parsed.tree);
}

#[test]
fn damaged_tag_blobs_and_move_bytes_are_rejected() {
    check_damaged_tag_blobs();
    check_invalid_moves();
}

fn check_damaged_tag_blobs() {
    let columns = empty_columns();
    let (names, values) =
        encode_tags::encode_tag_blobs(&[kingfisher_domain::game_tree::Tag::new("", "")], &columns);
    assert_eq!(
        encode_tags::decode_tag_blobs(&names, &values, &columns).unwrap(),
        vec![kingfisher_domain::game_tree::Tag::new("", "")]
    );
    check_broken_blob_lengths(&columns);
    check_broken_blob_markers(&names, &columns);
}

fn check_broken_blob_lengths(columns: &StoredColumns) {
    assert_eq!(
        encode_tags::decode_tag_blobs(&[], &[], columns),
        Err(StoreError::Damaged)
    );
    assert_eq!(
        encode_tags::decode_tag_blobs(&[0, 0, 0], &[], columns),
        Err(StoreError::Damaged)
    );
    assert_eq!(
        encode_tags::decode_tag_blobs(&[1, 0, 0, 0], &[], columns),
        Err(StoreError::Damaged)
    );
    assert_eq!(
        encode_tags::decode_tag_blobs(&[255, 255, 255, 255], &[], columns),
        Err(StoreError::Damaged)
    );
    let mut bad_text_names = vec![1, 0, 0, 0, 1, 0, 0, 0];
    bad_text_names.extend_from_slice(&[255, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        encode_tags::decode_tag_blobs(&bad_text_names, &[], columns),
        Err(StoreError::Damaged)
    );
    let mut truncated = vec![1, 0, 0, 0, 5, 0, 0, 0, b'a'];
    assert_eq!(
        encode_tags::decode_tag_blobs(&truncated, &[], columns),
        Err(StoreError::Damaged)
    );
    truncated.truncate(6);
    assert_eq!(
        encode_tags::decode_tag_blobs(&truncated, &[], columns),
        Err(StoreError::Damaged)
    );
}

fn check_broken_blob_markers(_encoded: &[u8], columns: &StoredColumns) {
    let names = [1, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        encode_tags::decode_tag_blobs(&names, &[2], columns),
        Err(StoreError::Damaged)
    );
    let values = [1, 5, 0, 0, 0, b'a'];
    assert_eq!(
        encode_tags::decode_tag_blobs(&names, &values, columns),
        Err(StoreError::Damaged)
    );
    let mut omitted = names.to_vec();
    omitted.extend_from_slice(&[5, 0, 0, 0, b'W', b'h', b'i', b't', b'e']);
    assert_eq!(
        encode_tags::decode_tag_blobs(&omitted, &[0], columns),
        Err(StoreError::Damaged)
    );
}

fn empty_columns() -> StoredColumns {
    StoredColumns {
        white: None,
        white_rating: None,
        white_title: None,
        black: None,
        black_rating: None,
        black_title: None,
        event: None,
        site: None,
        round: None,
        date: None,
        date_key: 0,
        time_control: None,
        start_fen: None,
        outcome: Outcome::Unknown,
    }
}

fn check_invalid_moves() {
    let empty_tags = [0_u8; 4];
    let row = StoredRow {
        columns: empty_columns(),
        moves: vec![250],
        tag_names: empty_tags.to_vec(),
        tag_values: Vec::new(),
        movetext: None,
    };
    assert_eq!(row.to_pgn(), Err(StoreError::InvalidMove));
    let mut stored = encode_pgn("1. e4 *").unwrap();
    stored.moves = vec![250];
    assert_eq!(stored.to_pgn(), Err(StoreError::InvalidMove));
    assert_eq!(stored.to_tree(), Err(StoreError::InvalidMove));
    let null = encode_pgn("1. -- *").unwrap();
    assert!(null.to_pgn().unwrap().contains("--"));
    assert!(matches!(
        encode_parsed_tree(&GameTree::new(
            StartPosition::from_fen("not a fen").unwrap_or_default()
        ))
        .map(|game| game.to_tree()),
        Ok(Ok(_))
    ));
}

#[derive(Clone, Debug)]
enum Op {
    Select([u8; 4]),
    Play(u16),
    Null,
    Comment(String),
    Glyph(u8),
    Tag(u8, String),
    Start(u8),
    Shape(u8),
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 0..12).prop_map(|chars| chars.into_iter().collect())
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        prop::array::uniform4(any::<u8>()).prop_map(Op::Select),
        any::<u16>().prop_map(Op::Play),
        Just(Op::Null),
        text().prop_map(Op::Comment),
        any::<u8>().prop_map(Op::Glyph),
        (any::<u8>(), text()).prop_map(|(name, value)| Op::Tag(name, value)),
        any::<u8>().prop_map(Op::Start),
        any::<u8>().prop_map(Op::Shape),
    ]
}

fn start_for(index: u8) -> StartPosition {
    match index % 6 {
        0 => StartPosition::standard(),
        1 => StartPosition::from_fen("r3k2r/pppp1ppp/8/8/8/8/PPPP1PPP/R3K2R w KQkq - 0 1").unwrap(),
        2 => StartPosition::from_fen("bqnbrkrn/pppppppp/8/8/8/8/PPPPPPPP/BQNBRKRN w KQkq - 0 1")
            .unwrap(),
        3 => StartPosition::from_fen("8/PP6/7k/8/8/8/6pp/4K3 w - - 0 1").unwrap(),
        4 => StartPosition::from_fen_with_mode(
            "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            shakmaty::CastlingMode::Chess960,
        )
        .unwrap(),
        _ => StartPosition::from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 3",
        )
        .unwrap(),
    }
}

fn select(editor: &mut Editor, bytes: [u8; 4]) {
    let mut id = editor.tree().root();
    for byte in bytes {
        let Some(children) = editor.tree().children(id) else {
            break;
        };
        let Some(next) = children
            .get(usize::from(byte) % children.len().max(1))
            .copied()
        else {
            break;
        };
        id = next;
    }
    editor.select(id);
}

fn apply(editor: &mut Editor, op: Op) {
    match op {
        Op::Select(bytes) => select(editor, bytes),
        Op::Play(index) => apply_play(editor, index),
        Op::Null => apply_null(editor),
        Op::Comment(text) => {
            let node = editor.selected();
            drop(editor.apply(Edit::SetComment { node, text }));
        }
        Op::Glyph(number) => {
            let node = editor.selected();
            drop(editor.apply(Edit::ToggleGlyph {
                node,
                glyph: Glyph(number),
            }));
        }
        Op::Tag(kind, value) => apply_tag(editor, kind, value),
        Op::Start(index) => {
            drop(editor.apply(Edit::ReplaceStart(start_for(index))));
        }
        Op::Shape(index) => apply_shape(editor, index),
    }
}

fn apply_play(editor: &mut Editor, index: u16) {
    let selected = editor.selected();
    let Some(node) = editor.tree().node(selected) else {
        return;
    };
    let moves: Vec<Move> = node.position().legal_moves().iter().copied().collect();
    if let Some(mv) = moves.get(usize::from(index) % moves.len().max(1)).copied() {
        drop(editor.apply(Edit::Play {
            step: Step::Move(mv),
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        }));
    }
}

fn apply_null(editor: &mut Editor) {
    let selected = editor.selected();
    let checked = editor
        .tree()
        .node(selected)
        .is_some_and(|node| node.position().is_check());
    if !checked {
        drop(editor.apply(Edit::Play {
            step: Step::Null,
            place: kingfisher_domain::edit_tree::PlayPlace::Variation,
        }));
    }
}

fn apply_tag(editor: &mut Editor, kind: u8, value: String) {
    let name = ["Event", "White", "Custom", "X1", "Black"][usize::from(kind) % 5];
    drop(editor.apply(Edit::SetTag {
        name: name.to_owned(),
        value,
    }));
}

fn apply_shape(editor: &mut Editor, index: u8) {
    let node = editor.selected();
    let from = Square::B2;
    let to = (index.is_multiple_of(2)).then_some(Square::C3);
    let brush = [
        ShapeBrush::Green,
        ShapeBrush::Red,
        ShapeBrush::Yellow,
        ShapeBrush::Blue,
    ][usize::from(index) % 4];
    drop(editor.apply(Edit::SetShapes {
        node,
        shapes: vec![Shape { from, to, brush }],
    }));
}

fn build_tree(ops: &[Op]) -> GameTree {
    let mut editor = Editor::new(GameTree::new(StartPosition::standard()));
    for op in ops {
        apply(&mut editor, op.clone());
    }
    editor.tree().clone()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn random_trees_round_trip_through_storage(ops in prop::collection::vec(op(), 0..20)) {
        let tree = build_tree(&ops);
        let stored = encode_tree(&tree).unwrap();
        prop_assert!(stored.to_tree().unwrap() == tree);
        let pgn = stored.to_pgn().unwrap();
        prop_assert!(parse_game(&pgn).tree == tree);
    }
}

#[test]
fn chess960_without_a_fen_uses_the_initial_position() {
    let parsed = parse_game("[Variant \"Chess960\"]\n\n1. e4 *");
    let stored = encode_parsed_tree(&parsed.tree).unwrap();
    assert!(stored.start_fen.is_some());
    assert_eq!(stored.to_tree().unwrap(), parsed.tree);
}

#[test]
fn an_invalid_byte_after_a_valid_move_is_rejected() {
    let parsed = parse_game("1. e4 *");
    let mut stored = encode_parsed_tree(&parsed.tree).unwrap();
    stored.moves = vec![13, 250];
    assert_eq!(stored.to_pgn(), Err(StoreError::InvalidMove));
}

#[test]
fn node_id_and_step_sentinels_are_usable_in_tests() {
    let id = NodeId::root();
    assert_eq!(id.to_string(), "0");
}

#[test]
fn a_stored_row_rebuilds_the_same_tree_and_positions() {
    let stored = encode_pgn("[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 2. Nf3 *").unwrap();
    let row = StoredRow {
        columns: stored.columns_value(),
        moves: stored.moves.clone(),
        tag_names: stored.tag_names.clone(),
        tag_values: stored.tag_values.clone(),
        movetext: stored.movetext.clone(),
    };
    assert_eq!(row.to_tree().unwrap(), stored.to_tree().unwrap());
    assert_eq!(row.positions().unwrap(), stored.positions().unwrap());
}

#[test]
fn replay_handles_null_moves_and_the_en_passant_hash_fallback() {
    let null = encode_pgn("1. e4 -- 2. d4 *").unwrap();
    let positions = null.positions().unwrap();
    assert!(!positions.is_empty());
    assert_eq!(positions.last().unwrap().next_move, super::NO_MOVE_BYTE);

    let en_passant = encode_pgn("1. e4 a6 2. e5 d5 *").unwrap();
    assert!(!en_passant.positions().unwrap().is_empty());
    assert_eq!(
        en_passant.to_tree().unwrap(),
        parse_game("1. e4 a6 2. e5 d5 *").tree
    );
}

#[test]
fn stored_tag_readers_reject_malformed_blobs_and_negative_rating_columns() {
    let mut columns = empty_columns();
    columns.white_rating = Some(-1);
    let (_, values) = encode_tags::encode_tag_blobs(
        &[kingfisher_domain::game_tree::Tag::new("WhiteElo", "-1")],
        &columns,
    );
    assert_eq!(values, [1, 2, 0, 0, 0, b'-', b'1']);
    let (names, values) = encode_tags::encode_tag_blobs(
        &[kingfisher_domain::game_tree::Tag::new("X", "Y")],
        &empty_columns(),
    );
    assert_eq!(
        encode_tags::decode_tag_blobs(&names, &[values.as_slice(), &[0]].concat(), &columns),
        Err(StoreError::Damaged)
    );
    assert_eq!(
        encode_tags::read_stored_tag_value(&names, &values, "X").unwrap(),
        Some("Y".to_owned())
    );
    assert_eq!(
        encode_tags::read_stored_tag_value(&names, &[2], "X"),
        Err(StoreError::Damaged)
    );
    let mut extra_names = names.clone();
    extra_names.push(0);
    assert_eq!(
        encode_tags::read_stored_tag_value(&extra_names, &values, "X"),
        Err(StoreError::Damaged)
    );
    let mut extra_values = values.clone();
    extra_values.push(0);
    assert_eq!(
        encode_tags::read_stored_tag_value(&names, &extra_values, "X"),
        Err(StoreError::Damaged)
    );
    assert_eq!(
        encode_tags::read_stored_tag_value(&names, &values, "Missing").unwrap(),
        None
    );
}
