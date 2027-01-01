#![allow(
    clippy::cognitive_complexity,
    reason = "behaviour tests cover many position rules in one flow"
)]

use proptest::prelude::*;
use shakmaty::{CastlingMode, CastlingSide, Chess, Color, Piece, Role, Setup, Square};

use super::error::map_problems;
use super::{FenProblem, PositionProblem, SetupError, SetupPosition};

fn square(name: &str) -> Square {
    name.parse().expect("valid square")
}

fn piece(color: Color, role: Role) -> Piece {
    Piece { color, role }
}

#[test]
fn starts_from_the_standard_position_and_formats_fen() {
    let setup = SetupPosition::new();
    assert_eq!(
        setup.fen(),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    assert_eq!(
        setup.piece_at(square("e1")),
        Some(piece(Color::White, Role::King))
    );
    assert_eq!(setup.piece_at(square("e4")), None);
    assert!(setup.problems().is_empty());
}

#[test]
fn edits_move_remove_clear_and_reset_update_the_board_and_fen() {
    let mut setup = SetupPosition::new();
    setup.set_piece(square("e4"), Some(piece(Color::White, Role::Queen)));
    assert_eq!(
        setup.fen(),
        "rnbqkbnr/pppppppp/8/8/4Q3/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    setup.move_piece(square("e4"), Some(square("d5")));
    assert_eq!(setup.piece_at(square("e4")), None);
    assert_eq!(
        setup.piece_at(square("d5")),
        Some(piece(Color::White, Role::Queen))
    );
    setup.move_piece(square("d5"), Some(square("d5")));
    assert!(setup.piece_at(square("d5")).is_some());
    setup.move_piece(square("a1"), None);
    assert_eq!(setup.piece_at(square("a1")), None);
    assert!(!setup.has_castling_right(Color::White, CastlingSide::QueenSide));
    setup.set_piece(square("e4"), None);
    setup.move_piece(square("e4"), Some(square("e5")));
    setup.clear();
    assert_eq!(setup.fen(), "8/8/8/8/8/8/8/8 w - - 0 1");
    assert_eq!(setup, SetupPosition::empty());
    setup.set_turn(Color::Black);
    setup.set_halfmoves(7);
    setup.set_fullmoves(23);
    assert!(setup.fen().ends_with(" b - - 7 23"), "{}", setup.fen());
    setup.reset_to_start();
    assert_eq!(setup, SetupPosition::new());
}

#[test]
fn castling_rights_need_king_and_rook_on_the_backrank() {
    let mut setup = SetupPosition::empty();
    setup.set_piece(square("d1"), Some(piece(Color::White, Role::King)));
    setup.set_piece(square("b1"), Some(piece(Color::White, Role::Rook)));
    setup.set_piece(square("g1"), Some(piece(Color::White, Role::Rook)));
    setup.set_piece(square("e8"), Some(piece(Color::Black, Role::King)));
    assert_eq!(
        setup.castling_rook(Color::White, CastlingSide::QueenSide),
        Some(square("b1"))
    );
    assert_eq!(
        setup.castling_rook(Color::White, CastlingSide::KingSide),
        Some(square("g1"))
    );
    setup.toggle_castling(Color::White, CastlingSide::KingSide);
    assert!(setup.has_castling_right(Color::White, CastlingSide::KingSide));
    assert_eq!(setup.castling_mode(), CastlingMode::Chess960);
    assert!(setup.validate().is_ok());
    setup.toggle_castling(Color::White, CastlingSide::QueenSide);
    assert!(setup.has_castling_right(Color::White, CastlingSide::QueenSide));
    assert!(setup.validate().is_ok());
    setup.set_piece(square("g1"), None);
    assert!(!setup.has_castling_right(Color::White, CastlingSide::KingSide));
    setup.toggle_castling(Color::White, CastlingSide::KingSide);
    assert!(!setup.has_castling_right(Color::White, CastlingSide::KingSide));

    let mut no_king = SetupPosition::empty();
    no_king.toggle_castling(Color::Black, CastlingSide::KingSide);
    assert_eq!(no_king.castling_rights(), shakmaty::Bitboard::EMPTY);
    assert_eq!(
        no_king.castling_rook(Color::Black, CastlingSide::KingSide),
        None
    );
}

#[test]
fn standard_castling_stays_standard_and_chess960_mode_is_kept() {
    let mut standard = SetupPosition::new();
    standard.toggle_castling(Color::White, CastlingSide::KingSide);
    assert!(!standard.has_castling_right(Color::White, CastlingSide::KingSide));
    standard.toggle_castling(Color::White, CastlingSide::KingSide);
    assert!(standard.has_castling_right(Color::White, CastlingSide::KingSide));
    assert_eq!(standard.castling_mode(), CastlingMode::Standard);

    let setup = Setup::initial();
    let mut custom = SetupPosition::from_setup(setup, CastlingMode::Chess960);
    custom.set_turn(Color::Black);
    assert_eq!(
        custom.validate().expect("valid").castling_mode(),
        CastlingMode::Chess960
    );
    custom.toggle_castling(Color::Black, CastlingSide::QueenSide);
    assert!(!custom.has_castling_right(Color::Black, CastlingSide::QueenSide));
}

#[test]
fn en_passant_options_only_include_possible_squares() {
    let white = SetupPosition::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(white.possible_en_passant(), vec![square("d6")]);
    let black = SetupPosition::from_fen("4k3/8/8/8/4Pp2/8/8/4K3 b - - 0 1").unwrap();
    assert_eq!(black.possible_en_passant(), vec![square("e3")]);

    let blocked_target = SetupPosition::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1").unwrap();
    let mut target_filled = blocked_target.clone();
    target_filled.set_piece(square("d6"), Some(piece(Color::Black, Role::Knight)));
    assert!(target_filled.possible_en_passant().is_empty());
    let mut origin_filled = blocked_target.clone();
    origin_filled.set_piece(square("d7"), Some(piece(Color::Black, Role::Knight)));
    assert!(origin_filled.possible_en_passant().is_empty());
    let mut wrong_pawn = blocked_target.clone();
    wrong_pawn.set_piece(square("d5"), Some(piece(Color::White, Role::Pawn)));
    assert!(wrong_pawn.possible_en_passant().is_empty());
    let mut wrong_turn = blocked_target;
    wrong_turn.set_turn(Color::Black);
    assert!(wrong_turn.possible_en_passant().is_empty());
}

#[test]
fn choosing_en_passant_and_turn_prunes_impossible_squares() {
    let mut setup = SetupPosition::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1").unwrap();
    setup.set_en_passant(Some(square("e6")));
    assert_eq!(setup.ep_square(), None);
    setup.set_en_passant(Some(square("d6")));
    assert_eq!(setup.ep_square(), Some(square("d6")));
    assert!(setup.fen().contains(" w - d6 "));
    setup.set_piece(square("d5"), None);
    assert_eq!(setup.ep_square(), None);
    setup.ep_square = Some(square("d6"));
    setup.set_turn(Color::Black);
    assert_eq!(setup.ep_square(), None);
    setup.set_en_passant(None);
    assert_eq!(setup.ep_square(), None);
}

#[test]
fn parses_and_formats_fens_with_all_fields() {
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 4 12";
    let setup = SetupPosition::from_fen(fen).unwrap();
    assert_eq!(setup.fen(), fen);
    assert_eq!(setup.turn(), Color::Black);
    assert_eq!(setup.halfmoves(), 4);
    assert_eq!(setup.fullmoves(), 12);
    assert_eq!(setup.castling_mode(), CastlingMode::Standard);
    assert!(setup.validate().is_ok());

    let chess960 = SetupPosition::from_fen("4k3/8/8/8/8/8/8/2KR4 w K - 0 1").unwrap();
    assert_eq!(chess960.castling_mode(), CastlingMode::Chess960);
    assert_eq!(chess960.fen(), "4k3/8/8/8/8/8/8/2KR4 w K - 0 1");
}

#[test]
fn fen_parse_problems_map_every_field() {
    let cases = [
        ("", FenProblem::InvalidFen),
        ("8/8/8/8/8/8/8/8 x - - 0 1", FenProblem::InvalidTurn),
        ("8/8/8/8/8/8/8/8 w Z - 0 1", FenProblem::InvalidCastling),
        (
            "8/8/8/8/8/8/8/8 w - z9 0 1",
            FenProblem::InvalidEnPassantSquare,
        ),
        (
            "8/8/8/8/8/8/8/8 w - - x 1",
            FenProblem::InvalidHalfmoveClock,
        ),
        ("8/8/8/8/8/8/8/8 w - - 0 x", FenProblem::InvalidFullmoves),
        ("8/8/8/8/8/8/8/8 w - - 0 0", FenProblem::InvalidFullmoves),
        ("9/8/8/8/8/8/8/8 w - - 0 1", FenProblem::InvalidBoard),
        ("8/8/8/8/8/8/8/8[?] w - - 0 1", FenProblem::InvalidPocket),
        ("8/8/8/8/8/8/8/8 w - - 0 1 extra", FenProblem::InvalidFen),
    ];
    for (fen, expected) in cases {
        assert_eq!(SetupPosition::from_fen(fen), Err(expected), "{fen}");
    }
}

#[test]
fn validation_reports_precise_reasons_and_builds_a_valid_start() {
    let empty = SetupPosition::empty();
    assert!(matches!(
        empty.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::EmptyBoard)
    ));
    let missing = SetupPosition::from_fen("8/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert!(matches!(
        missing.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::MissingKing)
    ));
    let two = SetupPosition::from_fen("4k3/8/8/8/8/8/8/4KK2 w - - 0 1").unwrap();
    assert!(matches!(
        two.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::TooManyKings)
    ));
    let pawn = SetupPosition::from_fen("4k3/8/8/8/8/8/8/P3K3 w - - 0 1").unwrap();
    assert!(matches!(
        pawn.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::PawnsOnBackrank)
    ));
    let mut bad_ep = SetupPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    bad_ep.ep_square = Some(square("e6"));
    assert!(matches!(
        bad_ep.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::InvalidEnPassantSquare)
    ));
    let mut bad_castle = SetupPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    bad_castle.castling_rights = shakmaty::Bitboard::from_square(square("e4"));
    assert!(matches!(
        bad_castle.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::InvalidCastlingRights)
    ));
    let opposite = SetupPosition::from_fen("4k3/4R3/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert!(matches!(
        opposite.validate(),
        Err(SetupError::IllegalPosition(problems)) if problems.contains(&PositionProblem::OppositeCheckInCheck)
    ));
    let mut zero = SetupPosition::new();
    zero.set_fullmoves(0);
    assert_eq!(zero.validate(), Err(SetupError::InvalidFullmove));
    assert!(zero.fen().ends_with(" 0"));

    let valid = SetupPosition::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    let start = valid.validate().unwrap();
    assert_eq!(start.fen(), "4k3/8/8/8/8/8/8/4K3 w - - 0 1");
}

#[test]
fn all_shakmaty_problem_flags_map_to_reasons() {
    let problems = map_problems(shakmaty::PositionErrorKinds::all());
    for expected in [
        PositionProblem::EmptyBoard,
        PositionProblem::MissingKing,
        PositionProblem::TooManyKings,
        PositionProblem::PawnsOnBackrank,
        PositionProblem::InvalidCastlingRights,
        PositionProblem::InvalidEnPassantSquare,
        PositionProblem::OppositeCheckInCheck,
        PositionProblem::ImpossibleCheck,
        PositionProblem::TooMuchMaterial,
        PositionProblem::Variant,
    ] {
        assert!(problems.contains(&expected), "missing {expected:?}");
    }
    assert!(map_problems(shakmaty::PositionErrorKinds::empty()).is_empty());
}

#[test]
fn builds_from_a_shown_position_and_from_an_opening() {
    let fen = "4k3/8/8/8/8/8/4P3/4K3 b - - 3 40";
    let parsed: shakmaty::fen::Fen = fen.parse().expect("fen");
    let position: Chess = parsed
        .clone()
        .into_position(CastlingMode::Standard)
        .expect("legal");
    let setup = SetupPosition::from_position(&position);
    assert_eq!(setup.fen(), fen);
    assert_eq!(setup.castling_mode(), CastlingMode::Standard);

    let opening = SetupPosition::from_opening(parsed.into_setup());
    assert_eq!(opening.fen(), fen);
}

proptest! {
    #[test]
    fn random_edits_round_trip_fen_and_state(
        operations in prop::collection::vec(
            (
                any::<u8>(),
                any::<u8>(),
                any::<bool>(),
                any::<u8>(),
                any::<u16>(),
                any::<u32>(),
            ),
            0..40,
        ),
    ) {
        let roles = [Role::Pawn, Role::Knight, Role::Bishop, Role::Rook, Role::Queen, Role::King];
        let mut setup = SetupPosition::new();
        for (square_index, role_index, white, op, halfmove, fullmove) in operations {
            let square = Square::try_from(square_index % 64).unwrap();
            let role = roles[(role_index % 6) as usize];
            let color = if white { Color::White } else { Color::Black };
            match op % 8 {
                0 => setup.set_piece(square, Some(piece(color, role))),
                1 => setup.set_piece(square, None),
                2 => setup.set_turn(color),
                3 => {
                    let side = if op & 8 == 0 { CastlingSide::KingSide } else { CastlingSide::QueenSide };
                    setup.toggle_castling(color, side);
                }
                4 => {
                    let options = setup.possible_en_passant();
                    let chosen = options.get((square_index as usize) % options.len().max(1)).copied();
                    setup.set_en_passant(chosen);
                }
                5 => {
                    let target = if square_index % 2 == 0 { Some(square) } else { None };
                    setup.move_piece(square, target);
                }
                6 => setup.set_halfmoves(u32::from(halfmove)),
                _ => setup.set_fullmoves(1 + fullmove % 999),
            }
        }
        let fen = setup.fen();
        let parsed = SetupPosition::from_fen(&fen).expect("own FEN parses");
        prop_assert_eq!(parsed.fen(), fen);
        prop_assert_eq!(parsed.board(), setup.board());
        prop_assert_eq!(parsed.turn(), setup.turn());
        prop_assert_eq!(parsed.castling_rights(), setup.castling_rights());
        prop_assert_eq!(parsed.ep_square(), setup.ep_square());
        prop_assert_eq!(parsed.halfmoves(), setup.halfmoves());
        prop_assert_eq!(parsed.fullmoves(), setup.fullmoves());
    }
}
