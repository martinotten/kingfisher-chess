//! Builds a PGN game position and solution for the Analyse action.

use kingfisher_domain::solve_puzzles::PuzzleLine;
use shakmaty::san::SanPlus;
use shakmaty::{Color, Position};

use super::describe_puzzle::Puzzle;
use super::error::SolvePuzzlesError;

pub(super) fn build_puzzle_pgn(puzzle: &Puzzle) -> Result<String, SolvePuzzlesError> {
    let line = PuzzleLine::parse(&puzzle.fen, &puzzle.moves)
        .map_err(|_| SolvePuzzlesError::InvalidPuzzle)?;
    let mut text = headers(&puzzle.fen);
    let mut first_in_line = true;
    for index in 0..line.len() {
        let before = line
            .position_after(index)
            .ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        let mv = line
            .move_at(index)
            .ok_or(SolvePuzzlesError::InvalidPuzzle)?;
        let san = SanPlus::from_move(before.clone(), mv).to_string();
        append_move(&mut text, before, &san, &mut first_in_line);
    }
    text.push_str(" *");
    Ok(text)
}

fn headers(fen: &str) -> String {
    format!(
        "[Event \"Puzzle\"]\n[Site \"Kingfisher\"]\n[Date \"????.??.??\"]\n\
         [Round \"-\"]\n[White \"?\"]\n[Black \"?\"]\n[Result \"*\"]\n\
         [SetUp \"1\"]\n[FEN \"{fen}\"]\n\n"
    )
}

fn append_move(text: &mut String, before: &shakmaty::Chess, san: &str, first: &mut bool) {
    if before.turn() == Color::White {
        let number = before.fullmoves().get();
        if std::fmt::Write::write_fmt(text, format_args!("{number}. {san} ")).is_err() {
            return;
        }
    } else if *first {
        let number = before.fullmoves().get();
        if std::fmt::Write::write_fmt(text, format_args!("{number}... {san} ")).is_err() {
            return;
        }
    } else {
        text.push_str(san);
        text.push(' ');
    }
    *first = false;
}
