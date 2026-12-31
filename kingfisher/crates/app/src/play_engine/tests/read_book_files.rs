//! Tests for book files.

use super::*;

#[test]
fn pgn_book_selects_a_valid_line_and_honours_fen_tags() {
    let pgn = "[Event \"a\"]\n\n1. e4 e5 2. Nf3 1-0\n\n\
               [Event \"b\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... e5 1/2-1/2\n";
    let books = FakeBooks::with_text("book.pgn", pgn);
    let book = book_setup("book.pgn", 40);
    let starts = list_book_starts(&book, &books).unwrap();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0].moves.len(), 3);
    assert_eq!(starts[1].moves.len(), 1);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let chosen = choose_book_start(&book, &books, &mut random).unwrap();
    assert_eq!(chosen.moves.len(), 3);
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let chosen = choose_book_start(&book, &books, &mut random).unwrap();
    assert_eq!(chosen.moves.len(), 1);
    assert_eq!(
        chosen.start.fen(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
}

#[test]
fn pgn_books_report_broken_entries_and_empty_files() {
    let book = book_setup("empty.pgn", 40);
    let books = FakeBooks::with_text("empty.pgn", "  \n");
    assert!(matches!(
        list_book_starts(&book, &books),
        Err(BookError::Empty(_))
    ));
    let bad = FakeBooks::with_text("bad.pgn", "[Event \"bad\"]\n\n1. Zz9 1-0\n");
    let error = list_book_starts(&book_setup("bad.pgn", 40), &bad).unwrap_err();
    assert!(matches!(
        error,
        BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::InvalidGame,
            ..
        }
    ));
    let no_moves = FakeBooks::with_text("empty-game.pgn", "[Event \"x\"]\n\n*\n");
    assert!(matches!(
        list_book_starts(&book_setup("empty-game.pgn", 40), &no_moves),
        Err(BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::EmptyGame,
            ..
        })
    ));
}

#[test]
fn epd_books_parse_lines_and_report_broken_lines() {
    let epd = FakeBooks::with_text(
        "book.epd",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n\nnot a position\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("book.epd", 40), &epd),
        Err(BookError::BrokenEntry {
            entry: 3,
            problem: BookEntryProblem::InvalidFen,
            ..
        })
    ));
    let valid_epd = FakeBooks::with_text(
        "valid.epd",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - bm e4;\n\
         8/8/8/8/8/8/8/K6k w - - 0 1\n",
    );
    assert_eq!(
        list_book_starts(&book_setup("valid.epd", 40), &valid_epd)
            .unwrap()
            .len(),
        2
    );
    let empty_epd = FakeBooks::with_text("empty.epd", "\n \n");
    assert!(matches!(
        list_book_starts(&book_setup("empty.epd", 40), &empty_epd),
        Err(BookError::Empty(_))
    ));
}

#[test]
fn books_of_wrong_format_cannot_be_used_in_the_wrong_role() {
    let books = FakeBooks::default();
    assert!(matches!(
        list_book_starts(&book_setup("book.bin", 40), &books),
        Err(BookError::NoStartPosition(_))
    ));
    assert!(matches!(
        list_book_starts(&book_setup("book.txt", 40), &books),
        Err(BookError::UnsupportedFormat(_))
    ));
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let position = Chess::new();
    assert!(matches!(
        choose_book_move(&book_setup("book.pgn", 40), &position, &books, &mut random),
        Err(BookError::NotPolyglot(_))
    ));
}

#[test]
fn polyglot_hash_matches_the_known_start_position() {
    assert_eq!(polyglot_hash(&Chess::new()), 0x463b_9618_1691_fc9c);
    let after_e4 = position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    assert_ne!(polyglot_hash(&after_e4), polyglot_hash(&Chess::new()));
    let no_castling = position("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1");
    assert_ne!(polyglot_hash(&no_castling), polyglot_hash(&Chess::new()));
    let after_e4_ep = position("rnbqkbnr/pppp1ppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1");
    // Published test position of the Polyglot book format.
    let published_ep = position("rnbqkbnr/p1pppppp/8/8/PpP4P/8/1P1PPPP1/RNBQKBNR b KQkq c3 0 3");
    assert_eq!(polyglot_hash(&published_ep), 0x3c81_23ea_7b06_7637);
    assert_ne!(polyglot_hash(&after_e4_ep), polyglot_hash(&after_e4));
}

#[test]
fn polyglot_book_returns_weighted_legal_moves_by_binary_search() {
    let start = polyglot_hash(&Chess::new());
    let after_e4 = polyglot_hash(&position(
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
    ));
    let mut records = Vec::new();
    for index in 0..50_u64 {
        records.push((index * 7 + 1, move_data(12, 28, 0), 1));
    }
    if start < 100 {
        records.clear();
    }
    records.push((start, move_data(12, 28, 0), 3));
    records.push((start, move_data(11, 27, 0), 1));
    records.push((after_e4, move_data(12, 28, 0), 1));
    let books = FakeBooks::with_binary("book.bin", book_bytes(&records));
    let moves =
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &books).unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(moves[0].weight, 3);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let chosen = choose_book_move(
        &book_setup("book.bin", 40),
        &Chess::new(),
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        chosen,
        "e2e4"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&Chess::new())
            .unwrap()
    );
    let mut random = RandomSource::from_rng(FixedRandom::new([3]));
    let other = choose_book_move(
        &book_setup("book.bin", 40),
        &Chess::new(),
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_ne!(chosen, other);
}

#[test]
fn polyglot_book_reports_empty_and_wrong_size_files() {
    let empty = FakeBooks::with_binary("book.bin", Vec::new());
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &empty),
        Err(BookError::Empty(_))
    ));
    let wrong_size = FakeBooks::with_binary("book.bin", vec![0_u8; 17]);
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &wrong_size),
        Err(BookError::PolyglotSize { size: 17, .. })
    ));
    let missing = FakeBooks::default();
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("missing.bin"), &Chess::new(), &missing),
        Err(BookError::NotFound(_))
    ));
    let short = ShortChunkBooks;
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("short.bin"), &Chess::new(), &short),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidRecord,
            ..
        })
    ));
}

#[test]
fn polyglot_book_reports_illegal_and_malformed_entries() {
    let start = polyglot_hash(&Chess::new());
    let illegal =
        FakeBooks::with_binary("book.bin", book_bytes(&[(start, move_data(12, 36, 0), 1)]));
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &illegal),
        Err(BookError::IllegalMove { entry: 1, .. })
    ));
    let bad_promo =
        FakeBooks::with_binary("book.bin", book_bytes(&[(start, move_data(12, 28, 9), 1)]));
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &bad_promo),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidPromotion,
            ..
        })
    ));
    let second = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[
            (0, move_data(12, 28, 0), 1),
            (start, move_data(12, 36, 0), 1),
        ]),
    );
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &second),
        Err(BookError::IllegalMove { entry: 2, .. })
    ));
}

#[test]
fn polyglot_record_decodes_rook_square_castling_and_zero_weights() {
    let position = position("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1");
    let key = polyglot_hash(&position);
    let books = FakeBooks::with_binary(
        "castle.bin",
        book_bytes(&[
            (key, move_data(60, 56, 0), 0),
            (key, move_data(60, 63, 0), 0),
        ]),
    );
    let moves = polyglot_book_moves(std::path::Path::new("castle.bin"), &position, &books).unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(
        moves[0].mv,
        "e8a8"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&position)
            .unwrap()
    );
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let chosen = choose_book_move(
        &book_setup("castle.bin", 40),
        &position,
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        chosen,
        "e8h8"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&position)
            .unwrap()
    );
}

#[test]
fn book_faults_are_compact_and_clear() {
    let path = PathBuf::from("book.bin");
    assert!(matches!(
        BookFault::from(BookError::NotFound(path.clone())),
        BookFault::Missing(_)
    ));
    assert!(matches!(
        BookFault::from(BookError::Empty(path.clone())),
        BookFault::Empty(_)
    ));
    assert!(matches!(
        BookFault::from(BookError::IllegalMove { path, entry: 3 }),
        BookFault::IllegalMove { entry: 3, .. }
    ));
}

#[test]
fn broken_book_faults_keep_the_entry_number() {
    let path = PathBuf::from("book.bin");
    assert!(matches!(
        BookFault::from(BookError::BrokenEntry {
            path,
            entry: 2,
            problem: BookEntryProblem::InvalidRecord,
        }),
        BookFault::Broken { entry: 2, .. }
    ));
    assert!(matches!(
        BookFault::from(BookError::PolyglotSize {
            path: PathBuf::from("other.bin"),
            size: 1,
        }),
        BookFault::Broken { entry: 0, .. }
    ));
}

#[test]
fn book_faults_map_every_io_error_variant() {
    let path = PathBuf::from("book.bin");
    for error in [
        BookError::IsDirectory(path.clone()),
        BookError::NotAFile(path.clone()),
        BookError::PermissionDenied(path.clone()),
        BookError::NotUtf8(path.clone()),
        BookError::UnsupportedFormat(path.clone()),
        BookError::Io {
            path,
            source: std::io::Error::other("x"),
        },
    ] {
        assert!(matches!(BookFault::from(error), BookFault::Unreadable(_)));
    }
}

#[test]
fn polyglot_book_without_a_matching_key_returns_no_moves() {
    let start = polyglot_hash(&Chess::new());
    let below = FakeBooks::with_binary(
        "low.bin",
        book_bytes(&[(1, move_data(12, 28, 0), 1), (2, move_data(12, 28, 0), 1)]),
    );
    assert!(
        polyglot_book_moves(std::path::Path::new("low.bin"), &Chess::new(), &below)
            .unwrap()
            .is_empty()
    );
    let straddle = FakeBooks::with_binary(
        "straddle.bin",
        book_bytes(&[
            (1, move_data(12, 28, 0), 1),
            (u64::MAX, move_data(12, 28, 0), 1),
        ]),
    );
    assert!(
        polyglot_book_moves(
            std::path::Path::new("straddle.bin"),
            &Chess::new(),
            &straddle
        )
        .unwrap()
        .is_empty()
    );
    assert!(start > 1);
}

#[test]
fn polyglot_promotions_decode_to_all_four_pieces() {
    let pawn_position = position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    let key = polyglot_hash(&pawn_position);
    let from = 48_u8;
    let to = 56_u8;
    let books = FakeBooks::with_binary(
        "promo.bin",
        book_bytes(&[
            (key, move_data(from, to, 1), 1),
            (key, move_data(from, to, 2), 1),
            (key, move_data(from, to, 3), 1),
            (key, move_data(from, to, 4), 1),
        ]),
    );
    let moves =
        polyglot_book_moves(std::path::Path::new("promo.bin"), &pawn_position, &books).unwrap();
    assert_eq!(moves.len(), 4);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    assert!(super::super::choose_book_move::select_weighted(&[], &mut random).is_none());
    let chosen: Vec<Move> = (0..4)
        .map(|index| {
            let mut random = RandomSource::from_rng(FixedRandom::new([index]));
            super::super::choose_book_move::select_weighted(&moves, &mut random).unwrap()
        })
        .collect();
    assert_eq!(chosen.len(), 4);
    assert_ne!(chosen[0], chosen[1]);
}

#[test]
fn pgn_book_reports_invalid_fen_and_null_move_entries() {
    let bad_fen = FakeBooks::with_text(
        "bad-fen.pgn",
        "[SetUp \"1\"]\n[FEN \"not a fen\"]\n\n1. e4 *\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("bad-fen.pgn", 40), &bad_fen),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidFen,
            ..
        })
    ));
    let null_move = FakeBooks::with_text("null.pgn", "[Event \"x\"]\n\n1. -- *\n");
    assert!(matches!(
        list_book_starts(&book_setup("null.pgn", 40), &null_move),
        Err(BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::NonMoveStep,
            ..
        })
    ));
    let null_second = FakeBooks::with_text(
        "null2.pgn",
        "[Event \"ok\"]\n\n1. e4 *\n\n[Event \"null\"]\n\n1. -- *\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("null2.pgn", 40), &null_second),
        Err(BookError::BrokenEntry {
            entry: 2,
            problem: BookEntryProblem::NonMoveStep,
            ..
        })
    ));
}

#[test]
fn pgn_with_only_a_byte_order_mark_is_an_empty_book() {
    let books = FakeBooks::with_text("bom.pgn", "\u{feff}");
    assert!(matches!(
        list_book_starts(&book_setup("bom.pgn", 40), &books),
        Err(BookError::Empty(_))
    ));
}
