//! Building the interactive board state and hint shapes from a puzzle snapshot.

use kingfisher_app::solve_puzzles::{HintStep, PuzzleBoardSnapshot, PuzzleSnapshot};
use shakmaty::{Chess, Color};

use crate::draw_board::{Arrow, Circle, ShapeColor};
use crate::enter_move::BoardState;

pub(super) fn board_state(snapshot: &PuzzleSnapshot, side: f32) -> BoardState {
    let Some(board) = snapshot.board.as_ref() else {
        let mut state = BoardState::new(&Chess::new());
        state.side = side;
        state.read_only = true;
        return state;
    };
    build_board_state(snapshot, board, side)
}

fn build_board_state(
    snapshot: &PuzzleSnapshot,
    board: &PuzzleBoardSnapshot,
    side: f32,
) -> BoardState {
    let orientation = if board.solver == Color::White {
        crate::draw_board::Orientation::WhiteBottom
    } else {
        crate::draw_board::Orientation::BlackBottom
    };
    let mut circles = Vec::new();
    let mut arrows = Vec::new();
    apply_hint_shapes(board, &mut circles, &mut arrows);
    BoardState {
        position: board.position.clone(),
        last_move: board.last_move,
        orientation,
        side,
        coordinates: crate::draw_board::Coordinates::Inside,
        premove_allowed: false,
        circles,
        arrows,
        read_only: board.outcome.is_some()
            || !matches!(
                snapshot.phase,
                kingfisher_app::solve_puzzles::PuzzleTabPhase::Solving
            ),
    }
}

fn apply_hint_shapes(
    board: &PuzzleBoardSnapshot,
    circles: &mut Vec<Circle>,
    arrows: &mut Vec<Arrow>,
) {
    if board.hint == HintStep::Piece
        && let Some(square) = board.hint_piece
    {
        circles.push(Circle::new(square, ShapeColor::Green));
    }
    if board.hint == HintStep::Target
        && let (Some(from), Some(to)) = (board.hint_piece, board.hint_target)
    {
        circles.push(Circle::new(from, ShapeColor::Green));
        arrows.push(Arrow::new(from, to, ShapeColor::Green));
    }
}
