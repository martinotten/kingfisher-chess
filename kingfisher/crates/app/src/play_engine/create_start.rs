//! Turning a start choice or Chess960 number into a playable start position.

use kingfisher_domain::game_tree::StartPosition;
use kingfisher_domain::name_opening::OpeningSuggestion;
use shakmaty::CastlingMode;
use shakmaty::fen::Fen;

use super::describe_setup::StartChoice;
use super::error::{SetupError, SetupField, SetupProblem};
use super::resolve_setup::StartContent;

/// The placement of the back rank for the ten knight pairs in Chess960.
const KNIGHT_PAIRS: [(usize, usize); 10] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (0, 4),
    (1, 2),
    (1, 3),
    (1, 4),
    (2, 3),
    (2, 4),
    (3, 4),
];

/// Builds the FEN of Chess960 position `number`, numbered 0 to 959.
pub(super) fn chess960_fen(number: u16) -> Result<String, SetupError> {
    let index = usize::from(number);
    if index >= 960 {
        return Err(SetupError::new(
            SetupField::StartPosition,
            SetupProblem::Chess960OutOfRange,
        ));
    }
    let board = chess960_back_rank(index)?;
    let white: String = board.iter().collect();
    let black = white.to_ascii_lowercase();
    Ok(format!(
        "{black}/pppppppp/8/8/8/8/PPPPPPPP/{white} w KQkq - 0 1"
    ))
}

fn chess960_back_rank(mut index: usize) -> Result<[char; 8], SetupError> {
    let mut board = [' '; 8];
    let light_bishop = index % 4;
    index /= 4;
    let dark_bishop = index % 4;
    index /= 4;
    let queen = index % 6;
    index /= 6;
    let (knight_one, knight_two) = KNIGHT_PAIRS.get(index).copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    place(&mut board, light_bishop * 2 + 1, 'B');
    place(&mut board, dark_bishop * 2, 'B');
    let mut free: Vec<usize> = (0..8).collect();
    free.retain(|file| board.get(*file) == Some(&' '));
    let queen_square = free.remove(queen);
    place(&mut board, queen_square, 'Q');
    let low_square = free.get(knight_one).copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    let high_square = free.get(knight_two).copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    place(&mut board, low_square, 'N');
    place(&mut board, high_square, 'N');
    let rest: Vec<usize> = free
        .into_iter()
        .filter(|file| board.get(*file) == Some(&' '))
        .collect();
    let first = rest.first().copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    let second = rest.get(1).copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    let third = rest.get(2).copied().ok_or(SetupError::new(
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    ))?;
    place(&mut board, first, 'R');
    place(&mut board, second, 'K');
    place(&mut board, third, 'R');
    Ok(board)
}

fn place(board: &mut [char; 8], file: usize, piece: char) {
    for (index, slot) in board.iter_mut().enumerate() {
        if index == file {
            *slot = piece;
        }
    }
}

/// Builds the start content for a non-book start choice.
pub(super) fn build_start(choice: &StartChoice) -> Result<StartContent, SetupError> {
    let start = match choice {
        StartChoice::Standard => StartPosition::standard(),
        StartChoice::Fen(text) => StartPosition::from_fen(text)?,
        StartChoice::Chess960(number) => {
            let fen = chess960_fen(*number)?;
            StartPosition::from_fen_with_mode(&fen, CastlingMode::Chess960)?
        }
        StartChoice::OpeningBook => {
            return Err(SetupError::new(
                SetupField::StartPosition,
                SetupProblem::BookDoesNotDefineStart,
            ));
        }
    };
    Ok(StartContent {
        start,
        moves: Vec::new(),
    })
}

/// Formats the position of an opening suggestion as a FEN start.
pub(super) fn opening_start_fen(opening: OpeningSuggestion) -> String {
    let fen = Fen::try_from_setup(opening.position).unwrap_or_else(|error| error.ignore());
    fen.to_string()
}
