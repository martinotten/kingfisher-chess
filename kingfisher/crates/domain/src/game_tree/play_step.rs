use std::num::NonZeroU32;

use shakmaty::{Chess, Color, EnPassantMode, FromSetup, Position};

use super::store_nodes::{Step, TreeError};

/// Computes the position after `step`, rejecting illegal steps.
pub(super) fn next_position(pos: &Chess, step: Step) -> Result<Chess, TreeError> {
    match step {
        Step::Move(mv) => pos
            .clone()
            .play(mv)
            .map_err(|_| TreeError::IllegalStep(step)),
        Step::Null => play_null(pos, step),
    }
}

fn play_null(pos: &Chess, step: Step) -> Result<Chess, TreeError> {
    if pos.is_check() {
        return Err(TreeError::IllegalStep(step));
    }
    let mode = pos.castles().mode();
    let mut setup = pos.to_setup(EnPassantMode::Always);
    let black_moved = setup.turn == Color::Black;
    setup.swap_turn();
    setup.halfmoves = setup.halfmoves.saturating_add(1);
    if black_moved {
        setup.fullmoves = next_fullmove(setup.fullmoves);
    }
    Chess::from_setup(setup, mode).map_err(|_| TreeError::IllegalStep(step))
}

fn next_fullmove(fullmoves: NonZeroU32) -> NonZeroU32 {
    let next = fullmoves.get().saturating_add(1);
    NonZeroU32::new(next).unwrap_or(NonZeroU32::MAX)
}

/// Computes the position after a step already known to be legal.
pub(super) fn next_parsed_position(pos: &Chess, step: Step) -> Result<Chess, TreeError> {
    match step {
        Step::Move(mv) => {
            let mut next = pos.clone();
            next.play_unchecked(mv);
            Ok(next)
        }
        Step::Null => play_null(pos, step),
    }
}

/// Whether two positions have the same board, turn, clocks and castling state.
pub(crate) fn same_position(left: &Chess, right: &Chess) -> bool {
    left.to_setup(EnPassantMode::Always) == right.to_setup(EnPassantMode::Always)
}
