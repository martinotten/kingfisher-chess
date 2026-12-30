//! Puzzle line parsing, hints and move judgement tests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cognitive_complexity,
    reason = "integration tests use fixtures and assert directly"
)]

use kingfisher_domain::solve_puzzles::{
    MoveHint, MoveJudgement, PuzzleLine, PuzzleLineError, judge_move, parse_move,
};
use shakmaty::{Chess, Color, Position};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn position(fen: &str) -> Chess {
    PuzzleLine::parse(fen, "e2e4 e7e5").map(|_| ()).err();
    shakmaty::fen::Fen::from_ascii(fen.as_bytes())
        .unwrap()
        .into_position(shakmaty::CastlingMode::Standard)
        .unwrap()
}

#[test]
fn parses_standard_lines_and_rejects_invalid_ones() {
    let line = PuzzleLine::parse(START_FEN, " e2e4  E7E5 ").unwrap();
    assert_eq!(line.len(), 2);
    assert!(!line.is_empty());
    assert_eq!(line.ucis(), ["e2e4", "e7e5"]);
    assert_eq!(line.uci_at(1), Some("e7e5"));
    assert_eq!(line.uci_at(2), None);
    assert!(line.move_at(0).is_some());
    assert!(line.move_at(2).is_none());
    assert_eq!(line.moves().len(), 2);
    assert_eq!(line.position_after(0), Some(line.start_position()));
    assert_eq!(line.position_after(2).unwrap().turn(), Color::White);
    assert_eq!(line.position_after(3), None);
    assert_eq!(PuzzleLine::validate(START_FEN, "e2e4 e7e5"), Ok(()));
    assert_eq!(
        PuzzleLine::parse("not a fen", "e2e4 e7e5"),
        Err(PuzzleLineError::InvalidFen)
    );
    assert_eq!(
        PuzzleLine::parse("8/8/8/8/8/8/8/8 w - - 0 1", "e2e4 e7e5"),
        Err(PuzzleLineError::InvalidFen)
    );
    assert_eq!(
        PuzzleLine::parse(START_FEN, "e2e4"),
        Err(PuzzleLineError::TooFewMoves)
    );
    assert_eq!(
        PuzzleLine::parse(START_FEN, "e2e4 e7e4"),
        Err(PuzzleLineError::IllegalMove)
    );
    assert_eq!(
        PuzzleLine::parse(START_FEN, "e2e4 z9z9"),
        Err(PuzzleLineError::IllegalMove)
    );
}

#[test]
fn accepts_castling_promotion_and_en_passant() {
    let castle = PuzzleLine::parse("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1g1 e8e7").unwrap();
    let after_castle = castle.position_after(1).unwrap();
    assert_eq!(
        after_castle
            .board()
            .piece_at(shakmaty::Square::G1)
            .map(|p| p.role),
        Some(shakmaty::Role::King)
    );
    let black_castle =
        PuzzleLine::parse("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", "e8g8 a1a2").unwrap();
    let after_black = black_castle.position_after(1).unwrap();
    assert_eq!(
        after_black
            .board()
            .piece_at(shakmaty::Square::G8)
            .map(|p| p.role),
        Some(shakmaty::Role::King)
    );

    let promo = PuzzleLine::parse("8/P6k/8/8/8/8/p6K/8 w - - 0 1", "a7a8q a2a1n").unwrap();
    assert_eq!(
        promo
            .position_after(1)
            .unwrap()
            .board()
            .piece_at(shakmaty::Square::A8)
            .map(|p| p.role),
        Some(shakmaty::Role::Queen)
    );
    assert_eq!(
        promo
            .position_after(2)
            .unwrap()
            .board()
            .piece_at(shakmaty::Square::A1)
            .map(|p| p.role),
        Some(shakmaty::Role::Knight)
    );

    let ep_fen = "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let ep = PuzzleLine::parse(ep_fen, "d4e3 g1f3").unwrap();
    let after_ep = ep.position_after(1).unwrap();
    assert_eq!(
        after_ep
            .board()
            .piece_at(shakmaty::Square::E3)
            .map(|p| p.role),
        Some(shakmaty::Role::Pawn)
    );
    assert_eq!(after_ep.board().piece_at(shakmaty::Square::E4), None);
}

#[test]
fn parses_black_puzzles_and_move_hints() {
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let line = PuzzleLine::parse(fen, "e7e5 g1f3").unwrap();
    let after_setup = line.position_after(1).unwrap();
    assert_eq!(after_setup.turn(), Color::White);
    let hint = MoveHint::from_move(line.move_at(1).unwrap());
    assert_eq!(hint.from, "g1");
    assert_eq!(hint.to, "f3");
    assert_eq!(hint.uci, "g1f3");
}

#[test]
fn judges_listed_moves_alternate_mates_and_wrong_moves() {
    let line = PuzzleLine::parse(START_FEN, "e2e4 e7e5").unwrap();
    let pos = line.position_after(1).unwrap();
    let expected = line.move_at(1);
    let listed = parse_move(pos, "e7e5").unwrap();
    assert_eq!(
        judge_move(pos, expected, listed),
        MoveJudgement::Correct { checkmate: false }
    );
    let other = parse_move(pos, "e7e6").unwrap();
    assert_eq!(judge_move(pos, expected, other), MoveJudgement::Wrong);
    assert!(parse_move(pos, "e2e4").is_none());

    let mate_fen = "7k/5ppp/8/8/8/8/5PPP/R1Q3K1 b - - 0 1";
    let mate_line = PuzzleLine::parse(mate_fen, "f7f6 a1a8").unwrap();
    let mate_pos = mate_line.position_after(1).unwrap();
    let alternative = parse_move(mate_pos, "c1c8").unwrap();
    assert_eq!(
        judge_move(mate_pos, mate_line.move_at(1), alternative),
        MoveJudgement::Correct { checkmate: true }
    );
    let listed_mate = parse_move(mate_pos, "a1a8").unwrap();
    assert_eq!(
        judge_move(mate_pos, mate_line.move_at(1), listed_mate),
        MoveJudgement::Correct { checkmate: true }
    );
    assert_eq!(position(mate_fen).turn(), Color::Black);

    let castle_fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
    let castle = PuzzleLine::parse(castle_fen, "e1g1 e8e7").unwrap();
    let pos = castle.position_after(0).unwrap();
    let short = parse_move(pos, "e1g1").unwrap();
    let long = parse_move(pos, "e1h1").unwrap();
    assert_eq!(short, long);
    assert_eq!(short, castle.move_at(0).unwrap());
    assert_eq!(
        judge_move(pos, Some(short), long),
        MoveJudgement::Correct { checkmate: false }
    );
}
