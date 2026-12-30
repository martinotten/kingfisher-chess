//! Choosing a starting position or line from a PGN or EPD opening book.

use kingfisher_domain::game_tree::{StartPosition, Step};
use kingfisher_domain::parse_pgn::{ParseNoteKind, parse_pgn};
use shakmaty::Move;

use super::choose_random::RandomSource;
use super::describe_setup::{BookFormat, BookSetup};
use super::error::{BookEntryProblem, BookError};
use super::port::OpeningBookFiles;

/// A starting position and the moves that lead to the first real move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookStart {
    /// The position the game starts from.
    pub start: StartPosition,
    /// Moves already played before the clocks start.
    pub moves: Vec<Move>,
}

/// Chooses one line or position from a PGN or EPD book.
///
/// # Errors
///
/// Returns a [`BookError`] when the book cannot be read, is empty, has a
/// broken entry, or is not a PGN or EPD book.
pub fn choose_book_start(
    book: &BookSetup,
    files: &dyn OpeningBookFiles,
    random: &mut RandomSource,
) -> Result<BookStart, BookError> {
    let starts = list_book_starts(book, files)?;
    let index = random.below(starts.len() as u64);
    usize::try_from(index)
        .ok()
        .and_then(|index| starts.into_iter().nth(index))
        .ok_or_else(|| BookError::Empty(book.path.clone()))
}

/// Reads and validates every line or position of a PGN or EPD book.
///
/// # Errors
///
/// Returns a [`BookError`] naming the first broken entry, an empty book, or
/// an unsupported format.
pub fn list_book_starts(
    book: &BookSetup,
    files: &dyn OpeningBookFiles,
) -> Result<Vec<BookStart>, BookError> {
    match book.format() {
        Some(BookFormat::Pgn) => {
            let text = files.read_text(&book.path)?;
            parse_pgn_starts(&book.path, &text)
        }
        Some(BookFormat::Epd) => {
            let text = files.read_text(&book.path)?;
            parse_epd_starts(&book.path, &text)
        }
        Some(BookFormat::Polyglot) => Err(BookError::NoStartPosition(book.path.clone())),
        None => Err(BookError::UnsupportedFormat(book.path.clone())),
    }
}

fn parse_pgn_starts(path: &std::path::Path, text: &str) -> Result<Vec<BookStart>, BookError> {
    if text.trim().is_empty() {
        return Err(BookError::Empty(path.to_path_buf()));
    }
    let games = parse_pgn(text);
    if games.is_empty() {
        return Err(BookError::Empty(path.to_path_buf()));
    }
    let mut starts = Vec::new();
    for (index, game) in games.into_iter().enumerate() {
        if let Some(note) = game.notes.first() {
            let problem = match note.kind {
                ParseNoteKind::InvalidFen => BookEntryProblem::InvalidFen,
                _ => BookEntryProblem::InvalidGame,
            };
            return Err(BookError::BrokenEntry {
                path: path.to_path_buf(),
                entry: index + 1,
                problem,
            });
        }
        let moves = main_line_moves(path, index, &game.tree)?;
        starts.push(BookStart {
            start: game.tree.start().clone(),
            moves,
        });
    }
    Ok(starts)
}

fn main_line_moves(
    path: &std::path::Path,
    game_index: usize,
    tree: &kingfisher_domain::game_tree::GameTree,
) -> Result<Vec<Move>, BookError> {
    let mut current = tree.root();
    let mut moves = Vec::new();
    while let Some(child) = tree
        .children(current)
        .and_then(|children| children.first())
        .copied()
    {
        let Some(step) = tree.node(child).and_then(|node| node.step()) else {
            break;
        };
        match step {
            Step::Move(mv) => moves.push(mv),
            Step::Null => {
                return Err(BookError::BrokenEntry {
                    path: path.to_path_buf(),
                    entry: game_index + 1,
                    problem: BookEntryProblem::NonMoveStep,
                });
            }
        }
        current = child;
    }
    if moves.is_empty() {
        return Err(BookError::BrokenEntry {
            path: path.to_path_buf(),
            entry: game_index + 1,
            problem: BookEntryProblem::EmptyGame,
        });
    }
    Ok(moves)
}

fn parse_epd_starts(path: &std::path::Path, text: &str) -> Result<Vec<BookStart>, BookError> {
    let mut starts = Vec::new();
    for (line_index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let start = parse_epd_line(line).ok_or_else(|| BookError::BrokenEntry {
            path: path.to_path_buf(),
            entry: line_index + 1,
            problem: BookEntryProblem::InvalidFen,
        })?;
        starts.push(BookStart {
            start,
            moves: Vec::new(),
        });
    }
    if starts.is_empty() {
        return Err(BookError::Empty(path.to_path_buf()));
    }
    Ok(starts)
}

fn parse_epd_line(line: &str) -> Option<StartPosition> {
    if let Ok(start) = StartPosition::from_fen(line) {
        return Some(start);
    }
    let fields: Vec<&str> = line.split_whitespace().take(4).collect();
    if fields.len() != 4 {
        return None;
    }
    StartPosition::from_fen(&fields.join(" ")).ok()
}
